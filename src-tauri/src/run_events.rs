use std::collections::HashMap;

use parzi_runtime::handler::RunEvent;
use parzi_runtime::tools::{
    humanize_tool_call, Approval, Approver, AskRequest, Asker, ToolCallInfo,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{broadcast, oneshot};

use crate::{remote, AppState, Pending, PendingQuestions};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum UiEvent {
    Text {
        session: String,
        text: String,
        /// How long the unsaved reply is with this piece, in UTF-16 units,
        /// so a window that read it in `get_thread` skips what it has.
        upto: usize,
    },
    Reasoning {
        session: String,
        text: String,
    },
    ToolCall {
        session: String,
        id: String,
        name: String,
        label: String,
        args: serde_json::Value,
    },
    ToolResult {
        session: String,
        id: String,
        name: String,
        ok: bool,
        ms: u64,
        output: String,
    },
    Notice {
        session: String,
        text: String,
    },
    Artifact {
        session: String,
        id: String,
        title: String,
        artifact_kind: String,
        version: u32,
        payload: serde_json::Value,
    },
    Todo {
        session: String,
        todo: serde_json::Value,
    },
    Message {
        session: String,
        text: String,
    },
    Waits {
        session: String,
        waits: Vec<parzi_runtime::waits::WaitView>,
    },
    Refreshed {
        session: String,
    },
    Context {
        session: String,
        used: u64,
        limit: u64,
    },
    Approval {
        key: String,
        session: String,
        call: ToolCallView,
    },
    Question {
        key: String,
        session: String,
        question: String,
        options: Vec<String>,
        details: Vec<String>,
        multi: bool,
    },
    Request {
        key: String,
        session: String,
        request: String,
        req_kind: String,
    },
    Expired {
        key: String,
        session: String,
    },
    Done {
        session: String,
        turns: u32,
    },
    Paused {
        session: String,
        reason: String,
    },
    Error {
        session: String,
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ToolCallView {
    id: String,
    name: String,
    label: String,
    #[serde(flatten)]
    ask: parzi_runtime::ask_text::AskText,
    args: serde_json::Value,
    session: String,
}

pub(crate) struct GuiApprover {
    pub(crate) app: AppHandle,
    pub(crate) pending: Pending,
}

#[async_trait::async_trait]
impl Approver for GuiApprover {
    async fn approve(&self, call: &ToolCallInfo) -> Approval {
        let key = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .await
            .insert(key.clone(), (call.session.clone(), tx));
        let view = ToolCallView {
            id: call.id.clone(),
            name: call.name.clone(),
            label: humanize_tool_call(&call.name, &call.args),
            ask: parzi_runtime::ask_text::ask_text(&call.name, &call.args),
            args: call.args.clone(),
            session: call.session.clone(),
        };
        let _ = self.app.emit(
            "parzi://run-event",
            UiEvent::Approval {
                key: key.clone(),
                session: call.session.clone(),
                call: view,
            },
        );
        let desk = self.app.try_state::<AppState>().map(|s| s.desk.clone());
        if let Some(desk) = &desk {
            desk.approval_opened(&key, call);
        }
        let wait = self
            .app
            .try_state::<AppState>()
            .map_or(900, |s| s.orch.config().orchestrator.approval_wait_secs)
            .max(10);
        let out = tokio::time::timeout(std::time::Duration::from_secs(wait), rx).await;
        self.pending.lock().await.remove(&key);
        if let Some(desk) = &desk {
            desk.approval_closed(&key);
        }
        match out {
            Ok(Ok(a)) => a,
            _ => {
                expired(&self.app, &key, &call.session);
                Approval::Expired
            }
        }
    }
}

pub(crate) struct GuiAsker {
    pub(crate) app: AppHandle,
    pub(crate) pending: PendingQuestions,
}

#[async_trait::async_trait]
impl Asker for GuiAsker {
    async fn ask(&self, req: &AskRequest) -> String {
        let key = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .await
            .insert(key.clone(), (req.session.clone(), tx));
        let _ = self.app.emit(
            "parzi://run-event",
            if req.kind.is_empty() {
                UiEvent::Question {
                    key: key.clone(),
                    session: req.session.clone(),
                    question: req.question.clone(),
                    options: req.options.clone(),
                    details: req.details.clone(),
                    multi: req.multi,
                }
            } else {
                UiEvent::Request {
                    key: key.clone(),
                    session: req.session.clone(),
                    request: req.question.clone(),
                    req_kind: req.kind.clone(),
                }
            },
        );
        let out = tokio::time::timeout(std::time::Duration::from_secs(300), rx).await;
        self.pending.lock().await.remove(&key);
        if out.is_err() {
            expired(&self.app, &key, &req.session);
        }
        match out {
            Ok(Ok(a)) if !a.trim().is_empty() => a,
            _ => "the user didn't answer — decide yourself and say what you assumed".into(),
        }
    }
}

fn expired(app: &AppHandle, key: &str, session: &str) {
    let _ = app.emit(
        "parzi://run-event",
        UiEvent::Expired {
            key: key.to_string(),
            session: session.to_string(),
        },
    );
}

pub(super) fn ui_from_run(session: String, ev: RunEvent) -> Option<UiEvent> {
    Some(match ev {
        RunEvent::Text(_)
        | RunEvent::Reasoning { .. }
        | RunEvent::Usage { .. }
        | RunEvent::ApprovalRequest { .. } => return None,
        RunEvent::ToolCall {
            id,
            name,
            label,
            args,
        } => UiEvent::ToolCall {
            session,
            id,
            name,
            label,
            args,
        },
        RunEvent::ToolResult {
            id,
            name,
            ok,
            ms,
            output,
        } => UiEvent::ToolResult {
            session,
            id,
            name,
            ok,
            ms,
            output,
        },
        RunEvent::Notice { text } => UiEvent::Notice { session, text },
        RunEvent::Todo { todo } => UiEvent::Todo { session, todo },
        RunEvent::Message { text } => UiEvent::Message { session, text },
        RunEvent::Waits { waits } => UiEvent::Waits { session, waits },
        RunEvent::Refreshed => UiEvent::Refreshed { session },
        RunEvent::Artifact {
            id,
            title,
            artifact_kind,
            version,
            payload,
        } => UiEvent::Artifact {
            session,
            id,
            title,
            artifact_kind,
            version,
            payload,
        },
        RunEvent::Context { used, limit } => UiEvent::Context {
            session,
            used,
            limit,
        },
        RunEvent::Done { turns } => UiEvent::Done { session, turns },
        RunEvent::Paused { reason } => UiEvent::Paused { session, reason },
        RunEvent::Error(error) => UiEvent::Error { session, error },
    })
}

/// Each running session's reply text that the store does not have yet: the words since its last
/// step. `get_thread` hands it to a window that opens the session mid-reply.
static UNSAVED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// The reply `session` is writing that the store does not have yet.
pub(crate) fn unsaved_reply(session: &str) -> Option<String> {
    let all = UNSAVED.lock().ok()?;
    all.get(session).filter(|t| !t.is_empty()).cloned()
}

pub(super) async fn forward_host_bus(
    app: AppHandle,
    mut rx: broadcast::Receiver<(String, RunEvent)>,
) {
    #[derive(Default)]
    struct Buf {
        text: String,
        reasoning: String,
    }
    let mut bufs: HashMap<String, Buf> = HashMap::new();
    let flush_interval = std::time::Duration::from_millis(30);

    fn flush_sid(app: &AppHandle, sid: &str, buf: &mut Buf) {
        if !buf.text.is_empty() {
            let text = std::mem::take(&mut buf.text);
            // Counted and sent under one lock, so `get_thread` reads a
            // length every window event agrees with.
            let mut unsaved = UNSAVED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let so_far = unsaved.entry(sid.to_string()).or_default();
            so_far.push_str(&text);
            let upto = so_far.encode_utf16().count();
            let _ = app.emit(
                "parzi://run-event",
                UiEvent::Text {
                    session: sid.to_string(),
                    text,
                    upto,
                },
            );
        }
        if !buf.reasoning.is_empty() {
            let text = std::mem::take(&mut buf.reasoning);
            let _ = app.emit(
                "parzi://run-event",
                UiEvent::Reasoning {
                    session: sid.to_string(),
                    text,
                },
            );
        }
    }

    let mut deadline: Option<tokio::time::Instant> = None;
    loop {
        let has_buf = bufs
            .values()
            .any(|b| !b.text.is_empty() || !b.reasoning.is_empty());
        if !has_buf {
            deadline = None;
        } else if deadline.is_none() {
            deadline = Some(tokio::time::Instant::now() + flush_interval);
        }
        let next = if let Some(at) = deadline {
            tokio::select! {
                rec = rx.recv() => rec,
                () = tokio::time::sleep_until(at) => {
                    for (sid, buf) in &mut bufs {
                        flush_sid(&app, sid, buf);
                    }
                    deadline = None;
                    continue;
                }
            }
        } else {
            rx.recv().await
        };
        match next {
            // Thinking and words go out in the order they came: a switch
            // from one to the other sends what was waiting first.
            Ok((sid, RunEvent::Text(text))) => {
                let buf = bufs.entry(sid.clone()).or_default();
                if !buf.reasoning.is_empty() {
                    flush_sid(&app, &sid, buf);
                }
                buf.text.push_str(&text);
                if buf.text.len() >= 1024 {
                    flush_sid(&app, &sid, buf);
                }
            }
            Ok((sid, RunEvent::Reasoning { text })) => {
                let buf = bufs.entry(sid.clone()).or_default();
                if !buf.text.is_empty() {
                    flush_sid(&app, &sid, buf);
                }
                buf.reasoning.push_str(&text);
                if buf.reasoning.len() >= 1024 {
                    flush_sid(&app, &sid, buf);
                }
            }
            Ok((sid, other)) => {
                if let Some(buf) = bufs.get_mut(&sid) {
                    flush_sid(&app, &sid, buf);
                }
                let ended = matches!(
                    other,
                    RunEvent::Done { .. } | RunEvent::Paused { .. } | RunEvent::Error(_)
                );
                // A step saves the words before it; the end of a run saves the rest.
                if ended || matches!(other, RunEvent::ToolCall { .. }) {
                    if let Ok(mut unsaved) = UNSAVED.lock() {
                        unsaved.remove(&sid);
                    }
                }
                if let Some(ui) = ui_from_run(sid, other) {
                    let _ = app.emit("parzi://run-event", ui);
                }
                if ended {
                    remote::sync_soon(&app);
                }
            }
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!("host bus lagged by {n} event(s)");
                // A lost end-of-run would leave a spinner on: read the truth again.
                let _ = app.emit("parzi://resync", ());
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}
