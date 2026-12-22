//! Setting up and running the engine on this machine: init, serve, setup and
//! agent installs.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use parzi_core::config::ParziConfig;
use parzi_core::paths;
use parzi_runtime::{desk, Orchestrator};
use serde_json::{json, Value};

use crate::{boot, AgentCmd};

pub(crate) fn cmd_init() -> Result<()> {
    let root = cmd_init_quiet()?;
    println!("parzi home: {}", root.display());
    Ok(())
}

pub(crate) async fn cmd_serve() -> Result<()> {
    let (cfg, store) = boot()?;
    let orch = Arc::new(Orchestrator::new(cfg, store));
    let daemon = parzi_runtime::osserve::start(orch)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    eprintln!("parzi serve listening on 127.0.0.1:{}", daemon.port);
    if let Some(path) = desk::serve_path() {
        eprintln!("token file: {}", path.display());
    }
    eprintln!("this socket is local. A remote machine is reached through SSH.");
    if let Some(addr) = daemon.gateway {
        eprintln!("gateway for paired devices on {addr}");
    }
    tokio::select! {
        r = tokio::signal::ctrl_c() => r.context("waiting for ctrl-c")?,
        () = terminated() => {}
        () = daemon.stopped() => eprintln!("asked to stop"),
    }
    drop(daemon);
    eprintln!("stopped");
    Ok(())
}

async fn terminated() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            term.recv().await;
            return;
        }
    }
    std::future::pending::<()>().await;
}

pub(crate) async fn cmd_setup(
    spec: Option<&std::path::Path>,
    enable: bool,
    json: bool,
) -> Result<()> {
    use parzi_runtime::provision::{self, Step};
    let report = |s: &Step| {
        if json {
            println!("{}", serde_json::to_string(s).unwrap_or_default());
        } else {
            println!(
                "{} {:<8} {}",
                if s.ok { "ok  " } else { "FAIL" },
                s.step,
                s.detail
            );
        }
    };
    let mut failed = false;
    let mut emit = |s: Step| {
        failed |= !s.ok;
        report(&s);
    };
    match cmd_init_quiet() {
        Ok(root) => emit(Step::ok("home", root.display().to_string())),
        Err(e) => emit(Step::fail("home", format!("{e:#}"))),
    }
    if let Some(path) = spec {
        let parsed = std::fs::read_to_string(path)
            .map_err(|e| format!("could not read {}: {e}", path.display()))
            .and_then(|raw| {
                serde_json::from_str::<provision::Spec>(&raw)
                    .map_err(|e| format!("the spec is not valid: {e}"))
            });
        match parsed {
            Ok(spec) => {
                if !spec.from.is_empty() {
                    emit(Step::ok("spec", format!("from {}", spec.from)));
                }
                let mut spec_ok = true;
                for step in provision::apply_spec(&spec) {
                    spec_ok &= step.ok;
                    emit(step);
                }
                if spec_ok {
                    let _ = std::fs::remove_file(path);
                }
            }
            Err(e) => emit(Step::fail("spec", e)),
        }
    }
    if enable {
        let exe = std::env::current_exe().context("finding the parzi binary")?;
        for step in provision::install_service(&exe).await {
            emit(step);
        }
        match provision::ensure_serving(&exe, Duration::from_secs(20)).await {
            Ok(v) => emit(Step::ok(
                "engine",
                format!("Parzi {v} answers on this machine"),
            )),
            Err(e) => emit(Step::fail("engine", e)),
        }
        match parzi_runtime::desk::call_serve(
            "providers",
            json!({ "refresh": true }),
            Duration::from_secs(90),
        )
        .await
        {
            Ok(v) => emit(Step::ok("agents", agents_line(&v))),
            Err(e) => emit(Step::ok("agents", format!("not checked: {e}"))),
        }
    } else if cfg!(target_os = "linux") {
        emit(Step::ok(
            "service",
            "not installed; run `parzi setup --enable` to start the engine as a user service",
        ));
    } else {
        emit(Step::ok(
            "service",
            "on this machine, start the engine with `parzi serve`",
        ));
    }
    let done = Step {
        step: "done".into(),
        ok: !failed,
        detail: String::new(),
    };
    if json {
        report(&done);
    }
    if failed {
        anyhow::bail!("setup did not finish");
    }
    Ok(())
}

fn agents_line(v: &Value) -> String {
    let rows = v
        .get("providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ready: Vec<&str> = rows
        .iter()
        .filter(|r| r.get("state").and_then(Value::as_str) == Some("ready"))
        .filter_map(|r| r.get("provider").and_then(Value::as_str))
        .map(parzi_providers::display_name)
        .collect();
    if ready.is_empty() {
        "no agent is signed in here yet. Install and sign in from Parzi, or run `parzi agent install claude`".into()
    } else {
        format!(
            "{} of {} ready: {}",
            ready.len(),
            rows.len(),
            ready.join(", ")
        )
    }
}

fn cmd_init_quiet() -> Result<std::path::PathBuf> {
    let root = paths::ensure_dirs().context("creating ~/.parzi")?;
    if !paths::config_path()?.exists() {
        ParziConfig::default().save().context("writing config")?;
    }
    if !root.join("theme.toml").exists() {
        parzi_core::theme::Theme::default()
            .save()
            .context("writing theme")?;
    }
    Ok(root)
}

pub(crate) async fn cmd_agent(action: AgentCmd) -> Result<()> {
    let (id, install) = match &action {
        AgentCmd::Install { provider } => (provider, true),
        AgentCmd::Login { provider } => (provider, false),
    };
    let id = parzi_providers::canonical_id(id).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown agent `{id}` (one of: {})",
            parzi_providers::PROVIDERS.join(", ")
        )
    })?;
    let name = parzi_providers::display_name(id);
    let (cfg, _) = boot()?;
    let script = if install {
        parzi_providers::install_script(id)
    } else {
        parzi_providers::login_script(id, &cfg)
    };
    let Some(script) = script else {
        if install {
            anyhow::bail!("no installer is known for {name}");
        }
        eprintln!("{name} signs in through your browser. If none opens here, sign in on a machine with a browser.");
        return parzi_providers::sign_in(id, &cfg, || {
            eprintln!("waiting for the browser sign-in…")
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.message));
    };
    eprintln!(
        "{}: {script}",
        if install { "installing" } else { "signing in" }
    );
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ]);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", &script]);
        c
    };
    let status = cmd.status().context("starting the shell")?;
    if !status.success() {
        anyhow::bail!("{name}: the command failed ({status})");
    }
    Ok(())
}
