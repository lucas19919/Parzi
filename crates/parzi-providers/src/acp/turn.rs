//! One turn on an ACP agent: opening or resuming its session, choosing the
//! model and effort, sending the prompt and following it to the end.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::jsonrpc::{Incoming, Peer, RpcError};
use crate::process::STOP_GRACE;
use crate::types::{
    or_cancel, sleep_until, ErrorClass, EventTx, PermissionDecision, PermissionGate,
    PermissionRequest, ProviderError, ProviderEvent, TurnEnd, TurnSpec, LOGIN_HINT,
};

use super::log_watch::LoggedFailure;
use super::models::{remember_models, session_models};
use super::pool::{is_replay, Opened, Reused};
use super::updates::{listed_commands, update, Buffers, Names, Seen};
use super::Agent;

const AUTH_REQUIRED: i64 = -32000;

/// Subagents an agent runs in the background (Grok's spawn_subagent). The
/// prompt answers as soon as the agent ends its own turn, but the subagents
/// keep working, ask for permissions, and wake the agent for a turn of its
/// own when they finish. The process has to stay with the turn until then.
#[derive(Default)]
struct Background {
    running: HashSet<String>,
    /// A finished subagent will wake the agent for one more turn.
    wake: bool,
    /// The prompt we sent: its own turn_completed is not the wake turn.
    prompt: Option<String>,
}

impl Background {
    fn note(&mut self, u: &Value) {
        let id = || {
            u.get("subagent_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
            "subagent_spawned" => {
                self.running.insert(id());
                if self.prompt.is_none() {
                    self.prompt = u
                        .get("parent_prompt_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
            "subagent_finished" => {
                self.running.remove(&id());
                if u.get("will_wake").and_then(Value::as_bool) == Some(true) {
                    self.wake = true;
                }
            }
            "turn_completed" => {
                let of = u.get("prompt_id").and_then(Value::as_str);
                if of.is_none() || of != self.prompt.as_deref() {
                    self.wake = false;
                }
            }
            _ => {}
        }
    }

    fn busy(&self) -> bool {
        !self.running.is_empty() || self.wake
    }
}

/// A turn the agent ran on its own after subagents woke it has no prompt
/// answer to carry its usage, so take it from its turn_completed.
fn woken_usage(u: &Value, ours: Option<&str>, events: &EventTx) {
    if u.get("sessionUpdate").and_then(Value::as_str) != Some("turn_completed") {
        return;
    }
    let of = u.get("prompt_id").and_then(Value::as_str);
    if of.is_some() && of == ours {
        return;
    }
    let Some(usage) = u.get("usage").filter(|v| v.is_object()) else {
        return;
    };
    let n = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
    let cost = usage
        .get("costUsdTicks")
        .and_then(Value::as_f64)
        .map(|t| t / 1e10);
    let _ = events.send(ProviderEvent::Usage {
        input: n("inputTokens"),
        output: n("outputTokens"),
        cost_usd: cost,
    });
}

fn update_of<'a>(method: &str, params: &'a Value, sid: &str) -> Option<&'a Value> {
    if !matches!(method, "session/update" | "_x.ai/session_notification") {
        return None;
    }
    let ours = params
        .get("sessionId")
        .and_then(Value::as_str)
        .is_none_or(|s| s == sid);
    ours.then(|| params.get("update")).flatten()
}

const COMMANDS_WAIT: Duration = Duration::from_secs(3);
pub(super) const POST_USAGE_SETTLE: Duration =
    Duration::from_millis(if cfg!(test) { 120 } else { 20_000 });

fn rpc_failure(agent: Agent, e: RpcError) -> ProviderError {
    match e.code {
        AUTH_REQUIRED => ProviderError::new(
            ErrorClass::Auth,
            format!("{} is not signed in. {LOGIN_HINT}", agent.name),
        ),
        RpcError::CLOSED | RpcError::TIMEOUT => ProviderError::process(e.to_string()),
        _ => ProviderError::sniffed(ErrorClass::Unknown, format!("{}: {e}", agent.name)),
    }
}

struct Answerer {
    peer: Arc<Peer>,
    gate: Arc<dyn PermissionGate>,
    names: Names,
    cancel_sent: CancellationToken,
}

impl Answerer {
    async fn answer(&self, id: Value, method: &str, params: Value) {
        if method == "session/request_permission" {
            let (peer, gate, sent) = (
                self.peer.clone(),
                self.gate.clone(),
                self.cancel_sent.clone(),
            );
            let names = self.names.clone();
            tokio::spawn(async move { permission(&peer, id, &params, gate, &names, &sent).await });
        } else {
            let _ = self
                .peer
                .respond_error(id, -32601, &format!("Parzi does not offer {method}"))
                .await;
        }
    }

    async fn meanwhile<T>(
        &self,
        work: impl std::future::Future<Output = T>,
        incoming: &mut mpsc::UnboundedReceiver<Incoming>,
        held: &mut Vec<Incoming>,
    ) -> T {
        tokio::pin!(work);
        loop {
            tokio::select! {
                out = &mut work => return out,
                Some(msg) = incoming.recv() => match msg {
                    Incoming::Request { id, method, params } => self.answer(id, &method, params).await,
                    other => held.push(other),
                },
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drive(
    peer: &Arc<Peer>,
    incoming: &mut mpsc::UnboundedReceiver<Incoming>,
    init: &Value,
    agent: Agent,
    spec: &TurnSpec,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
    reused: Option<Reused>,
    opened: &mut Opened,
) -> Result<TurnEnd, ProviderError> {
    let caps = init.get("agentCapabilities").unwrap_or(&Value::Null);
    let http_mcp = caps
        .pointer("/mcpCapabilities/http")
        .and_then(Value::as_bool)
        == Some(true);
    let resume_rpc = caps
        .pointer("/sessionCapabilities/resume")
        .is_some_and(|v| !v.is_null());
    // session/load is the stable way back into a session: the agent replays
    // the conversation first, which Parzi already has and drops.
    let load_rpc = caps.get("loadSession").and_then(Value::as_bool) == Some(true);
    let can_resume = resume_rpc || load_rpc;
    let images_ok = caps
        .pointer("/promptCapabilities/image")
        .and_then(Value::as_bool)
        == Some(true);
    let mcp_servers = match &spec.tools {
        Some(t) if http_mcp => json!([{
            "type": "http",
            "name": t.name,
            "url": t.url,
            "headers": [{"name": "Authorization", "value": format!("Bearer {}", t.token)}],
        }]),
        Some(_) => {
            let _ = events.send(ProviderEvent::Notice(format!(
                "{} cannot reach Parzi's tools (it does not take HTTP tool servers)",
                agent.name
            )));
            json!([])
        }
        None => json!([]),
    };
    let cwd = spec.cwd.display().to_string();
    let limit = Duration::from_secs(120);
    let earlier = spec
        .resume
        .as_ref()
        .and_then(|r| r.get("session_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let answers = Answerer {
        peer: peer.clone(),
        gate,
        names: Names::default(),
        cancel_sent: CancellationToken::new(),
    };
    let mut held: Vec<Incoming> = vec![];
    let mut fresh = true;
    let mut session = Value::Null;
    let mut sid = String::new();
    let live_model = reused.as_ref().map(|r| r.model.clone());
    let mut commands = vec![];
    if let Some(r) = reused {
        session = r.session;
        sid = r.sid;
        commands = r.commands;
        fresh = false;
    } else if let Some(id) = earlier.filter(|_| can_resume) {
        let method = if resume_rpc {
            "session/resume"
        } else {
            "session/load"
        };
        let resume = peer.request_within(
            method,
            json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp_servers}),
            limit,
        );
        let resumed = or_cancel(cancel, answers.meanwhile(resume, incoming, &mut held)).await;
        match resumed {
            None => return Ok(TurnEnd::Interrupted),
            Some(Ok(v)) => {
                if !resume_rpc {
                    // The replay came before the answer, so it is all here:
                    // held already, or still queued.
                    while let Ok(m) = incoming.try_recv() {
                        match m {
                            Incoming::Request { id, method, params } => {
                                answers.answer(id, &method, params).await;
                            }
                            other => held.push(other),
                        }
                    }
                    held.retain(|m| !is_replay(m));
                }
                session = v;
                sid = id;
                fresh = false;
            }
            Some(Err(e)) if e.code != AUTH_REQUIRED && e.not_found() => {
                return Err(ProviderError::new(
                    ErrorClass::SessionLost,
                    format!("{} could not resume the conversation: {e}", agent.name),
                ));
            }
            Some(Err(e)) => return Err(rpc_failure(agent, e)),
        }
    }
    if fresh {
        let open = peer.request_within(
            "session/new",
            json!({"cwd": cwd, "mcpServers": mcp_servers}),
            limit,
        );
        let opened = or_cancel(cancel, answers.meanwhile(open, incoming, &mut held)).await;
        let Some(opened) = opened else {
            return Ok(TurnEnd::Interrupted);
        };
        session = opened.map_err(|e| rpc_failure(agent, e))?;
        sid = session
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                ProviderError::new(
                    ErrorClass::Unknown,
                    format!("{} opened a session without an id", agent.name),
                )
            })?;
    }
    remember_models(agent.id, &session_models(&session));
    opened.sid = sid.clone();
    opened.session = session.clone();
    if can_resume {
        let _ = events.send(ProviderEvent::Session {
            resume: json!({"session_id": sid}),
        });
    }
    let wanted = spec.model.as_deref().filter(|m| !m.is_empty());
    let same_model = live_model.is_some_and(|m| m.as_deref() == wanted);
    if let Some(model) = wanted.filter(|_| !same_model) {
        let chosen = select_model(peer, &session, &sid, model, agent, events);
        let chosen = answers.meanwhile(chosen, incoming, &mut held);
        match or_cancel(cancel, chosen).await {
            None => return Ok(TurnEnd::Interrupted),
            Some(Err(e)) => return Err(e),
            Some(Ok(())) => {}
        }
    }
    if let Some(effort) = spec.effort.as_deref().filter(|e| !e.is_empty()) {
        let set = select_effort(peer, &session, &sid, effort);
        let set = answers.meanwhile(set, incoming, &mut held);
        if or_cancel(cancel, set).await.is_none() {
            return Ok(TurnEnd::Interrupted);
        }
    }
    for msg in &held {
        if let Incoming::Notification { method, params } = msg {
            if let Some(list) = update_of(method, params, &sid).and_then(listed_commands) {
                commands = list;
            }
        }
    }
    if spec.compact {
        if fresh {
            return Err(ProviderError::new(
                ErrorClass::Unsupported,
                format!("{} has no conversation here to compact", agent.name),
            ));
        }
        let lists = |c: &[String]| c.iter().any(|n| n == "compact");
        if !agent.compacts && !lists(&commands) {
            let wait = async {
                while let Some(msg) = incoming.recv().await {
                    match msg {
                        Incoming::Request { id, method, params } => {
                            answers.answer(id, &method, params).await;
                        }
                        Incoming::Notification { method, params } => {
                            let list = update_of(&method, &params, &sid).and_then(listed_commands);
                            held.push(Incoming::Notification { method, params });
                            if let Some(list) = list {
                                return Some(list);
                            }
                        }
                        Incoming::Raw(_) => {}
                    }
                }
                None
            };
            if let Ok(Some(list)) = tokio::time::timeout(COMMANDS_WAIT, wait).await {
                commands = list;
            }
            if !lists(&commands) {
                return Err(ProviderError::new(
                    ErrorClass::Unsupported,
                    format!("{} cannot compact its conversation", agent.name),
                ));
            }
        }
    }
    opened.commands.clone_from(&commands);
    let mut text = if spec.compact {
        format!("/compact {}", spec.prompt.trim())
            .trim_end()
            .to_string()
    } else {
        spec.prompt.clone()
    };
    if fresh {
        if let Some(i) = spec
            .instructions
            .as_deref()
            .filter(|i| !i.trim().is_empty())
        {
            text = format!("<instructions>\n{i}\n</instructions>\n\n{text}");
        }
    }
    let mut prompt = vec![json!({"type": "text", "text": text})];
    if images_ok {
        for p in &spec.images {
            match crate::image_base64(p) {
                Some((mime, data)) => {
                    prompt.push(json!({"type": "image", "mimeType": mime, "data": data}));
                }
                None => {
                    let _ = events.send(ProviderEvent::Notice(format!(
                        "{} was not sent: only PNG, JPEG, GIF or WebP images go",
                        p.display()
                    )));
                }
            }
        }
    } else if !spec.images.is_empty() {
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} takes no images; sent text only",
            agent.name
        )));
    }
    if cancel.is_cancelled() {
        return Ok(TurnEnd::Interrupted);
    }
    opened.prompted = true;
    let (done_tx, mut done_rx) = tokio::sync::oneshot::channel();
    {
        let (peer, params) = (peer.clone(), json!({"sessionId": sid, "prompt": prompt}));
        tokio::spawn(async move {
            let _ = done_tx.send(peer.request("session/prompt", params).await);
        });
    }
    let mut seen = Seen {
        buffers: Buffers::default(),
        names: answers.names.clone(),
        last_cost: if fresh {
            Some(0.0)
        } else {
            spec.resume
                .as_ref()
                .and_then(|r| r.get("cost"))
                .and_then(Value::as_f64)
        },
        commands,
        context: None,
        open_tools: HashMap::new(),
        open_commands: HashSet::new(),
        subagents: false,
        text_seq: 0,
        usage_after_reply: false,
    };
    for msg in held {
        if let Incoming::Notification { method, params } = msg {
            if let Some(u) = update_of(&method, &params, &sid) {
                update(u, &sid, can_resume, &mut seen, events);
            }
        }
    }
    let mut silent = (agent.error_log)().map(|path| LoggedFailure::new(path, &sid));
    let mut interrupting = false;
    let mut stop_by: Option<tokio::time::Instant> = None;
    let mut open = true;
    let mut background = Background::default();
    // The prompt was answered but background subagents still work.
    let mut answered = false;
    // Some ACP servers in long sessions stream the whole reply and usage_update
    // with no open tools left, then never answer session/prompt. Settle cleanly
    // after a quiet grace window and drop the wedged connection instead of
    // hanging until the 20-minute idle cap.
    let mut settle_by: Option<tokio::time::Instant> = None;
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled(), if !interrupting => {
                interrupting = true;
                settle_by = None;
                stop_by = Some(tokio::time::Instant::now() + STOP_GRACE);
                let _ = peer.notify("session/cancel", json!({"sessionId": sid})).await;
                answers.cancel_sent.cancel();
            }
            () = sleep_until(stop_by) => {
                seen.buffers.flush(events);
                return Ok(TurnEnd::Interrupted);
            }
            () = sleep_until(settle_by), if !interrupting && !answered => {
                tracing::warn!(
                    session = %sid,
                    agent = agent.id,
                    "agent replied and reported usage, then went silent without ending the prompt; settling turn cleanly"
                );
                seen.buffers.flush(events);
                opened.commands.clone_from(&seen.commands);
                opened.stalled = true;
                let _ = peer.notify("session/cancel", json!({"sessionId": sid})).await;
                return Ok(TurnEnd::Completed);
            }
            msg = incoming.recv(), if open => {
                let Some(msg) = msg else {
                    open = false;
                    if answered {
                        seen.buffers.flush(events);
                        return Ok(TurnEnd::Completed);
                    }
                    continue;
                };
                match msg {
                    Incoming::Notification { method, params } => {
                        if let Some(u) = update_of(&method, &params, &sid) {
                            background.note(u);
                            update(u, &sid, can_resume, &mut seen, events);
                            if answered {
                                woken_usage(u, background.prompt.as_deref(), events);
                                if !background.busy() {
                                    seen.buffers.flush(events);
                                    return Ok(TurnEnd::Completed);
                                }
                            } else if !interrupting
                                && !background.busy()
                                && !seen.subagents
                                && seen.usage_after_reply
                                && !seen.tools_running()
                            {
                                settle_by = Some(tokio::time::Instant::now() + POST_USAGE_SETTLE);
                            } else {
                                settle_by = None;
                            }
                        }
                    }
                    Incoming::Request { id, method, params } => {
                        seen.usage_after_reply = false;
                        settle_by = None;
                        answers.answer(id, &method, params).await;
                    }
                    Incoming::Raw(_) => {}
                }
            }
            done = &mut done_rx, if !answered => {
                seen.buffers.flush(events);
                opened.commands.clone_from(&seen.commands);
                let answer = done.unwrap_or_else(|_| {
                    Err(RpcError {
                        code: RpcError::CLOSED,
                        message: format!("{} exited before it answered", agent.name),
                        data: None,
                    })
                });
                let answer = match answer {
                    Ok(v) => v,
                    Err(_) if interrupting => return Ok(TurnEnd::Interrupted),
                    Err(e) if e.code == RpcError::CLOSED => {
                        let sentence = e.to_string();
                        tracing::warn!("{} closed during the turn: {sentence}", agent.name);
                        let _ = events.send(ProviderEvent::Notice(sentence));
                        seen.buffers.flush(events);
                        return Ok(TurnEnd::Interrupted);
                    }
                    Err(e) => return Err(rpc_failure(agent, e)),
                };
                if let Some(u) = answer.get("usage").filter(|u| !u.is_null()) {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let _ = events.send(ProviderEvent::Usage { input: n("inputTokens"), output: n("outputTokens"), cost_usd: None });
                } else if let Some(u) = answer.pointer("/_meta/usage").filter(|u| u.is_object()) {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let cost = u.get("costUsdTicks").and_then(Value::as_f64).map(|t| t / 1e10);
                    let _ = events.send(ProviderEvent::Usage { input: n("inputTokens"), output: n("outputTokens"), cost_usd: cost });
                    let used = seen.context.unwrap_or_else(|| n("totalTokens").max(n("inputTokens") + n("outputTokens")));
                    if let Some(limit) = context_window(&session, spec.model.as_deref()).filter(|_| used > 0) {
                        let _ = events.send(ProviderEvent::Context { used, limit });
                    }
                }
                let reason = answer.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn");
                opened.stop_answered = reason == "cancelled" || interrupting;
                let end = match reason {
                    "cancelled" => Ok(TurnEnd::Interrupted),
                    "refusal" => Err(ProviderError::new(ErrorClass::BadRequest, format!("{} refused to continue", agent.name))),
                    "max_tokens" => {
                        let _ = events.send(ProviderEvent::Notice(format!("{} hit its output limit", agent.name)));
                        Ok(TurnEnd::Completed)
                    }
                    "max_turn_requests" => {
                        let _ = events.send(ProviderEvent::Notice(format!("{} hit its step limit", agent.name)));
                        Ok(TurnEnd::Completed)
                    }
                    _ if interrupting => Ok(TurnEnd::Interrupted),
                    _ => Ok(TurnEnd::Completed),
                };
                if matches!(end, Ok(TurnEnd::Completed)) && background.busy() && open {
                    answered = true;
                    continue;
                }
                return end;
            }
            () = sleep_until(silent.as_ref().map(|w| w.next)), if !interrupting => {
                let Some(watch) = silent.as_mut() else { continue };
                if let Some(why) = watch.check().await {
                    tracing::warn!(session = %sid, "{} went silent after an error it logged: {why}", agent.name);
                    seen.buffers.flush(events);
                    return Err(ProviderError::sniffed(
                        ErrorClass::Unknown,
                        format!("{} stopped: {why}", agent.name),
                    ));
                }
            }
        }
    }
}

fn context_window(session: &Value, wanted: Option<&str>) -> Option<u64> {
    let models = session.get("models")?;
    let current = wanted
        .filter(|m| !m.is_empty())
        .or_else(|| models.get("currentModelId").and_then(Value::as_str))?;
    models
        .get("availableModels")?
        .as_array()?
        .iter()
        .find(|m| m.get("modelId").and_then(Value::as_str) == Some(current))?
        .pointer("/_meta/totalContextTokens")
        .and_then(Value::as_u64)
}

async fn select_model(
    peer: &Peer,
    session: &Value,
    sid: &str,
    model: &str,
    agent: Agent,
    events: &EventTx,
) -> Result<(), ProviderError> {
    let limit = Duration::from_secs(30);
    let has_model_option = session
        .get("configOptions")
        .and_then(Value::as_array)
        .is_some_and(|opts| {
            opts.iter()
                .any(|o| o.get("id").and_then(Value::as_str) == Some("model"))
        });
    let result = if has_model_option {
        peer.request_within(
            "session/set_config_option",
            json!({"sessionId": sid, "configId": "model", "value": model}),
            limit,
        )
        .await
        .map(|_| ())
    } else if session.get("models").is_some_and(|m| !m.is_null()) {
        peer.request_within(
            "session/set_model",
            json!({"sessionId": sid, "modelId": model}),
            limit,
        )
        .await
        .map(|_| ())
    } else {
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} offers no model choice here: it runs its own, not {model}",
            agent.name
        )));
        Ok(())
    };
    // Going on would run the work on a model nobody chose, so the turn stops here.
    result.map_err(|e| {
        let why = format!(
            "{} would not switch to {model}, so nothing ran: {e}",
            agent.name
        );
        if e.code == RpcError::TIMEOUT || e.code == RpcError::CLOSED {
            ProviderError::process(why)
        } else {
            ProviderError::new(ErrorClass::BadRequest, why)
        }
    })
}

async fn select_effort(peer: &Peer, session: &Value, sid: &str, effort: &str) {
    let limit = Duration::from_secs(15);
    let has_effort_option = session
        .get("configOptions")
        .and_then(Value::as_array)
        .is_some_and(|opts| {
            opts.iter().any(|o| {
                matches!(
                    o.get("id").and_then(Value::as_str),
                    Some("effort" | "effortLevel" | "reasoningEffort")
                )
            })
        });
    if !has_effort_option {
        return;
    }
    for id in ["effort", "effortLevel", "reasoningEffort"] {
        let ok = peer
            .request_within(
                "session/set_config_option",
                json!({"sessionId": sid, "configId": id, "value": effort}),
                limit,
            )
            .await
            .is_ok();
        if ok {
            return;
        }
    }
}

pub(super) fn option_for(options: &[Value], decision: &PermissionDecision) -> Option<String> {
    let prefer: &[&str] = match decision {
        PermissionDecision::Allow => &["allow_once", "reject_once", "reject_always"],
        PermissionDecision::Deny(_) => &["reject_once", "reject_always"],
    };
    prefer.iter().find_map(|kind| {
        options
            .iter()
            .find(|o| o.get("kind").and_then(Value::as_str) == Some(kind))
            .and_then(|o| o.get("optionId").and_then(Value::as_str))
            .map(str::to_string)
    })
}

async fn permission(
    peer: &Peer,
    id: Value,
    params: &Value,
    gate: Arc<dyn PermissionGate>,
    names: &Names,
    cancelled: &CancellationToken,
) {
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    let locations: Vec<String> = call
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|l| l.get("path").and_then(Value::as_str).map(str::to_string))
        .collect();
    let kind = match call.get("kind").and_then(Value::as_str) {
        Some(k) => k,
        None if !locations.is_empty() => "edit",
        None => "other",
    };
    let paths = if matches!(kind, "edit" | "delete" | "move") {
        locations
    } else {
        vec![]
    };
    let call_id = call
        .get("toolCallId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let name = names
        .lock()
        .ok()
        .and_then(|n| n.get(&call_id).cloned())
        .unwrap_or_default();
    let request = PermissionRequest {
        id: call_id,
        tool: kind.to_string(),
        name,
        title: call
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_string(),
        input: call.get("rawInput").cloned().unwrap_or(Value::Null),
        paths,
    };
    let options: Vec<Value> = params
        .get("options")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    tracing::debug!(
        "permission asked: {} ({}), options {:?}",
        request.title,
        request.tool,
        options
            .iter()
            .filter_map(|o| o.get("kind").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
    );
    let decision = or_cancel(cancelled, gate.decide(request)).await;
    tracing::debug!("permission decided: {decision:?}");
    let chosen =
        decision.and_then(|d| option_for(&options, &d).filter(|_| !cancelled.is_cancelled()));
    let outcome = match chosen {
        Some(option_id) => json!({"outcome": {"outcome": "selected", "optionId": option_id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    };
    let _ = peer.respond(id, outcome).await;
}
