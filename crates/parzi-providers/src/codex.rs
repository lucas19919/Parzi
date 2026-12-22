use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use parzi_core::config::Billing;

use crate::billing::{agent_env, enforce, key_login};
use crate::jsonrpc::{Incoming, Peer, RpcError};
use crate::process::{self, Proc, STOP_GRACE};
use crate::types::{
    or_cancel, sleep_until, tail, ErrorClass, EventTx, ModelInfo, PermissionDecision,
    PermissionGate, PermissionRequest, Provider, ProviderError, ProviderEvent, ProviderStatus,
    State, TurnEnd, TurnSpec, UsageWindow, INSTALL_HINT,
};

mod turn;

use turn::Turn;

pub const ID: &str = "codex";

pub struct Codex {
    binary: String,
    billing: Billing,
}

impl Codex {
    pub fn new(binary: &str, billing: Billing) -> Self {
        Self {
            binary: binary.to_string(),
            billing,
        }
    }

    fn program(&self) -> Option<PathBuf> {
        process::resolve(if self.binary.trim().is_empty() {
            "codex"
        } else {
            &self.binary
        })
    }
}

struct Server {
    proc: Proc,
    peer: Arc<Peer>,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    version: Option<String>,
}

async fn open(program: &Path, cwd: &Path, billing: Billing) -> Result<Server, ProviderError> {
    process::existing_folder(cwd)?;
    let env = agent_env(ID, billing);
    let mut proc = Proc::spawn(program, &["app-server".to_string()], cwd, &env)
        .map_err(|e| ProviderError::process(process::start_error("Codex", program, &e)))?;
    let (Some(stdin), Some(stdout)) = (proc.child.stdin.take(), proc.child.stdout.take()) else {
        proc.kill().await;
        return Err(ProviderError::process("Codex started without stdio"));
    };
    let (peer, incoming) = Peer::start("Codex", stdout, stdin);
    let init = peer
        .request_within(
            "initialize",
            json!({"clientInfo": {"name": "parzi", "title": "Parzi", "version": env!("CARGO_PKG_VERSION")}}),
            Duration::from_secs(30),
        )
        .await;
    let init = match init {
        Ok(v) => v,
        Err(e) => {
            let err = ProviderError::process(format!(
                "Codex app-server did not start: {e} {}",
                tail(&proc.stderr(), 400)
            ));
            proc.kill().await;
            return Err(err);
        }
    };
    let _ = peer.notify("initialized", Value::Null).await;
    let version = init
        .get("userAgent")
        .and_then(Value::as_str)
        .and_then(|ua| ua.split('/').nth(1))
        .and_then(|rest| rest.split_whitespace().next())
        .map(str::to_string);
    Ok(Server {
        proc,
        peer,
        incoming,
        version,
    })
}

#[async_trait::async_trait]
impl Provider for Codex {
    fn id(&self) -> &'static str {
        ID
    }

    fn gated(&self) -> bool {
        true
    }

    async fn status(&self) -> ProviderStatus {
        let Some(program) = self.program() else {
            return ProviderStatus::new(ID, State::NotInstalled, "");
        };
        let mut server = match open(&program, &std::env::temp_dir(), self.billing).await {
            Ok(s) => s,
            Err(e) => return ProviderStatus::new(ID, State::Error, e.message),
        };
        let status = probe(&server.peer, server.version.clone()).await;
        server.proc.kill().await;
        enforce(status, self.billing)
    }

    /// What Codex's `/status` shows: `account/rateLimits/read` on a short
    /// app-server session.
    async fn usage(&self) -> Option<Vec<UsageWindow>> {
        if self.billing != Billing::Subscription {
            return None;
        }
        let program = self.program()?;
        let mut server = open(&program, &std::env::temp_dir(), self.billing)
            .await
            .ok()?;
        let read = server
            .peer
            .request_within(
                "account/rateLimits/read",
                Value::Null,
                Duration::from_secs(20),
            )
            .await;
        server.proc.kill().await;
        let w = windows(read.ok()?.get("rateLimits").unwrap_or(&Value::Null));
        (!w.is_empty()).then_some(w)
    }

    async fn run_turn(
        &self,
        spec: TurnSpec,
        gate: Arc<dyn PermissionGate>,
        events: EventTx,
        cancel: CancellationToken,
    ) -> Result<TurnEnd, ProviderError> {
        let program = self.program().ok_or_else(|| {
            ProviderError::process(format!("Codex is not installed. {INSTALL_HINT}"))
        })?;
        let Some(server) = or_cancel(&cancel, open(&program, &spec.cwd, self.billing)).await else {
            return Ok(TurnEnd::Interrupted);
        };
        let mut server = server?;
        if self.billing == Billing::Subscription && on_api_key(&server.peer).await {
            server.proc.kill().await;
            return Err(ProviderError::new(ErrorClass::Auth, key_login("Codex")));
        }
        let outcome = drive(
            &server.peer,
            &mut server.incoming,
            &spec,
            gate,
            &events,
            &cancel,
        )
        .await;
        let outcome = match outcome {
            Err(e) if e.class == ErrorClass::Process => Err(ProviderError::process(format!(
                "{} {}",
                e.message,
                tail(&server.proc.stderr(), 600)
            ))),
            other => other,
        };
        server.proc.kill().await;
        outcome
    }
}

async fn on_api_key(peer: &Peer) -> bool {
    peer.request_within("account/read", json!({}), Duration::from_secs(20))
        .await
        .is_ok_and(|a| is_api_key(&a))
}

fn is_api_key(account: &Value) -> bool {
    account.pointer("/account/type").and_then(Value::as_str) == Some("apiKey")
}

async fn probe(peer: &Peer, version: Option<String>) -> ProviderStatus {
    let limit = Duration::from_secs(20);
    let account = match peer.request_within("account/read", json!({}), limit).await {
        Ok(v) => v,
        Err(e) => {
            let mut s =
                ProviderStatus::new(ID, State::Error, format!("Codex account check failed: {e}"));
            s.version = version;
            return s;
        }
    };
    let signed_in = account.get("account").is_some_and(|a| !a.is_null());
    if !signed_in && account.get("requiresOpenaiAuth").and_then(Value::as_bool) == Some(true) {
        let mut s = ProviderStatus::new(ID, State::SignedOut, "");
        s.version = version;
        return s;
    }
    let mut s = ProviderStatus::new(ID, State::Ready, "");
    s.version = version;
    s.account = account.get("account").and_then(account_label);
    s.models = list_models(peer).await;
    if !is_api_key(&account) {
        if let Ok(r) = peer
            .request_within("account/rateLimits/read", Value::Null, limit)
            .await
        {
            s.usage = windows(r.get("rateLimits").unwrap_or(&Value::Null));
        }
    }
    s
}

fn account_label(a: &Value) -> Option<String> {
    match a.get("type").and_then(Value::as_str)? {
        "chatgpt" => Some(match a.get("planType").and_then(Value::as_str) {
            Some(plan) if !plan.is_empty() => format!("ChatGPT {}", title_case(plan)),
            _ => "ChatGPT".to_string(),
        }),
        "apiKey" => Some("API key".into()),
        other => Some(title_case(other)),
    }
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

async fn list_models(peer: &Peer) -> Vec<ModelInfo> {
    let mut out = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..5 {
        let params = match &cursor {
            Some(c) => json!({"cursor": c}),
            None => json!({}),
        };
        let Ok(page) = peer
            .request_within("model/list", params, Duration::from_secs(20))
            .await
        else {
            break;
        };
        for m in page
            .get("data")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if m.get("hidden").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(id) = m
                .get("model")
                .or_else(|| m.get("id"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            out.push(ModelInfo {
                id: id.to_string(),
                name: m
                    .get("displayName")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_string(),
                is_default: m.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                efforts: m
                    .get("supportedReasoningEfforts")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|e| e.get("reasoningEffort").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                images: None,
                ..Default::default()
            });
        }
        cursor = page
            .get("nextCursor")
            .and_then(Value::as_str)
            .map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    out
}

fn windows(snapshot: &Value) -> Vec<UsageWindow> {
    let mut out = vec![];
    for key in ["primary", "secondary"] {
        let Some(w) = snapshot.get(key).filter(|w| !w.is_null()) else {
            continue;
        };
        let Some(used) = w.get("usedPercent").and_then(Value::as_f64) else {
            continue;
        };
        let mins = w.get("windowDurationMins").and_then(Value::as_u64);
        let label = match mins {
            Some(m) if m <= 6 * 60 => "Session".to_string(),
            Some(m) if m >= 25 * 24 * 60 => "Monthly".to_string(),
            Some(m) if m >= 6 * 24 * 60 => "Weekly".to_string(),
            Some(m) => format!("{} h", m / 60),
            None => title_case(key),
        };
        out.push(UsageWindow {
            label,
            used_percent: used.clamp(0.0, 100.0),
            resets_at: w.get("resetsAt").and_then(Value::as_u64),
            ..Default::default()
        });
    }
    out
}

const APPROVAL: &str = "untrusted";
const SANDBOX: &str = "read-only";

/// How long Codex lets one call to Parzi's tools run. Codex's own default
/// (60s) cuts off the calls that wait on purpose: an approval card waits up to
/// 15 minutes by default and the shell.exec it allows then runs up to 10,
/// ask.user waits 5 and a spawn that waits for its child 3.
const PARZI_TOOL_TIMEOUT_SECS: f64 = 1800.0;
/// Parzi's tool server is already listening on this machine; this only covers a
/// slow start on a busy one.
const PARZI_STARTUP_TIMEOUT_SECS: f64 = 30.0;

fn tools_config(t: &crate::types::ToolServer) -> Value {
    json!({"mcp_servers": {t.name.clone(): {
        "url": t.url,
        "startup_timeout_sec": PARZI_STARTUP_TIMEOUT_SECS,
        "tool_timeout_sec": PARZI_TOOL_TIMEOUT_SECS,
    }}})
}

fn thread_id(v: &Value) -> Option<String> {
    v.pointer("/thread/id")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn effort(e: &str) -> &str {
    match e {
        "extra" | "ultra" | "max" => "xhigh",
        other => other,
    }
}

async fn drive(
    peer: &Arc<Peer>,
    incoming: &mut mpsc::UnboundedReceiver<Incoming>,
    spec: &TurnSpec,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
) -> Result<TurnEnd, ProviderError> {
    let mut thread = json!({
        "cwd": spec.cwd.display().to_string(),
        "approvalPolicy": APPROVAL,
        "sandbox": SANDBOX,
    });
    if let Some(m) = spec.model.as_deref().filter(|m| !m.is_empty()) {
        thread["model"] = json!(m);
    }
    if let Some(i) = spec
        .instructions
        .as_deref()
        .filter(|i| !i.trim().is_empty())
    {
        thread["developerInstructions"] = json!(i);
    }
    if let Some(t) = &spec.tools {
        thread["config"] = tools_config(t);
    }
    let limit = Duration::from_secs(60);
    let resume = spec
        .resume
        .as_ref()
        .and_then(|r| r.get("thread_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if spec.compact && resume.is_none() {
        return Err(ProviderError::new(
            ErrorClass::Unsupported,
            "Codex has no conversation here to compact",
        ));
    }
    let tid = match resume {
        Some(tid) => {
            let mut p = thread.clone();
            p["threadId"] = json!(tid);
            match or_cancel(cancel, peer.request_within("thread/resume", p, limit)).await {
                None => return Ok(TurnEnd::Interrupted),
                Some(Ok(v)) => thread_id(&v).unwrap_or(tid),
                Some(Err(e)) if e.not_found() => {
                    return Err(ProviderError::new(
                        ErrorClass::SessionLost,
                        format!("Codex could not resume the conversation: {e}"),
                    ));
                }
                Some(Err(e)) => return Err(rpc_failure(e)),
            }
        }
        None => match or_cancel(cancel, start_thread(peer, thread, limit)).await {
            None => return Ok(TurnEnd::Interrupted),
            Some(tid) => tid?,
        },
    };
    let _ = events.send(ProviderEvent::Session {
        resume: json!({"thread_id": tid}),
    });
    if spec.compact {
        let ask = peer.request_within("thread/compact/start", json!({"threadId": tid}), limit);
        let Some(asked) = or_cancel(cancel, ask).await else {
            return Ok(TurnEnd::Interrupted);
        };
        asked.map_err(rpc_failure)?;
        return follow(
            peer,
            incoming,
            Turn::new(tid, String::new()),
            gate,
            events,
            cancel,
        )
        .await;
    }
    let mut input = vec![json!({"type": "text", "text": spec.prompt})];
    for p in &spec.images {
        input.push(json!({"type": "localImage", "path": p.display().to_string()}));
    }
    let mut turn = json!({
        "threadId": tid,
        "input": input,
        "approvalPolicy": APPROVAL,
        "sandboxPolicy": {"type": "readOnly"},
    });
    if let Some(m) = spec.model.as_deref().filter(|m| !m.is_empty()) {
        turn["model"] = json!(m);
    }
    if let Some(e) = spec.effort.as_deref().filter(|e| !e.is_empty()) {
        turn["effort"] = json!(effort(e));
    }
    let Some(started) = or_cancel(cancel, peer.request_within("turn/start", turn, limit)).await
    else {
        return Ok(TurnEnd::Interrupted);
    };
    let started = started.map_err(rpc_failure)?;
    let turn_id = started
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    follow(
        peer,
        incoming,
        Turn::new(tid, turn_id),
        gate,
        events,
        cancel,
    )
    .await
}

async fn follow(
    peer: &Arc<Peer>,
    incoming: &mut mpsc::UnboundedReceiver<Incoming>,
    mut st: Turn,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
) -> Result<TurnEnd, ProviderError> {
    let mut stop_by: Option<tokio::time::Instant> = None;
    loop {
        let msg = tokio::select! {
            () = cancel.cancelled(), if !st.interrupting => {
                st.interrupting = true;
                stop_by = Some(tokio::time::Instant::now() + STOP_GRACE);
                let (p, params) = (peer.clone(), json!({"threadId": st.thread, "turnId": st.turn}));
                tokio::spawn(async move {
                    let _ = p.request_within("turn/interrupt", params, STOP_GRACE).await;
                });
                continue;
            }
            () = sleep_until(stop_by) => return Ok(TurnEnd::Interrupted),
            msg = incoming.recv() => msg,
        };
        let Some(msg) = msg else {
            if st.interrupting {
                return Ok(TurnEnd::Interrupted);
            }
            return Err(ProviderError::process(
                "Codex exited before the turn finished.",
            ));
        };
        match msg {
            Incoming::Notification { method, params } => {
                if let Some(end) = st.notification(&method, &params, events)? {
                    return Ok(end);
                }
            }
            Incoming::Request { id, method, params } => {
                let (peer, gate) = (peer.clone(), gate.clone());
                let paths = params
                    .get("itemId")
                    .and_then(Value::as_str)
                    .and_then(|i| st.file_paths.get(i).cloned())
                    .unwrap_or_default();
                tokio::spawn(async move { answer(&peer, id, &method, params, paths, gate).await });
            }
            Incoming::Raw(_) => {}
        }
    }
}

async fn start_thread(
    peer: &Peer,
    params: Value,
    limit: Duration,
) -> Result<String, ProviderError> {
    let v = peer
        .request_within("thread/start", params, limit)
        .await
        .map_err(rpc_failure)?;
    thread_id(&v).ok_or_else(|| {
        ProviderError::new(ErrorClass::Unknown, "Codex started a thread without an id")
    })
}

fn rpc_failure(e: RpcError) -> ProviderError {
    if e.code == RpcError::CLOSED || e.code == RpcError::TIMEOUT {
        return ProviderError::process(e.message);
    }
    ProviderError::new(
        ErrorClass::Unknown,
        format!("Codex refused the request: {e}"),
    )
}

async fn answer(
    peer: &Peer,
    id: Value,
    method: &str,
    params: Value,
    paths: Vec<String>,
    gate: Arc<dyn PermissionGate>,
) {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            let command = params.get("command").and_then(Value::as_str).unwrap_or("");
            let (tool, title) = if method.contains("commandExecution") {
                ("shell", format!("Run `{command}`"))
            } else if paths.is_empty() {
                ("edit", "Edit files".to_string())
            } else {
                ("edit", format!("Edit {}", paths.join(", ")))
            };
            let request = PermissionRequest {
                name: String::new(),
                id: params
                    .get("itemId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                tool: tool.to_string(),
                title,
                input: params.clone(),
                paths,
            };
            let decision = match gate.decide(request).await {
                PermissionDecision::Allow => "accept",
                PermissionDecision::Deny(_) => "decline",
            };
            let _ = peer.respond(id, json!({"decision": decision})).await;
        }
        "mcpServer/elicitation/request" => {
            let _ = peer.respond(id, json!({"action": "decline"})).await;
        }
        _ => {
            let _ = peer
                .respond_error(id, -32601, &format!("Parzi does not handle {method}"))
                .await;
        }
    }
}

#[cfg(test)]
mod tests;
