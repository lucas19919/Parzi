use std::sync::Arc;
use std::time::Duration;

use parzi_core::store::RunCause;
use parzi_runtime::handler::{ui_event, RunEvent};
use parzi_runtime::rpc::{bool_arg, fail, str_arg};
use parzi_runtime::tools::{Approval, Approver, AutoApprover};
use parzi_runtime::Orchestrator;
use serde_json::{json, Value};
use tokio::sync::broadcast;

use super::{Ctx, Out, KEEPALIVE};
use crate::GuiApprover;

pub(super) async fn approval_answer(ctx: &Ctx, req: &Value) -> Value {
    let Some(allow) = req.get("allow").and_then(Value::as_bool) else {
        return fail("allow true or false is required");
    };
    let (key, row) = match ctx.desk.approval_key(&str_arg(req, "key")) {
        Ok(found) => found,
        Err(e) => return fail(e),
    };
    let entry = ctx.pending.lock().await.remove(&key);
    let Some((session, tx)) = entry else {
        ctx.desk.approval_closed(&key);
        return fail("approval expired or unknown");
    };
    let decision = if allow {
        Approval::Allow
    } else {
        Approval::Deny
    };
    if tx.send(decision).is_err() {
        return fail("the run is no longer waiting");
    }
    ctx.desk.approval_closed(&key);
    ctx.tell(json!({
        "op": "approval",
        "key": key,
        "allow": allow,
        "label": row.get("label").cloned().unwrap_or_default(),
    }));
    json!({ "ok": true, "key": key, "session": session })
}

pub(super) async fn providers(ctx: &Ctx, req: &Value) -> Value {
    let all = if bool_arg(req, "refresh", false) {
        let ids: Vec<String> = req
            .get("ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        ctx.orch.refresh_providers(&ids).await
    } else {
        ctx.orch.provider_statuses()
    };
    json!({ "ok": true, "providers": crate::settings::in_roster_order(all) })
}

fn resolve_id(orch: &Orchestrator, id: &str) -> Result<String, String> {
    orch.store().resolve_id(id).map_err(|e| e.to_string())
}

pub(super) async fn session_delete(ctx: &Ctx, out: &Out, req: &Value) -> Value {
    let id = match resolve_id(&ctx.orch, &str_arg(req, "id")) {
        Ok(id) => id,
        Err(e) => return fail(e),
    };
    let title = ctx
        .orch
        .store()
        .get(&id)
        .map(|m| m.title)
        .unwrap_or_default();
    let text = format!(
        "A command sent to Parzi asks to delete the session \"{title}\" and its transcript, with the subsessions it started.\n\nAllow it only if you just ran this yourself."
    );
    if !ctx.confirm(out, "Delete a session?", text, "Delete").await {
        return fail("not deleted: the person declined in the Parzi window");
    }
    match ctx.orch.delete_thread(&id).await {
        Ok(n) => {
            ctx.tell(json!({ "op": "deleted", "id": id }));
            json!({ "ok": true, "id": id, "removed": n })
        }
        Err(e) => fail(e.to_string()),
    }
}

pub(super) async fn session_send(ctx: &Ctx, out: &Out, req: &Value) -> Value {
    let message = str_arg(req, "message");
    if message.is_empty() {
        return fail("empty message");
    }
    let target = str_arg(req, "target");
    let fresh = target.is_empty() || target == "new";
    let model = str_arg(req, "model");
    if fresh && model.is_empty() {
        return fail(
            "no model: pass one with --model (claude, claude/opus, codex, ...); `parzi providers` lists them",
        );
    }
    let cwd = str_arg(req, "cwd");
    if !cwd.is_empty() && !std::path::Path::new(&cwd).is_absolute() {
        return fail(format!(
            "`{cwd}` is not a full path: pass the folder as an absolute path"
        ));
    }
    let effort = {
        let e = str_arg(req, "effort");
        parzi_runtime::orchestrator::normalize_effort(if e.is_empty() { "medium" } else { &e })
    };
    let continued = if fresh {
        None
    } else {
        match resolve_id(&ctx.orch, &target) {
            Ok(id) => Some(id),
            Err(e) => return fail(e),
        }
    };
    let yes = bool_arg(req, "yes", false);
    if yes {
        let thread = match &continued {
            Some(id) => format!(
                "the session \"{}\"",
                ctx.orch
                    .store()
                    .get(id)
                    .map(|m| m.title)
                    .unwrap_or_default()
            ),
            None => "a new session".into(),
        };
        let excerpt: String = message.chars().take(300).collect();
        let text = format!(
            "A command sent to Parzi asks to run {thread} with every tool call approved: it may run shell commands and change files without asking you.\n\nMessage: {excerpt}\nFolder: {}\nModel: {}\n\nAllow it only if you just ran this yourself.",
            if cwd.is_empty() { "a scratch folder" } else { &cwd },
            if model.is_empty() { "the session's own" } else { &model },
        );
        if !ctx
            .confirm(
                out,
                "Run an agent without asking?",
                text,
                "Run without asking",
            )
            .await
        {
            return fail("not run: the person declined in the Parzi window");
        }
    }
    let approver: Arc<dyn Approver> = if yes {
        Arc::new(AutoApprover)
    } else {
        Arc::new(GuiApprover {
            app: ctx.app.clone(),
            pending: ctx.pending.clone(),
        })
    };
    let mut runs = ctx.orch.subscribe();
    let mut side = ctx.desk.events.subscribe();
    let sent = match continued {
        None => {
            let project = crate::sessions::project_for(&cwd).await;
            ctx.orch
                .spawn_as(
                    RunCause::Cli,
                    &project,
                    &model,
                    &message,
                    Some(approver),
                    &cwd,
                    &effort,
                    vec![],
                    None,
                )
                .await
                .map(|(meta, rx)| (meta.id, rx))
        }
        Some(id) => ctx
            .orch
            .send_as(
                RunCause::Cli,
                &id,
                &message,
                Some(approver),
                &cwd,
                &effort,
                vec![],
                Some(model).filter(|m| !m.is_empty()),
                None,
            )
            .await
            .map(|rx| (id, rx)),
    };
    let id = match sent {
        Ok((id, rx)) => {
            drop(rx);
            id
        }
        Err(e) => return fail(e.to_string()),
    };
    let stream = out.progress && bool_arg(req, "stream", false);
    if stream
        && out
            .line(&json!({ "kind": "started", "session": id }))
            .await
            .is_err()
    {
        return json!({ "ok": true, "id": id, "detached": true });
    }
    let detached = || json!({ "ok": true, "id": id, "detached": true });
    let mut text = String::new();
    let mut failed = None;
    let mut side_open = stream;
    let mut check = tokio::time::interval(Duration::from_secs(15));
    check.tick().await;
    loop {
        tokio::select! {
            run = runs.recv() => match run {
                Ok((sid, ev)) if sid == id => {
                    match &ev {
                        RunEvent::Text(t) => text.push_str(t),
                        RunEvent::Error(e) => failed = Some(e.clone()),
                        _ => {}
                    }
                    let end = matches!(
                        ev,
                        RunEvent::Done { .. } | RunEvent::Paused { .. } | RunEvent::Error(_)
                    );
                    if stream {
                        if let Some(v) = ui_event(&id, &ev) {
                            if out.line(&v).await.is_err() {
                                return detached();
                            }
                        }
                    }
                    if end {
                        break;
                    }
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if run_over(&ctx.orch, &id) {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            side_ev = side.recv(), if side_open => match side_ev {
                Ok(v) if v.get("session").and_then(Value::as_str) == Some(id.as_str())
                    && v.get("kind").and_then(Value::as_str).is_some_and(|k| k.starts_with("approval")) =>
                {
                    if out.line(&v).await.is_err() {
                        return detached();
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => side_open = false,
            },
            _ = check.tick() => {
                if run_over(&ctx.orch, &id) {
                    break;
                }
            }
        }
    }
    let status = ctx
        .orch
        .store()
        .get(&id)
        .ok()
        .and_then(|m| serde_json::to_value(m.status).ok())
        .unwrap_or(Value::Null);
    if let Some(e) = failed {
        return json!({ "ok": false, "id": id, "error": e, "text": text, "status": status });
    }
    json!({ "ok": true, "id": id, "text": text, "status": status })
}

fn run_over(orch: &Orchestrator, id: &str) -> bool {
    use parzi_core::store::SessionStatus;
    orch.store()
        .get(id)
        .is_ok_and(|m| !matches!(m.status, SessionStatus::Active | SessionStatus::Queued))
}

pub(super) async fn subscribe(ctx: &Ctx, out: &Out, req: &Value) -> Result<(), String> {
    let session = str_arg(req, "session");
    let mut runs = ctx.orch.subscribe();
    let mut side = ctx.desk.events.subscribe();
    let mut tick = tokio::time::interval(KEEPALIVE);
    tick.tick().await;
    out.line(&json!({ "kind": "subscribed", "instance": ctx.desk.instance }))
        .await?;
    let ours = |v: &Value| {
        session.is_empty()
            || v.get("session")
                .and_then(Value::as_str)
                .is_none_or(|s| s == session)
    };
    loop {
        let next = tokio::select! {
            run = runs.recv() => match run {
                Ok((sid, ev)) if session.is_empty() || sid == session => ui_event(&sid, &ev),
                Ok(_) => None,
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    Some(json!({ "kind": "lagged", "missed": n }))
                }
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            },
            other = side.recv() => match other {
                Ok(v) if ours(&v) => Some(v),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => None,
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            },
            _ = tick.tick() => Some(json!({ "kind": "ping" })),
        };
        if let Some(v) = next {
            out.line(&v).await?;
        }
    }
}
