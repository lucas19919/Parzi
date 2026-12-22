//! Health checks and the agents' state.

use std::time::Duration;

use anyhow::Result;
use parzi_providers::State;
use parzi_runtime::desk::{self, DeskError, Probe};
use parzi_runtime::Orchestrator;
use serde_json::{json, Value};

use crate::boot;

async fn window_check() -> parzi_runtime::doctor::Check {
    let check = |ok: bool, detail: String| parzi_runtime::doctor::Check {
        name: "window".into(),
        ok,
        detail,
    };
    match desk::probe().await {
        Probe::Open(file) => match desk::request("ping", json!({})).await {
            Ok(_) => check(
                true,
                format!(
                    "Parzi {} answers on 127.0.0.1:{} (pid {})",
                    if file.version.is_empty() {
                        "(older)"
                    } else {
                        &file.version
                    },
                    file.port,
                    file.pid
                ),
            ),
            Err(DeskError::UnknownOp(_)) => check(
                true,
                format!("an older Parzi answers on 127.0.0.1:{}", file.port),
            ),
            Err(e) => check(false, format!("the window did not take its token: {e}")),
        },
        Probe::Cleared => check(
            true,
            "not open (removed a gui.json a crash left behind)".into(),
        ),
        Probe::NotOpen => check(true, "not open".into()),
        Probe::Stuck(why) => check(false, why),
    }
}

async fn serve_check() -> parzi_runtime::doctor::Check {
    let (ok, detail) = match desk::call_serve("health", json!({}), Duration::from_secs(3)).await {
        Ok(v) => (
            true,
            format!(
                "parzi serve {} answers",
                v.get("version").and_then(Value::as_str).unwrap_or("?")
            ),
        ),
        Err(DeskError::ServeNotRunning) => (true, "not running".into()),
        Err(e) => (false, e.to_string()),
    };
    parzi_runtime::doctor::Check {
        name: "serve".into(),
        ok,
        detail,
    }
}

pub(crate) async fn cmd_doctor(json: bool) -> Result<()> {
    let (cfg, _) = boot()?;
    let mut checks = parzi_runtime::doctor::Doctor::new(cfg).run().await;
    checks.push(window_check().await);
    checks.push(serve_check().await);
    if json {
        println!("{}", serde_json::to_string_pretty(&checks)?);
        return Ok(());
    }
    let mut bad = 0;
    for c in &checks {
        println!(
            "{} {} — {}",
            if c.ok { "ok  " } else { "FAIL" },
            c.name,
            c.detail
        );
        if !c.ok {
            bad += 1;
        }
    }
    if bad > 0 {
        anyhow::bail!("{bad} failing checks");
    }
    Ok(())
}

pub(crate) async fn cmd_providers(only: Option<&str>, json: bool) -> Result<()> {
    let (cfg, store) = boot()?;
    let ids = match only {
        Some(p) => {
            let id = parzi_providers::canonical_id(p).ok_or_else(|| {
                anyhow::anyhow!(
                    "unknown provider `{p}` (one of: {})",
                    parzi_providers::PROVIDERS.join(", ")
                )
            })?;
            vec![id.to_string()]
        }
        None => vec![],
    };
    let shown = desk::request("providers", json!({ "refresh": true, "ids": ids }))
        .await
        .ok()
        .and_then(|v| {
            serde_json::from_value::<Vec<parzi_providers::ProviderStatus>>(
                v.get("providers")?.clone(),
            )
            .ok()
        });
    let mut all = match shown {
        Some(all) => all,
        None => Orchestrator::new(cfg, store).refresh_providers(&ids).await,
    };
    all.retain(|s| ids.is_empty() || ids.contains(&s.provider));
    all.sort_by_key(|s| {
        parzi_providers::PROVIDERS
            .iter()
            .position(|p| *p == s.provider)
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    for s in &all {
        let state = match s.state {
            State::Ready => "ready",
            State::SignedOut => "signed out",
            State::NotInstalled => "not installed",
            State::Disabled => "switched off",
            State::Error => "error",
            State::Unchecked => "installed, sign-in unchecked",
        };
        println!("{:<12} {state}", parzi_providers::display_name(&s.provider));
        if !s.hint.is_empty() {
            println!("             {}", s.hint);
        }
        for m in &s.models {
            let default = if m.is_default { "  (default)" } else { "" };
            println!("             {}/{}{default}", s.provider, m.id);
        }
    }
    Ok(())
}
