//! Sessions from the command line, through the window, parzi serve or on
//! the spot, and the approvals they wait on.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use parzi_core::store::{RunCause, SessionStatus};
use parzi_core::text::short_id;
use parzi_runtime::desk::{self, DeskError};
use parzi_runtime::tools::{Approval, Approver, AutoApprover, ToolCallInfo};
use parzi_runtime::{handler::RunEvent, Orchestrator};
use serde_json::{json, Value};

use crate::window::{self, print_json};
use crate::{boot, resolve_id, ApprovalCmd, SessionCmd};

struct CliApprover;

#[async_trait::async_trait]
impl Approver for CliApprover {
    async fn approve(&self, call: &ToolCallInfo) -> Approval {
        eprintln!("tool `{}`", call.name);
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&call.args).unwrap_or_default()
        );
        eprintln!("allow? [y/N] ");
        use std::io::Write;
        let _ = std::io::stderr().flush();
        let ans = tokio::task::spawn_blocking(|| {
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            s
        })
        .await
        .unwrap_or_default();
        if ans.trim().eq_ignore_ascii_case("y") {
            Approval::Allow
        } else {
            Approval::Deny
        }
    }
}

pub(crate) async fn cmd_approval(action: ApprovalCmd) -> Result<()> {
    match action {
        ApprovalCmd::List { json } => {
            let v = window::approvals("approval.list", json!({})).await?;
            if json {
                return print_json(&v);
            }
            let rows = v
                .get("approvals")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if rows.is_empty() {
                println!("no approvals waiting");
                return Ok(());
            }
            for row in rows {
                let key = row.get("key").and_then(Value::as_str).unwrap_or("");
                let session = row.get("session").and_then(Value::as_str).unwrap_or("");
                let label = row.get("label").and_then(Value::as_str).unwrap_or("");
                println!("{key}  {}  {label}", short_id(session));
            }
            Ok(())
        }
        ApprovalCmd::Allow { key } => answer_approval(&key, true).await,
        ApprovalCmd::Deny { key } => answer_approval(&key, false).await,
    }
}

async fn answer_approval(key: &str, allow: bool) -> Result<()> {
    let v = window::approvals("approval.answer", json!({ "key": key, "allow": allow })).await?;
    println!(
        "{} {}",
        if allow { "allowed" } else { "denied" },
        v.get("key").and_then(Value::as_str).unwrap_or(key)
    );
    Ok(())
}

fn offline(err: &DeskError) -> bool {
    *err == DeskError::NotOpen
}

async fn engine(op: &str, body: Value, wait: Duration) -> Result<Value, DeskError> {
    desk::call_desk_or_serve(op, body, wait).await
}

pub(crate) async fn cmd_session(action: SessionCmd) -> Result<()> {
    match action {
        SessionCmd::List { json } => session_list(json).await,
        SessionCmd::Show { id, json } => session_show(&id, json, false).await,
        SessionCmd::Export { id } => session_show(&id, false, true).await,
        SessionCmd::Send {
            target,
            message,
            model,
            cwd,
            yes,
            effort,
        } => {
            session_send(
                &target,
                &message.join(" "),
                model.as_deref(),
                cwd.as_deref(),
                yes,
                &effort,
            )
            .await
        }
        SessionCmd::Fork { id, at } => session_fork(&id, at).await,
        SessionCmd::Kill { id } => session_kill(&id).await,
        SessionCmd::Rename { id, title } => session_rename(&id, &title).await,
        SessionCmd::Delete { id } => session_delete(&id).await,
    }
}

async fn session_list(json: bool) -> Result<()> {
    match engine("session.list", json!({}), Duration::from_secs(5)).await {
        Ok(v) => {
            if json {
                return print_json(&v);
            }
            let rows = v.get("sessions").and_then(Value::as_array);
            let Some(rows) = rows else {
                println!("{v}");
                return Ok(());
            };
            if rows.is_empty() {
                println!("no sessions yet — `parzi session send new \"hello\"`");
                return Ok(());
            }
            for row in rows {
                let id = row.get("id").and_then(Value::as_str).unwrap_or("");
                let status = row
                    .get("status")
                    .cloned()
                    .and_then(|s| serde_json::from_value::<SessionStatus>(s).ok())
                    .unwrap_or_default()
                    .word();
                let model = row.get("model").and_then(Value::as_str).unwrap_or("");
                let title = row.get("title").and_then(Value::as_str).unwrap_or("");
                println!("{}  {}  {}  {}", short_id(id), status, model, title);
            }
            Ok(())
        }
        Err(e) if offline(&e) => list_local(json),
        Err(e) => anyhow::bail!(e),
    }
}

fn list_local(json: bool) -> Result<()> {
    let (_, store) = boot()?;
    let all = store.list().context("listing sessions")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    if all.is_empty() {
        println!("no sessions yet — `parzi session send new \"hello\"`");
        return Ok(());
    }
    for m in all {
        println!(
            "{}  {}  {}  {}",
            short_id(&m.id),
            m.status.word(),
            m.model,
            m.title
        );
    }
    Ok(())
}

async fn session_show(id: &str, json: bool, export: bool) -> Result<()> {
    let op = if export {
        "session.export"
    } else {
        "session.show"
    };
    match engine(op, json!({ "id": id }), Duration::from_secs(5)).await {
        Ok(v) => {
            if export {
                println!("{}", v.get("text").and_then(Value::as_str).unwrap_or(""));
                return Ok(());
            }
            if json {
                return print_json(&v);
            }
            println!("{}", v.get("text").and_then(Value::as_str).unwrap_or(""));
            Ok(())
        }
        Err(e) if offline(&e) => {
            let (_, store) = boot()?;
            let id = resolve_id(&store, id)?;
            if export || !json {
                let md = store.transcript_md(&id).context("reading transcript")?;
                println!("{md}");
                return Ok(());
            }
            let meta = store.get(&id).context("reading session")?;
            println!("{}", serde_json::to_string_pretty(&meta)?);
            Ok(())
        }
        Err(e) => anyhow::bail!(e),
    }
}

async fn session_send(
    target: &str,
    message: &str,
    model: Option<&str>,
    cwd: Option<&str>,
    yes: bool,
    effort: &str,
) -> Result<()> {
    if message.trim().is_empty() {
        anyhow::bail!("empty message");
    }
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    if target == "new" && model.is_none() {
        anyhow::bail!(
            "a new session needs a model: --model claude (or claude/opus, codex, ...). `parzi providers` lists them"
        );
    }
    let base = match cwd.filter(|c| !c.trim().is_empty()) {
        Some(c) => std::path::absolute(c).with_context(|| format!("resolving {c}"))?,
        None => std::env::current_dir().context("reading the current directory")?,
    };
    let body = window::send_body(
        target,
        message,
        model,
        &base.display().to_string(),
        yes,
        effort,
    );
    let view = Arc::new(std::sync::Mutex::new(window::SendView::default()));
    let shown = view.clone();
    let mut on_event = move |v: &Value| {
        if let Ok(mut view) = shown.lock() {
            view.show(v);
        }
    };
    let sent = desk::request_within("session.send", body.clone(), None, &mut on_event);
    let got = tokio::select! {
        r = sent => r,
        r = tokio::signal::ctrl_c() => {
            r.context("waiting for ctrl-c")?;
            let id = view.lock().ok().and_then(|v| v.session.clone());
            if let Some(id) = id {
                let _ = desk::request("session.kill", json!({ "id": id })).await;
                eprintln!("\nstopped {id}");
            }
            std::process::exit(130);
        }
    };
    let view = view
        .lock()
        .map(|v| (v.printed, v.ended_line))
        .unwrap_or_default();
    match got {
        Ok(v) => {
            if !view.0 {
                if let Some(id) = v.get("id").and_then(Value::as_str) {
                    eprintln!("session {id}");
                }
                println!("{}", v.get("text").and_then(Value::as_str).unwrap_or(""));
            } else if !view.1 {
                println!();
            }
            Ok(())
        }
        Err(DeskError::NotOpen) => {
            let mut body = body;
            body["stream"] = json!(false);
            body["cause"] = json!("cli");
            match desk::call_serve("session.send", body, Duration::from_secs(60)).await {
                Ok(v) => {
                    if let Some(id) = v.get("id").and_then(Value::as_str) {
                        eprintln!("session {id}");
                    }
                    let status = v
                        .get("status")
                        .cloned()
                        .and_then(|s| serde_json::from_value::<SessionStatus>(s).ok())
                        .unwrap_or(SessionStatus::Active);
                    eprintln!("{} on parzi serve", status.word());
                    eprintln!("parzi approval list");
                    Ok(())
                }
                Err(DeskError::ServeNotRunning) => {
                    send_local(target, message, model, &base, yes, effort).await
                }
                Err(e) => anyhow::bail!(e),
            }
        }
        Err(e) => {
            if view.0 && !view.1 {
                println!();
            }
            anyhow::bail!(e)
        }
    }
}

async fn send_local(
    target: &str,
    message: &str,
    model: Option<&str>,
    cwd: &std::path::Path,
    yes: bool,
    effort: &str,
) -> Result<()> {
    let (mut cfg, store) = boot()?;
    let continued = if target == "new" {
        None
    } else {
        Some(resolve_id(&store, target)?)
    };
    cfg.orchestrator.queue_when_busy = false;
    let orch = Orchestrator::new(cfg, store);
    orch.recover().ok();
    let approver: Arc<dyn Approver> = if yes {
        Arc::new(AutoApprover)
    } else {
        Arc::new(CliApprover)
    };
    let cwd = cwd.display().to_string();
    let (id, mut rx) = if let Some(id) = continued {
        let rx = orch
            .send_as(
                RunCause::Cli,
                &id,
                message,
                Some(approver),
                &cwd,
                effort,
                vec![],
                model.map(str::to_string),
                None,
            )
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        (id, rx)
    } else {
        let (meta, rx) = orch
            .spawn_as(
                RunCause::Cli,
                "default",
                model.unwrap_or_default(),
                message,
                Some(approver),
                &cwd,
                effort,
                vec![],
                None,
            )
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        eprintln!("session {}", meta.id);
        (meta.id, rx)
    };
    loop {
        let ev = tokio::select! {
            ev = rx.recv() => ev,
            r = tokio::signal::ctrl_c() => {
                r.context("waiting for ctrl-c")?;
                let _ = orch.kill(&id).await;
                eprintln!("\nstopped {id}");
                std::process::exit(130);
            }
        };
        let Some(ev) = ev else { break };
        match ev {
            RunEvent::Text(t) => {
                use std::io::Write;
                print!("{t}");
                let _ = std::io::stdout().flush();
            }
            RunEvent::ToolCall { name, label, .. } => eprintln!("\n[tool] {name} — {label}"),
            RunEvent::ToolResult { name, ok, ms, .. } => {
                eprintln!("[result] {name} ok={ok} {ms}ms");
            }
            RunEvent::Usage {
                tokens_in,
                tokens_out,
                cost_usd,
            } => eprintln!("\n[usage] {tokens_in} in / {tokens_out} out (${cost_usd:.4})"),
            RunEvent::Notice { text } => eprintln!("\n[notice] {text}"),
            RunEvent::Reasoning { text } => eprint!("{text}"),
            RunEvent::Done { turns } => {
                eprintln!("\ndone in {turns} turns");
                break;
            }
            RunEvent::Error(e) => {
                anyhow::bail!("{e}");
            }
            RunEvent::Paused { reason } => {
                eprintln!("\npaused: {reason}");
                break;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn session_fork(id: &str, at: Option<usize>) -> Result<()> {
    let body = json!({ "id": id, "at": at });
    match engine("session.fork", body, Duration::from_secs(5)).await {
        Ok(v) => {
            println!(
                "forked -> {}",
                v.get("id").and_then(Value::as_str).unwrap_or("")
            );
            Ok(())
        }
        Err(e) if offline(&e) => {
            let (_, store) = boot()?;
            let id = resolve_id(&store, id)?;
            let meta = store.fork(&id, at).context("forking session")?;
            println!("forked -> {}", meta.id);
            Ok(())
        }
        Err(e) => anyhow::bail!(e),
    }
}

async fn session_kill(id: &str) -> Result<()> {
    match engine("session.kill", json!({ "id": id }), Duration::from_secs(5)).await {
        Ok(v) => {
            println!(
                "killed {}",
                v.get("id").and_then(Value::as_str).unwrap_or(id)
            );
            Ok(())
        }
        Err(e) if offline(&e) => {
            let (cfg, store) = boot()?;
            let id = resolve_id(&store, id)?;
            Orchestrator::new(cfg, store)
                .kill(&id)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            println!("killed {id}");
            Ok(())
        }
        Err(e) => anyhow::bail!(e),
    }
}

async fn session_rename(id: &str, title: &str) -> Result<()> {
    match engine(
        "session.rename",
        json!({ "id": id, "title": title }),
        Duration::from_secs(5),
    )
    .await
    {
        Ok(_) => {
            println!("renamed {id}");
            Ok(())
        }
        Err(e) if offline(&e) => {
            let (_, store) = boot()?;
            let id = resolve_id(&store, id)?;
            store.set_title(&id, title).context("renaming")?;
            println!("renamed {id}");
            Ok(())
        }
        Err(e) => anyhow::bail!(e),
    }
}

async fn session_delete(id: &str) -> Result<()> {
    match engine(
        "session.delete",
        json!({ "id": id }),
        Duration::from_secs(5),
    )
    .await
    {
        Ok(v) => {
            println!(
                "deleted {}",
                v.get("id").and_then(Value::as_str).unwrap_or(id)
            );
            Ok(())
        }
        Err(e) if offline(&e) => {
            let (_, store) = boot()?;
            let id = resolve_id(&store, id)?;
            store.delete_thread(&id).context("deleting")?;
            println!("deleted {id}");
            Ok(())
        }
        Err(e) => anyhow::bail!(e),
    }
}
