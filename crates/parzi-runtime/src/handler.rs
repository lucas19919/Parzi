use parzi_core::context::InterKind;
use parzi_core::error::Result;
use tokio::sync::{broadcast, mpsc};

use crate::tools::ToolCallInfo;

pub(crate) type RunEventBus = broadcast::Sender<(String, RunEvent)>;

#[derive(Debug, Clone)]
pub enum RunEvent {
    Text(String),
    Reasoning {
        text: String,
    },
    ToolCall {
        id: String,
        name: String,
        label: String,
        /// The call's arguments, so the window words it the same live and saved.
        args: serde_json::Value,
    },
    ToolResult {
        id: String,
        name: String,
        ok: bool,
        ms: u64,
        /// The start of the output, so a live step opens like a saved one.
        output: String,
    },
    Usage {
        tokens_in: u64,
        tokens_out: u64,
        cost_usd: f64,
    },
    Context {
        used: u64,
        limit: u64,
    },
    ApprovalRequest {
        call: ToolCallInfo,
    },
    Notice {
        text: String,
    },
    Todo {
        todo: serde_json::Value,
    },
    /// Word from another session, or of something this one waited for, as the store keeps it.
    Message {
        text: String,
    },
    /// What the session waits for has changed: all of it as it is now.
    Waits {
        waits: Vec<crate::waits::WaitView>,
    },
    /// The session's name or how its messages read changed outside a run
    /// (a small model named it or tidied a message): read it again.
    Refreshed,
    Artifact {
        id: String,
        title: String,
        artifact_kind: String,
        version: u32,
        payload: serde_json::Value,
    },
    Done {
        turns: u32,
    },
    Paused {
        reason: String,
    },
    Error(String),
}

#[derive(Clone)]
pub struct RunSink {
    session_id: String,
    sink: mpsc::UnboundedSender<RunEvent>,
    bus: Option<RunEventBus>,
}

impl RunSink {
    pub fn new(
        session_id: &str,
        sink: mpsc::UnboundedSender<RunEvent>,
        bus: Option<RunEventBus>,
    ) -> Self {
        Self {
            session_id: session_id.to_string(),
            sink,
            bus,
        }
    }

    pub fn emit(&self, e: RunEvent) {
        if let Some(bus) = &self.bus {
            let _ = bus.send((self.session_id.clone(), e.clone()));
        }
        let _ = self.sink.send(e);
    }
}

#[derive(Clone, Default)]
pub struct SpawnSpec {
    pub title: String,
    pub prompt: String,
    pub is_subsession: bool,
    pub model: Option<String>,
    pub wait: bool,
    pub mode_override: Option<String>,
    pub effort: Option<String>,
    /// Who answers the child's approval cards: the parent's own approver, so
    /// the person sees them. Without one, the child's approvals are refused.
    pub approver: Option<std::sync::Arc<dyn crate::tools::Approver>>,
    /// The steps the subsession starts with as its own plan, from the
    /// session that staffs it.
    pub plan: Option<parzi_core::store::SessionPlan>,
}

impl std::fmt::Debug for SpawnSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpawnSpec")
            .field("title", &self.title)
            .field("prompt", &self.prompt)
            .field("is_subsession", &self.is_subsession)
            .field("model", &self.model)
            .field("wait", &self.wait)
            .field("mode_override", &self.mode_override)
            .field("effort", &self.effort)
            .field("approver", &self.approver.is_some())
            .finish()
    }
}

/// How a wait went: whether it could be watched, and what came of it.
pub type WaitOutcome = tokio::sync::oneshot::Receiver<(bool, String)>;

#[async_trait::async_trait]
pub trait HarnessBridge: Send + Sync {
    async fn spawn(&self, caller_id: &str, spec: SpawnSpec) -> Result<String>;
    async fn send_message(
        &self,
        caller_id: &str,
        session_id: &str,
        message: &str,
        kind: InterKind,
        wait: bool,
        effort: Option<String>,
    ) -> Result<String>;
    async fn read_session(
        &self,
        caller_id: &str,
        session_id: &str,
        tail_events: Option<usize>,
    ) -> Result<String>;
    async fn list_sessions(&self, caller_id: &str, only_subsessions: bool) -> Result<String>;
    fn provider_statuses(&self) -> Vec<parzi_providers::ProviderStatus> {
        vec![]
    }
    /// Something the session left running has ended: `body` says how. The
    /// session is woken with it when its turn is over.
    async fn left_running_ended(&self, _session_id: &str, _what: &str, _body: &str) {}
    /// Watches on after the call that asked is gone, and wakes the session with the outcome. While
    /// the receiver is held, the outcome goes there instead. None: this run cannot be woken.
    fn keep_waiting(&self, _watch: crate::waits::Watch) -> Option<WaitOutcome> {
        None
    }
}

pub(crate) fn user_event_text(
    prompt: &str,
    attachments: &[parzi_core::context::AttachedFile],
) -> String {
    if attachments.is_empty() {
        return prompt.to_string();
    }
    // A comma or bracket in a name would read as the end of it.
    let names: Vec<String> = attachments
        .iter()
        .map(|a| a.path.replace(',', "%2C").replace(']', "%5D"))
        .collect();
    let line = format!("[attached: {}]", names.join(", "));
    if prompt.is_empty() {
        line
    } else {
        format!("{prompt}\n{line}")
    }
}

/// A recorded message without the "[attached: ...]" line above.
pub(crate) fn strip_attached(text: &str) -> &str {
    if text.starts_with("[attached: ") && !text.trim_end().contains('\n') {
        return "";
    }
    match text.rfind("\n[attached: ") {
        Some(at) if text.trim_end().ends_with(']') => &text[..at],
        _ => text,
    }
}

const HARNESS_DOC: &str = include_str!("../../../parzi.md");

fn harness_section(name: &str) -> String {
    let mut buf = String::new();
    let mut inside = false;
    for line in HARNESS_DOC.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            if inside {
                break;
            }
            inside = h.trim().eq_ignore_ascii_case(name);
            continue;
        }
        if inside {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    format!("## {name}\n{}", buf.trim())
}

fn harness_intro() -> String {
    let end = HARNESS_DOC.find("## ").unwrap_or(HARNESS_DOC.len());
    HARNESS_DOC[..end].trim().to_string()
}

#[must_use]
pub fn ui_event(session: &str, ev: &RunEvent) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match ev {
        RunEvent::Text(text) => json!({ "kind": "text", "session": session, "text": text }),
        RunEvent::Reasoning { text } => {
            json!({ "kind": "reasoning", "session": session, "text": text })
        }
        RunEvent::ToolCall {
            id,
            name,
            label,
            args,
        } => {
            json!({ "kind": "tool_call", "session": session, "id": id, "name": name, "label": label, "args": args })
        }
        RunEvent::ToolResult {
            id,
            name,
            ok,
            ms,
            output,
        } => {
            json!({ "kind": "tool_result", "session": session, "id": id, "name": name, "ok": ok, "ms": ms, "output": output })
        }
        RunEvent::Notice { text } => json!({ "kind": "notice", "session": session, "text": text }),
        RunEvent::Todo { todo } => json!({ "kind": "todo", "session": session, "todo": todo }),
        RunEvent::Message { text } => {
            json!({ "kind": "message", "session": session, "text": text })
        }
        RunEvent::Waits { waits } => {
            json!({ "kind": "waits", "session": session, "waits": waits })
        }
        RunEvent::Refreshed => json!({ "kind": "refreshed", "session": session }),
        RunEvent::Artifact {
            id,
            title,
            artifact_kind,
            version,
            payload,
        } => json!({
            "kind": "artifact", "session": session, "id": id, "title": title,
            "artifact_kind": artifact_kind, "version": version, "payload": payload,
        }),
        RunEvent::Context { used, limit } => {
            json!({ "kind": "context", "session": session, "used": used, "limit": limit })
        }
        RunEvent::Done { turns } => json!({ "kind": "done", "session": session, "turns": turns }),
        RunEvent::Paused { reason } => {
            json!({ "kind": "paused", "session": session, "reason": reason })
        }
        RunEvent::Error(error) => json!({ "kind": "error", "session": session, "error": error }),
        RunEvent::Usage { .. } | RunEvent::ApprovalRequest { .. } => return None,
    })
}

pub fn system_parts(cwd: &str) -> Vec<String> {
    system_parts_for(cwd, None)
}

/// The instructions for a session in `project` (its own record of where it
/// works), falling back to the project whose folder holds `cwd`.
pub fn system_parts_for(cwd: &str, project: Option<&str>) -> Vec<String> {
    let mut parts = vec![harness_intro()];
    parts.push(harness_section("tools"));
    parts.push(harness_section("teamwork"));
    parts.push(harness_section("plans"));
    parts.push(harness_section("delivery"));
    if let Some(text) = parzi_core::system::global() {
        parts.push(format!("# Global instructions\n\n{text}"));
    }
    if let Some(ctx) =
        parzi_core::brain::context_for_session(std::path::Path::new(cwd.trim()), project)
    {
        parts.push(ctx.text);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_and_its_files_come_apart_again() {
        let file = |path: &str| parzi_core::context::AttachedFile {
            path: path.into(),
            snippet: String::new(),
            image: None,
        };
        let sent = user_event_text("fix this", &[file("a, b].png")]);
        assert_eq!(sent, "fix this\n[attached: a%2C b%5D.png]");
        assert_eq!(strip_attached(&sent), "fix this");
        let wordless = user_event_text("", &[file("a.png")]);
        assert_eq!(wordless, "[attached: a.png]");
        assert_eq!(strip_attached(&wordless), "");
        assert_eq!(strip_attached("no files"), "no files");
    }

    #[test]
    fn harness_doc_has_every_section() {
        for s in ["tools", "teamwork", "plans", "delivery"] {
            let body = harness_section(s);
            assert!(body.lines().count() > 1, "section {s} is missing or empty");
        }
        assert!(harness_intro().contains("Parzi"));
    }

    #[test]
    fn harness_doc_has_no_em_dashes() {
        assert!(
            !HARNESS_DOC.contains('—'),
            "parzi.md must not contain em dashes"
        );
        assert!(
            !HARNESS_DOC.contains('–'),
            "parzi.md must not contain en dashes"
        );
    }

    #[test]
    fn every_session_gets_every_section() {
        let parts = system_parts("C:\\x");
        for section in ["## tools", "## teamwork", "## plans", "## delivery"] {
            assert!(parts.iter().any(|p| p.starts_with(section)), "{section}");
        }
        assert!(!parts.iter().any(|p| p.contains("Lane:")), "no lanes");
        {
            let plans = parts
                .iter()
                .find(|p| p.starts_with("## plans"))
                .expect("it plans");
            for word in [
                "`plan_write`",
                "`plan_read`",
                "`propose: true`",
                "`active`",
                "`done`",
                "`session_draft`",
                "end your turn",
                "`session_rename`",
                "2 to 5 words",
            ] {
                assert!(plans.contains(word), "the plans section says {word}");
            }
        }
    }

    #[test]
    fn the_instructions_name_tools_the_way_agents_can_call_them() {
        let names: Vec<String> = crate::tools::all_defs()
            .iter()
            .map(|d| crate::tools::to_mcp(&d.name))
            .collect();
        let mut named = 0;
        for word in HARNESS_DOC.split('`') {
            let w = word.trim();
            if w.contains('.') && names.contains(&crate::tools::to_mcp(w)) {
                panic!(
                    "parzi.md writes `{w}`; agents call it `{}`",
                    crate::tools::to_mcp(w)
                );
            }
            if names.iter().any(|n| n == w) {
                named += 1;
            }
        }
        assert!(
            named > 15,
            "parzi.md names tools as agents see them ({named})"
        );
    }

    #[test]
    fn the_instructions_send_charts_and_diagrams_to_the_standard_pieces() {
        let tools = harness_section("tools");
        assert!(
            tools.contains("diagonaldiagrams"),
            "diagrams go to the connector"
        );
        assert!(
            tools.contains("`viz`") && tools.contains("`hist`"),
            "every viz type is listed"
        );
        assert!(tools.contains("Never hand write SVG, HTML or chart code"));
        assert!(
            !tools.contains("svg artifacts"),
            "no more hand made diagrams"
        );
    }

    #[test]
    fn the_plan_stays_out_of_the_instructions() {
        assert!(system_parts("C:\\x")
            .iter()
            .all(|p| !p.contains("<parzi:plan project")));
    }
}
