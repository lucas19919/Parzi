//! Another machine, linked over SSH.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::window::print_json;
use crate::{boot, RemoteCmd};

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
