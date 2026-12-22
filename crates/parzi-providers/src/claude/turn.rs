//! One turn on Claude Code: the prompt sent, and every message it streams
//! back turned into Parzi's events until the result ends it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::billing::key_login;
use crate::process::STOP_GRACE;
use crate::types::{
    sleep_until, ErrorClass, EventTx, PermissionDecision, PermissionGate, PermissionRequest,
    ProviderError, ProviderEvent, TurnEnd, TurnSpec,
};
use parzi_core::config::Billing;

use super::args::resume_id;
use super::key_in_use;
use super::link::Link;
use super::usage::usage_windows;

#[derive(Default)]
struct TurnState {
    tool_names: HashMap<String, String>,
    counted_messages: HashSet<String>,
    last_context: Option<u64>,
    interrupting: bool,
    on_plan: bool,
    resuming: bool,
    saw_init: bool,
    /// Claude echoed our message, so the next result answers it.
    prompt_seen: bool,
    /// Background subagents still running. Claude runs another turn of its
    /// own when they finish, so the process must outlive this result.
    agents: usize,
    /// What the CLI has already reported: its cost is cumulative per process.
    cost_sent: f64,
}

pub(super) async fn drive<R, W>(
    reader: R,
    writer: W,
    spec: &TurnSpec,
    billing: Billing,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
) -> Result<TurnEnd, ProviderError>
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let (link, incoming) = Link::start(reader, writer);
    let outcome = converse(&link, incoming, spec, billing, gate, events, cancel).await;
    let _ = tokio::time::timeout(Duration::from_millis(500), link.close()).await;
    outcome
}

async fn converse(
    link: &Arc<Link>,
    mut incoming: mpsc::UnboundedReceiver<Value>,
    spec: &TurnSpec,
    billing: Billing,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
) -> Result<TurnEnd, ProviderError> {
    let mut st = TurnState {
        resuming: spec.resume.as_ref().and_then(resume_id).is_some(),
        ..TurnState::default()
    };
    let init = link.control(
        json!({"subtype": "initialize", "hooks": null}),
        Duration::from_secs(90),
    );
    tokio::pin!(init);
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => return Ok(TurnEnd::Interrupted),
            Some(v) = incoming.recv() => {
                if let Some(end) = handle(&v, &mut st, link, &gate, events).await? {
                    return Ok(end);
                }
            }
            r = &mut init => {
                // Nothing has been sent to a model yet, so stopping here costs nothing.
                if billing == Billing::Subscription && key_in_use(&r?) {
                    return Err(ProviderError::new(ErrorClass::Auth, key_login("Claude")));
                }
                break;
            }
        }
    }
    if cancel.is_cancelled() {
        return Ok(TurnEnd::Interrupted);
    }
    let prompt = if spec.compact {
        format!("/compact {}", spec.prompt.trim())
            .trim_end()
            .to_string()
    } else {
        spec.prompt.clone()
    };
    let (content, unreadable) = user_content(&prompt, &spec.images);
    for p in unreadable {
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} was not sent: Claude Code takes PNG, JPEG, GIF or WebP images",
            p.display()
        )));
    }
    link.send(&json!({
        "type": "user",
        "message": {"role": "user", "content": content},
        "parent_tool_use_id": null,
        "session_id": "default",
    }))
    .await?;
    let mut stop_by: Option<tokio::time::Instant> = None;
    loop {
        let msg = tokio::select! {
            () = cancel.cancelled(), if !st.interrupting => {
                st.interrupting = true;
                stop_by = Some(tokio::time::Instant::now() + STOP_GRACE);
                let l = link.clone();
                tokio::spawn(async move {
                    let _ = l.control(json!({"subtype": "interrupt"}), STOP_GRACE).await;
                });
                continue;
            }
            () = sleep_until(stop_by) => return Ok(TurnEnd::Interrupted),
            msg = incoming.recv() => msg,
        };
        let Some(v) = msg else {
            if st.interrupting {
                return Ok(TurnEnd::Interrupted);
            }
            return Err(ProviderError::process(
                "Claude Code exited before the turn finished.",
            ));
        };
        if let Some(end) = handle(&v, &mut st, link, &gate, events).await? {
            return Ok(if st.interrupting {
                TurnEnd::Interrupted
            } else {
                end
            });
        }
    }
}

fn user_content(prompt: &str, images: &[PathBuf]) -> (Value, Vec<PathBuf>) {
    if images.is_empty() {
        return (json!(prompt), vec![]);
    }
    let mut blocks = vec![json!({"type": "text", "text": prompt})];
    let mut unreadable = vec![];
    for p in images {
        match crate::image_base64(p) {
            Some((media_type, data)) => blocks.push(json!({
                "type": "image",
                "source": {"type": "base64", "media_type": media_type, "data": data},
            })),
            None => unreadable.push(p.clone()),
        }
    }
    (Value::Array(blocks), unreadable)
}

async fn handle(
    v: &Value,
    st: &mut TurnState,
    link: &Arc<Link>,
    gate: &Arc<dyn PermissionGate>,
    events: &EventTx,
) -> Result<Option<TurnEnd>, ProviderError> {
    let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
    let main = v.get("parent_tool_use_id").is_none_or(Value::is_null);
    match kind {
        "control_request" => {
            let request_id = v
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let req = v.get("request").cloned().unwrap_or(Value::Null);
            if req.get("subtype").and_then(Value::as_str) == Some("can_use_tool") {
                let (link, gate) = (link.clone(), gate.clone());
                tokio::spawn(async move {
                    let (request, input) = permission_request(&req);
                    let response = match gate.decide(request).await {
                        PermissionDecision::Allow => {
                            json!({"behavior": "allow", "updatedInput": input})
                        }
                        PermissionDecision::Deny(why) => {
                            json!({"behavior": "deny", "message": why})
                        }
                    };
                    link.answer(&request_id, response).await;
                });
            } else {
                link.answer_error(&request_id, "not supported by Parzi")
                    .await;
            }
        }
        "system" => match v.get("subtype").and_then(Value::as_str).unwrap_or("") {
            "init" => {
                st.saw_init = true;
                st.on_plan = v.get("apiKeySource").and_then(Value::as_str) == Some("none");
                if let Some(id) = v.get("session_id").and_then(Value::as_str) {
                    let _ = events.send(ProviderEvent::Session {
                        resume: json!({"session_id": id}),
                    });
                }
            }
            "api_retry" => {
                let error = v.get("error").and_then(Value::as_str).unwrap_or("error");
                let attempt = v.get("attempt").and_then(Value::as_u64).unwrap_or(0);
                let max = v.get("max_retries").and_then(Value::as_u64).unwrap_or(0);
                let _ = events.send(ProviderEvent::Notice(format!(
                    "Claude is retrying ({}, attempt {attempt} of {max})",
                    error.replace('_', " ")
                )));
            }
            "compact_boundary" => {
                let _ = events.send(ProviderEvent::Compacted {
                    before: v
                        .pointer("/compact_metadata/pre_tokens")
                        .and_then(Value::as_u64),
                    after: None,
                });
            }
            "background_tasks_changed" => {
                st.agents = v.get("tasks").and_then(Value::as_array).map_or(0, |t| {
                    t.iter()
                        .filter(|t| {
                            t.get("task_type").and_then(Value::as_str) == Some("local_agent")
                        })
                        .count()
                });
            }
            _ => {}
        },
        "stream_event" if main => {
            let ev = v.get("event").unwrap_or(&Value::Null);
            if ev.get("type").and_then(Value::as_str) == Some("content_block_delta") {
                let d = ev.get("delta").unwrap_or(&Value::Null);
                match d.get("type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        if let Some(t) = d.get("text").and_then(Value::as_str) {
                            let _ = events.send(ProviderEvent::TextDelta(t.to_string()));
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(t) = d.get("thinking").and_then(Value::as_str) {
                            let _ = events.send(ProviderEvent::ReasoningDelta(t.to_string()));
                        }
                    }
                    _ => {}
                }
            }
        }
        "assistant" => {
            let msg = v.get("message").unwrap_or(&Value::Null);
            let mut text = String::new();
            for block in msg
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") if main => {
                        if let Some(t) = block.get("text").and_then(Value::as_str) {
                            text.push_str(t);
                        }
                    }
                    Some("thinking") if main => {
                        if let Some(t) = block.get("thinking").and_then(Value::as_str) {
                            if !t.trim().is_empty() {
                                let _ = events.send(ProviderEvent::Reasoning(t.to_string()));
                            }
                        }
                    }
                    Some("tool_use") => {
                        if !text.trim().is_empty() {
                            let _ = events.send(ProviderEvent::Message(std::mem::take(&mut text)));
                        }
                        let id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_string();
                        st.tool_names.insert(id.clone(), name.clone());
                        let _ = events.send(ProviderEvent::ToolStarted {
                            id,
                            name,
                            input: block.get("input").cloned().unwrap_or(Value::Null),
                        });
                    }
                    _ => {}
                }
            }
            if !text.trim().is_empty() {
                let _ = events.send(ProviderEvent::Message(text));
            }
            let mid = msg
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(u) = msg.get("usage") {
                if mid.is_empty() || st.counted_messages.insert(mid) {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let input = n("input_tokens")
                        + n("cache_creation_input_tokens")
                        + n("cache_read_input_tokens");
                    let output = n("output_tokens");
                    if main {
                        st.last_context = Some(input + output);
                    }
                    let _ = events.send(ProviderEvent::Usage {
                        input,
                        output,
                        cost_usd: None,
                    });
                }
            }
        }
        "user" if v.get("isReplay").and_then(Value::as_bool) == Some(true) => {
            st.prompt_seen = true;
        }
        "user" => {
            let msg = v.get("message").unwrap_or(&Value::Null);
            for block in msg
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                let id = block
                    .get("tool_use_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let name = st
                    .tool_names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "tool".into());
                let _ = events.send(ProviderEvent::ToolFinished {
                    ok: !block
                        .get("is_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    output: result_text(block.get("content")),
                    id,
                    name,
                });
            }
        }
        "rate_limit_event" => {
            let windows = usage_windows(v.get("rate_limit_info").unwrap_or(&Value::Null));
            for (w, rejected) in &windows {
                if *rejected {
                    let _ = events.send(ProviderEvent::Notice(format!(
                        "Claude's {} limit is used up",
                        w.label.to_lowercase()
                    )));
                }
            }
            if !windows.is_empty() {
                let _ = events.send(ProviderEvent::Limits(
                    windows.into_iter().map(|(w, _)| w).collect(),
                ));
            }
        }
        "result" => {
            let ok = v.get("subtype").and_then(Value::as_str) == Some("success")
                && v.get("is_error").and_then(Value::as_bool) != Some(true);
            if ok && !st.prompt_seen {
                // A turn Claude ran before reading our message.
                return Ok(None);
            }
            if ok && st.agents > 0 && !st.interrupting {
                // Background agents are still working; Claude reports on
                // them in a turn of its own once they finish.
                report(v, st, events);
                return Ok(None);
            }
            return finish(v, st, events).map(Some);
        }
        _ => {}
    }
    Ok(None)
}

pub(super) fn permission_request(req: &Value) -> (PermissionRequest, Value) {
    let tool = req
        .get("tool_name")
        .and_then(Value::as_str)
        .unwrap_or("tool")
        .to_string();
    let input = req.get("input").cloned().unwrap_or(Value::Null);
    let title = req
        .get("title")
        .or_else(|| req.get("description"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| describe(&tool, &input));
    let paths = ["file_path", "notebook_path", "path"]
        .iter()
        .filter_map(|k| input.get(*k).and_then(Value::as_str))
        .map(str::to_string)
        .filter(|_| {
            matches!(
                tool.as_str(),
                "Edit" | "MultiEdit" | "Write" | "NotebookEdit"
            )
        })
        .collect();
    let request = PermissionRequest {
        name: String::new(),
        id: req
            .get("tool_use_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        tool,
        title,
        input: input.clone(),
        paths,
    };
    (request, input)
}

fn describe(tool: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    match tool {
        "Bash" => format!("Run `{}`", s("command")),
        "Edit" | "MultiEdit" => format!("Edit {}", s("file_path")),
        "Write" => format!("Write {}", s("file_path")),
        "WebFetch" => format!("Fetch {}", s("url")),
        other => other.to_string(),
    }
}

fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Cost and context from a result, whether or not it ends the turn.
fn report(v: &Value, st: &mut TurnState, events: &EventTx) {
    if let Some(cost) = v
        .get("total_cost_usd")
        .and_then(Value::as_f64)
        .filter(|_| !st.on_plan)
    {
        let new = cost - st.cost_sent;
        if new > 0.0 {
            st.cost_sent = cost;
            let _ = events.send(ProviderEvent::Usage {
                input: 0,
                output: 0,
                cost_usd: Some(new),
            });
        }
    }
    let limit = v
        .get("modelUsage")
        .and_then(Value::as_object)
        .and_then(|m| {
            m.values()
                .filter_map(|u| u.get("contextWindow").and_then(Value::as_u64))
                .max()
        });
    if let (Some(used), Some(limit)) = (st.last_context, limit) {
        let _ = events.send(ProviderEvent::Context { used, limit });
    }
}

fn finish(v: &Value, st: &mut TurnState, events: &EventTx) -> Result<TurnEnd, ProviderError> {
    report(v, st, events);
    let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or("");
    let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    if !is_error && subtype == "success" {
        return Ok(TurnEnd::Completed);
    }
    if subtype == "error_max_turns" {
        let _ = events.send(ProviderEvent::Notice(
            "Claude stopped at its turn limit".into(),
        ));
        return Ok(TurnEnd::Completed);
    }
    if st.interrupting {
        return Ok(TurnEnd::Interrupted);
    }
    let mut message = v
        .get("result")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default();
    if message.trim().is_empty() {
        message = v
            .get("errors")
            .and_then(Value::as_array)
            .map(|e| {
                e.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Claude Code ended the turn with `{subtype}`"));
    }
    if st.resuming && !st.saw_init && subtype == "error_during_execution" {
        return Err(ProviderError::new(ErrorClass::SessionLost, message));
    }
    let status = v.get("api_error_status").and_then(Value::as_u64);
    let class = match status {
        Some(401 | 403) => ErrorClass::Auth,
        Some(429) => ErrorClass::RateLimit,
        Some(413) => ErrorClass::ContextOverflow,
        Some(400) => ErrorClass::BadRequest,
        Some(500..=599) => ErrorClass::Overloaded,
        _ => ErrorClass::Unknown,
    };
    if let Some(code) = status {
        message = format!("{message} (HTTP {code})");
    }
    Err(ProviderError::new(class, message))
}
