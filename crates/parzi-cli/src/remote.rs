//! Other machines: a linked remote over SSH, the gateway and paired devices.

use std::time::Duration;

use anyhow::{Context, Result};
use parzi_core::paths;
use serde_json::{json, Value};

use crate::window::print_json;
use crate::{boot, DevicesCmd, GatewayCmd, RemoteCmd};

async fn report_sync(link: &parzi_runtime::remote::Link, server: &str) -> Result<()> {
    let (_, store) = boot()?;
    let done = parzi_runtime::sync::everything(link, &store, server).await;
    let summary = done.summary();
    println!(
        "synced with {server}: {}",
        if summary.is_empty() {
            "already in step"
        } else {
            &summary
        }
    );
    for e in &done.errors {
        eprintln!("FAIL {e}");
    }
    if done.errors.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("sync did not finish")
    }
}

fn parse_target(raw: &str) -> Result<parzi_runtime::remote::Target> {
    let (user, host) = raw
        .split_once('@')
        .ok_or_else(|| anyhow::anyhow!("write the remote as user@host"))?;
    parzi_runtime::remote::Target::parse(user, host).map_err(|e| anyhow::anyhow!(e))
}

async fn remote_link() -> Result<(parzi_runtime::remote::Saved, parzi_runtime::remote::Link)> {
    use parzi_runtime::remote;
    let saved = remote::load_saved()
        .ok_or_else(|| anyhow::anyhow!("no remote yet: `parzi remote setup user@host`"))?;
    let link = remote::Link::open(&remote::Transport::ssh(&saved.target))
        .await
        .map_err(|e| anyhow::anyhow!("{}: {e}", saved.target.label()))?;
    Ok((saved, link))
}

pub(crate) async fn cmd_gateway(action: GatewayCmd) -> Result<()> {
    use parzi_runtime::osserve::{GatewayConfig, GATEWAY_PORT};
    paths::ensure_dirs().context("creating ~/.parzi")?;
    let mut cfg = GatewayConfig::load();
    match action {
        GatewayCmd::Status => {
            if cfg.enabled {
                println!("on, listening on {}", cfg.listen);
            } else {
                println!("off");
            }
            println!("{} paired device(s)", parzi_runtime::devices::list().len());
            return Ok(());
        }
        GatewayCmd::On { lan, port } => {
            let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
            cfg = GatewayConfig {
                enabled: true,
                listen: format!("{host}:{}", port.unwrap_or(GATEWAY_PORT)),
            };
        }
        GatewayCmd::Off => cfg.enabled = false,
    }
    cfg.save().map_err(|e| anyhow::anyhow!(e))?;
    if cfg.enabled {
        println!("gateway on, listening on {}", cfg.listen);
        if cfg.address().is_ok_and(|a| !a.ip().is_loopback()) {
            println!(
                "open to the local network and unencrypted: use it only on a network you trust"
            );
        }
    } else {
        println!("gateway off");
    }
    restart_serve().await;
    Ok(())
}

/// Restarts the engine's user service if it is running, so a gateway change
/// takes effect; otherwise says how.
async fn restart_serve() {
    let restarted = tokio::process::Command::new("systemctl")
        .args([
            "--user",
            "try-restart",
            parzi_runtime::provision::SERVICE_NAME,
        ])
        .status()
        .await
        .is_ok_and(|s| s.success());
    if restarted && parzi_runtime::osserve::serve_locked() {
        println!("restarted the engine");
    } else if parzi_runtime::osserve::serve_locked() {
        println!("restart parzi serve for this to take effect");
    }
}

pub(crate) fn cmd_devices(action: DevicesCmd) -> Result<()> {
    use parzi_runtime::devices::{self, Scope};
    paths::ensure_dirs().context("creating ~/.parzi")?;
    match action {
        DevicesCmd::List => {
            let all = devices::list();
            if all.is_empty() {
                println!("no paired devices");
            }
            for d in all {
                println!(
                    "{}  {}  {}  last seen {}",
                    d.id,
                    d.name,
                    d.scope.as_str(),
                    d.last_seen.as_deref().unwrap_or("never")
                );
            }
        }
        DevicesCmd::Add { name, scope } => {
            let scope = Scope::parse(&scope)
                .ok_or_else(|| anyhow::anyhow!("scope is read, operate or admin"))?;
            let (d, token) = devices::issue(&name, scope).map_err(|e| anyhow::anyhow!(e))?;
            println!("paired {} ({}) as {}", d.name, d.id, d.scope.as_str());
            println!("token, shown only now: {token}");
        }
        DevicesCmd::Revoke { which } => {
            let d = devices::revoke(&which).map_err(|e| anyhow::anyhow!(e))?;
            println!("unpaired {} ({})", d.name, d.id);
        }
    }
    Ok(())
}

pub(crate) async fn cmd_remote(action: RemoteCmd) -> Result<()> {
    use parzi_runtime::remote;
    match action {
        RemoteCmd::Setup {
            target,
            no_notes,
            binary,
        } => {
            let target = parse_target(&target)?;
            let opts = remote::SetupOptions {
                notes: !no_notes,
                binary,
                ..Default::default()
            };
            let print = |p: remote::Progress| {
                let mark = match p.state {
                    "ok" => "ok  ",
                    "fail" => "FAIL",
                    "run" => "... ",
                    _ => "    ",
                };
                eprintln!("{mark} {:<8} {}", p.step, p.detail);
            };
            let (saved, link) = remote::setup(target, opts, &print)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            report_sync(&link, &saved.target.label()).await
        }
        RemoteCmd::Sync => {
            let (saved, link) = remote_link().await?;
            report_sync(&link, &saved.target.label()).await
        }
        RemoteCmd::Status => {
            let (saved, link) = remote_link().await?;
            let v = link
                .call("health", json!({}), Duration::from_secs(10))
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            println!(
                "{}  Parzi {}",
                saved.target.label(),
                v.get("version").and_then(Value::as_str).unwrap_or("?")
            );
            Ok(())
        }
        RemoteCmd::Call { op, body } => {
            let body: Value = match body {
                Some(raw) => {
                    serde_json::from_str(&raw).context("the body must be a JSON object")?
                }
                None => json!({}),
            };
            let (_, link) = remote_link().await?;
            let v = link
                .call(&op, body, Duration::from_secs(120))
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            print_json(&v)
        }
        RemoteCmd::Forget => {
            remote::forget().map_err(|e| anyhow::anyhow!(e))?;
            println!("unlinked. The remote keeps running until you stop it there.");
            Ok(())
        }
    }
}
