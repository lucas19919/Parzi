use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use parzi_core::config::Budget;
use parzi_core::context::{AttachedFile, InterSessionMessage};
use parzi_core::error::{ParziError, Result};
use parzi_core::store::{Check, Event, RunCause, RunEndKind, SessionStatus, SessionStore};
use parzi_core::text::fold;
use parzi_providers::{ErrorClass, Provider, ProviderError};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::handler::{user_event_text, RunEvent, RunSink};
use crate::mcp_host::McpHost;
use crate::orchestrator::{set_run_session, SessionSlot};
use crate::run_hooks::Tally;
use crate::status::StatusBoard;
use crate::toolhost::ToolHost;
use crate::tools::{edit_paths, shell_command};

mod checks;
mod turn;

use checks::check_label;
pub(crate) use checks::is_check;

const MAX_TURNS: u32 = 8;
const HISTORY_CHARS: usize = 12_000;

const SUMMARIZE: &str = "Summarize this conversation so a fresh session can carry on from it alone. \
Keep: the goal and what the person asked for, decisions made and why, files and places touched, \
what is done, what is in progress, open questions, and the next step. Be specific (names, paths, \
numbers), drop chit-chat and anything already superseded. Use no tools. Reply with the summary only.";

pub struct EngineRunParts {
    pub session_id: String,
    pub provider_id: String,
    pub provider: Arc<dyn Provider>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub instructions: String,
    pub cwd: String,
    pub attachments: Vec<AttachedFile>,
    pub store: SessionStore,
    pub host: Arc<ToolHost>,
    pub mcp: Option<Arc<McpHost>>,
    pub status: Arc<StatusBoard>,
    pub sink: RunSink,
    pub cancel: CancellationToken,
    pub budget: Budget,
    pub prompt_recorded: bool,
    pub(crate) slot: SessionSlot,
    pub seen: usize,
    pub inbox_from: Option<usize>,
    pub(crate) tally: Tally,
    pub compact: bool,
}

pub struct EngineRun {
    p: EngineRunParts,
    resume: std::sync::Mutex<Option<Value>>,
    spent: std::sync::Mutex<(u64, f64)>,
    cost_seen: AtomicBool,
    usage_seen: AtomicBool,
    est_tokens: std::sync::Mutex<u64>,
    captured: std::sync::Mutex<Option<String>>,
    compacted: std::sync::Mutex<Option<(Option<u64>, Option<u64>)>>,
}

enum Outcome {
    Completed,
    Interrupted,
    Closed(String),
    Paused(String),
    Failed(ProviderError),
}

/// The thread as lines another agent can read: what was said, and each tool
/// call and its result, shortened.
fn transcript_lines(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::User { text } => Some(format!("user: {text}")),
            Event::Assistant { text, .. } => Some(format!("assistant: {text}")),
            Event::ToolCall { name, args, .. } => {
                let a: String = fold(&args.to_string()).chars().take(200).collect();
                Some(format!("tool_call: {name} {a}"))
            }
            Event::ToolResult {
                name, ok, output, ..
            } => {
                let out: String = output.chars().take(500).collect();
                Some(format!("tool_result({name}, ok={ok}): {out}"))
            }
            _ => None,
        })
        .collect()
}

/// The newest lines that fit in `max` characters, oldest first.
fn newest_within(lines: Vec<String>, max: usize) -> Vec<String> {
    let mut kept: Vec<String> = vec![];
    let mut size = 0;
    for line in lines.into_iter().rev() {
        size += line.len();
        if size > max {
            break;
        }
        kept.push(line);
    }
    kept.reverse();
    kept
}

impl EngineRun {
    pub fn new(p: EngineRunParts) -> Self {
        let resume = crate::orchestrator::run_session(&p.session_id)
            .filter(|s| s.provider == p.provider_id)
            .map(|s| s.resume);
        Self {
            p,
            resume: std::sync::Mutex::new(resume),
            spent: std::sync::Mutex::new((0, 0.0)),
            cost_seen: AtomicBool::new(false),
            usage_seen: AtomicBool::new(false),
            est_tokens: std::sync::Mutex::new(0),
            captured: std::sync::Mutex::new(None),
            compacted: std::sync::Mutex::new(None),
        }
    }

    pub async fn run(&self, prompt: &str) -> Result<()> {
        let sid = self.p.session_id.clone();
        let name = parzi_providers::display_name(&self.p.provider_id);
        if !self.p.prompt_recorded && !self.p.compact {
            let text = user_event_text(prompt, &self.p.attachments);
            self.p.store.append(&sid, &Event::User { text })?;
        }
        self.p.store.set_status(&sid, SessionStatus::Active)?;
        tracing::info!(
            session = %sid,
            provider = %self.p.provider_id,
            model = self.p.model.as_deref().unwrap_or("default"),
            cwd = %self.p.cwd,
            "run started"
        );
        if self.p.compact {
            return self.compact(prompt).await;
        }
        let mut seen = self.p.seen;
        let mut input = self.first_input(prompt, seen);
        let mut text = self.opening(&input);
        // Pictures go once, with the message they came with.
        let mut pictures = self.images();
        let mut turns = 0u32;
        let mut restarted = false;
        let mut cap_noted = false;
        loop {
            turns += 1;
            if let Some(reason) = self.budget_hit() {
                self.pause_for_budget(&reason).await;
                return Ok(());
            }
            match self.turn(&text, &pictures, false).await {
                Outcome::Completed => {}
                Outcome::Interrupted => {
                    self.stopped(None).await;
                    return Ok(());
                }
                Outcome::Closed(reason) => {
                    self.stopped(Some(reason)).await;
                    return Ok(());
                }
                Outcome::Paused(reason) => {
                    self.pause_for_budget(&reason).await;
                    return Ok(());
                }
                Outcome::Failed(e) if e.class == ErrorClass::SessionLost && !restarted => {
                    restarted = true;
                    tracing::info!(session = %sid, "vendor conversation lost: {}", e.message);
                    self.forget_session();
                    self.note(format!(
                        "{name} no longer had this conversation; it goes on in a new one, \
                         handed the thread so far."
                    ));
                    text = self.opening(&input);
                    continue;
                }
                Outcome::Failed(e) => {
                    tracing::warn!(
                        session = %sid,
                        provider = %self.p.provider_id,
                        class = e.class.as_str(),
                        "turn failed: {}",
                        e.message
                    );
                    return self.fail(&e).await;
                }
            }
            if !cap_noted
                && self.p.budget.max_cost_usd.is_some()
                && !self.cost_seen.load(Ordering::Relaxed)
            {
                cap_noted = true;
                self.note(format!(
                    "{name} reports no dollar cost for this run (a plan, or no price), so the \
                     dollar cap cannot stop it. The token cap still does."
                ));
            }
            if turns < MAX_TURNS {
                if let Some((said, asked)) = self.p.host.waiting_pictures() {
                    (text, pictures) = (said, asked);
                    continue;
                }
            }
            let (mut fresh, mut upto) = self.inbox(seen, None);
            if fresh.is_empty() {
                self.tally(|t| t.end = Some((RunEndKind::Completed, None)));
                self.record().await;
                (fresh, upto) = self
                    .p
                    .slot
                    .last_look(
                        || self.inbox(seen, None),
                        || self.settle(SessionStatus::Done),
                    )
                    .await;
                if fresh.is_empty() {
                    tracing::info!(session = %sid, turns, "run done");
                    self.p.sink.emit(RunEvent::Done { turns });
                    return Ok(());
                }
                self.tally(|t| {
                    t.end = None;
                    t.recorded = false;
                });
            }
            if turns >= MAX_TURNS {
                self.p.slot.set_read_mark(seen);
                self.note(format!(
                    "Stopped after {MAX_TURNS} turns in one run: {} message(s) from other \
                     sessions are left unanswered. Send a message to continue.",
                    fresh.len()
                ));
                self.tally(|t| t.end = Some((RunEndKind::Completed, None)));
                self.end(SessionStatus::Done).await;
                tracing::info!(session = %sid, turns, "run stopped at the turn cap");
                self.p.sink.emit(RunEvent::Done { turns });
                return Ok(());
            }
            self.p.slot.set_read_mark(upto);
            seen = upto;
            input = fresh.join("\n\n");
            text = input.clone();
            pictures = vec![];
        }
    }

    async fn compact(&self, focus: &str) -> Result<()> {
        let sid = self.p.session_id.clone();
        let name = parzi_providers::display_name(&self.p.provider_id);
        self.capture(true);
        let mut outcome = self.turn(focus, &[], true).await;
        let native = !matches!(&outcome, Outcome::Failed(e) if e.class == ErrorClass::Unsupported);
        if !native {
            tracing::info!(session = %sid, "{name} cannot compact on its own: Parzi summarizes");
            self.capture(true);
            let ask = match focus.trim() {
                "" => SUMMARIZE.to_string(),
                f => format!("{SUMMARIZE}\n\nKeep especially: {f}"),
            };
            let text = self.opening(&ask);
            outcome = self.turn(&text, &[], false).await;
        }
        let summary_text = self.capture(false).unwrap_or_default().trim().to_string();
        match outcome {
            Outcome::Completed if !native && summary_text.is_empty() => {
                let msg = format!("{name} wrote no summary, so nothing was compacted");
                self.fail(&ProviderError::new(ErrorClass::Unknown, msg))
                    .await
            }
            Outcome::Completed => {
                let told = self.compacted.lock().ok().and_then(|mut c| c.take());
                let (before, mut after) = told.unwrap_or((None, None));
                let before = before.or_else(|| {
                    self.p
                        .store
                        .get(&sid)
                        .ok()
                        .map(|m| m.context_tokens)
                        .filter(|&t| t > 0)
                });
                if !native {
                    self.forget_session();
                    after = Some(est_tokens(&summary_text));
                }
                if let Some(used) = after {
                    let limit = self.p.store.get(&sid).map_or(0, |m| m.context_limit);
                    let _ = self.p.store.set_context(&sid, used, limit);
                    self.p.sink.emit(RunEvent::Context { used, limit });
                }
                let _ = self.p.store.append(
                    &sid,
                    &Event::Checkpoint {
                        summary: summary_text,
                        before,
                        after,
                    },
                );
                self.tally(|t| t.end = Some((RunEndKind::Completed, None)));
                self.end(SessionStatus::Done).await;
                self.p.sink.emit(RunEvent::Done { turns: 1 });
                Ok(())
            }
            Outcome::Interrupted => {
                self.stopped(None).await;
                Ok(())
            }
            Outcome::Closed(reason) => {
                self.stopped(Some(reason)).await;
                Ok(())
            }
            Outcome::Paused(reason) => {
                self.pause_for_budget(&reason).await;
                Ok(())
            }
            Outcome::Failed(e) => self.fail(&e).await,
        }
    }

    fn capture(&self, on: bool) -> Option<String> {
        let mut c = self.captured.lock().ok()?;
        std::mem::replace(&mut *c, on.then(String::new))
    }

    fn caught(&self, text: &str, replace: bool) -> bool {
        let Ok(mut c) = self.captured.lock() else {
            return false;
        };
        let Some(buf) = c.as_mut() else {
            return false;
        };
        if replace {
            buf.clear();
        }
        buf.push_str(text);
        true
    }

    async fn fail(&self, e: &ProviderError) -> Result<()> {
        let sid = &self.p.session_id;
        let _ = self.p.store.append(
            sid,
            &Event::Error {
                message: e.message.clone(),
                class: e.class.as_str().to_string(),
            },
        );
        self.tally(|t| t.end = Some((RunEndKind::Failed, Some(e.message.clone()))));
        self.end(SessionStatus::Idle).await;
        self.p.sink.emit(RunEvent::Error(e.message.clone()));
        Err(ParziError::Provider(
            self.p.provider_id.clone(),
            e.message.clone(),
        ))
    }

    fn first_input(&self, prompt: &str, seen: usize) -> String {
        let Some(start) = self.p.slot.read_mark().or(self.p.inbox_from) else {
            return prompt.to_string();
        };
        let (msgs, upto) = self.inbox(start, Some(seen));
        self.p.slot.set_read_mark(upto);
        match (msgs.is_empty(), self.p.inbox_from.is_some()) {
            (true, _) => prompt.to_string(),
            (false, true) => msgs.join("\n\n"),
            (false, false) => format!("{}\n\n{prompt}", msgs.join("\n\n")),
        }
    }

    fn tally(&self, f: impl FnOnce(&mut RunTally)) {
        f(&mut crate::run_hooks::lock(&self.p.tally));
    }

    async fn end(&self, status: SessionStatus) {
        self.record().await;
        self.p.slot.release(|| self.settle(status)).await;
    }

    async fn record(&self) {
        let stopped = self.p.cancel.is_cancelled();
        crate::run_hooks::run_ended(&self.p.store, &self.p.tally, stopped, true).await;
    }

    fn inbox(&self, from: usize, until: Option<usize>) -> (Vec<String>, usize) {
        let total = self.p.store.event_count(&self.p.session_id).unwrap_or(0);
        let end = until.map_or(total, |u| u.min(total));
        let from = from.min(end);
        let events = self
            .p
            .store
            .events_from(&self.p.session_id, from)
            .unwrap_or_default();
        let msgs = events
            .iter()
            .take(end - from)
            .filter_map(|e| match e {
                Event::System { text } => InterSessionMessage::decode(text).map(|m| m.render()),
                _ => None,
            })
            .collect();
        (msgs, end)
    }

    fn forget_session(&self) {
        if let Ok(mut r) = self.resume.lock() {
            *r = None;
        }
        set_run_session(&self.p.session_id, None);
    }

    fn note(&self, text: String) {
        let _ = self
            .p
            .store
            .append(&self.p.session_id, &Event::System { text: text.clone() });
        self.p.sink.emit(RunEvent::Notice { text });
    }

    fn opening(&self, prompt: &str) -> String {
        let mut parts = vec![];
        let fresh_session = self.resume.lock().map(|r| r.is_none()).unwrap_or(true);
        if fresh_session {
            if let Some(h) = self.history(prompt) {
                parts.push(h);
            }
            if let Some(p) = self.plan_note() {
                parts.push(p);
            }
        } else if let Some(at) = crate::orchestrator::take_catch_up(&self.p.session_id) {
            if let Some(h) = self.while_away(at, prompt) {
                parts.push(h);
            }
        }
        for a in self.p.attachments.iter().filter(|a| !a.is_image()) {
            let pdf = std::path::Path::new(&a.path)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            let see = if pdf {
                format!("\nSee its pages with {}.", self.p.host.names().tool("look"))
            } else {
                String::new()
            };
            parts.push(format!(
                "<file path=\"{}\">\n{}{see}\n</file>",
                a.path, a.snippet
            ));
        }
        // Agents refuse a turn with no words in it.
        parts.push(if prompt.trim().is_empty() {
            "(Sent without a message: look at what is attached.)".to_string()
        } else {
            prompt.to_string()
        });
        parts.join("\n\n")
    }

    /// The session's plan, for an agent that starts on the thread fresh (a
    /// new agent after a switch, or a lost vendor session): where the work is.
    fn plan_note(&self) -> Option<String> {
        let plan = self.p.store.get(&self.p.session_id).ok()?.plan?;
        let lines: Vec<String> = plan
            .items
            .iter()
            .map(|i| {
                let mark = match i.state {
                    parzi_core::store::StepState::Done => "[x]",
                    parzi_core::store::StepState::Active => "[>]",
                    parzi_core::store::StepState::Pending => "[ ]",
                };
                format!("{mark} {}", i.title)
            })
            .collect();
        Some(format!(
            "<session-plan>\nThis session's plan so far ({} of {} done). Keep it current with plan_write.\n{}\n</session-plan>",
            plan.done(),
            plan.items.len(),
            lines.join("\n")
        ))
    }

    /// What happened on the thread after event `at`, for an agent coming back
    /// to its own session after another agent worked on it.
    fn while_away(&self, at: usize, prompt: &str) -> Option<String> {
        let events = self.p.store.events_from(&self.p.session_id, at).ok()?;
        let mut lines = transcript_lines(&events);
        let own = format!("user: {}", user_event_text(prompt, &self.p.attachments));
        if lines.last() == Some(&own) {
            lines.pop();
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "<while-you-were-away>\nAnother agent worked on this thread since your last turn. What happened:\n{}\n</while-you-were-away>",
            newest_within(lines, HISTORY_CHARS).join("
")
        ))
    }

    fn history(&self, prompt: &str) -> Option<String> {
        let events = self.p.store.events(&self.p.session_id).ok()?;
        let from = events
            .iter()
            .rposition(
                |e| matches!(e, Event::Checkpoint { summary, .. } if !summary.trim().is_empty()),
            )
            .unwrap_or(0);
        let summary = match &events.get(from) {
            Some(Event::Checkpoint { summary, .. }) => Some(summary.trim().to_string()),
            _ => None,
        };
        let mut lines = transcript_lines(&events[from..]);
        let own = format!("user: {}", user_event_text(prompt, &self.p.attachments));
        if lines.last() == Some(&own) {
            lines.pop();
        }
        if summary.is_none() && !lines.iter().any(|l| l.starts_with("assistant: ")) {
            return None;
        }
        let mut kept = newest_within(lines, HISTORY_CHARS);
        if let Some(s) = summary {
            kept.insert(0, format!("summary of everything before: {s}"));
        }
        Some(format!(
            "<earlier-conversation>\nThis thread started before you joined it. What was said so far:\n{}\n</earlier-conversation>",
            kept.join("\n")
        ))
    }

    fn images(&self) -> Vec<PathBuf> {
        let base = PathBuf::from(&self.p.cwd);
        self.p
            .attachments
            .iter()
            .filter(|a| a.is_image())
            .map(|a| {
                let p = PathBuf::from(&a.path);
                if p.is_absolute() {
                    p
                } else {
                    base.join(p)
                }
            })
            .collect()
    }

    async fn stopped(&self, closed: Option<String>) {
        let sid = &self.p.session_id;
        if let Some(reason) = closed {
            tracing::warn!(session = %sid, "agent closed: {reason}");
            self.tally(|t| t.end = Some((RunEndKind::Interrupted, Some(reason.clone()))));
            self.end(SessionStatus::Idle).await;
            self.p.sink.emit(RunEvent::Error(reason));
            return;
        }
        let _ = self.p.store.append(
            sid,
            &Event::System {
                text: "Stopped".into(),
            },
        );
        self.tally(|t| t.end = Some((RunEndKind::Stopped, None)));
        self.end(SessionStatus::Killed).await;
        self.p.sink.emit(RunEvent::Error("cancelled".into()));
    }

    fn budget_hit(&self) -> Option<String> {
        if self.p.budget.is_unlimited() {
            return None;
        }
        let (tokens, cost) = self.spent.lock().ok().map(|s| *s)?;
        let est = if self.usage_seen.load(Ordering::Relaxed) {
            0
        } else {
            self.est_tokens.lock().ok().map(|e| *e).unwrap_or(0)
        };
        self.p.budget.exceeded(tokens.max(est), cost)
    }

    async fn pause_for_budget(&self, reason: &str) {
        let text = format!("Paused: {reason}. Send again to go on, or raise the spending limit.");
        let _ = self
            .p
            .store
            .append(&self.p.session_id, &Event::System { text: text.clone() });
        crate::orchestrator::set_run_note(
            &self.p.session_id,
            Some(crate::orchestrator::BUDGET_NOTE),
        );
        self.p.sink.emit(RunEvent::Notice { text });
        self.tally(|t| t.end = Some((RunEndKind::Paused, Some(reason.to_string()))));
        self.end(SessionStatus::Idle).await;
        self.p.sink.emit(RunEvent::Paused {
            reason: reason.to_string(),
        });
    }

    fn settle(&self, status: SessionStatus) {
        let killed = self.p.cancel.is_cancelled()
            || matches!(
                self.p.store.get(&self.p.session_id).map(|m| m.status),
                Ok(SessionStatus::Killed)
            );
        let status = if killed {
            SessionStatus::Killed
        } else {
            status
        };
        if let Err(e) = self.p.store.set_status(&self.p.session_id, status) {
            tracing::warn!(session = %self.p.session_id, "session status not kept: {e}");
        }
    }
}

fn est_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

#[must_use]
pub(crate) fn display_path(cwd: &str, path: &str) -> String {
    let p = path.trim().replace('\\', "/");
    let c = cwd.trim().replace('\\', "/");
    let c = c.trim_end_matches('/');
    let inside = (!c.is_empty())
        .then(|| parzi_core::paths::strip_prefix_fold(&p, c)?.strip_prefix('/'))
        .flatten();
    inside
        .unwrap_or_else(|| p.trim_start_matches("./"))
        .to_string()
}

pub(crate) struct RunTally {
    pub(crate) session: String,
    pub(crate) cause: RunCause,
    pub(crate) cwd: String,
    pub(crate) first_event: usize,
    pub(crate) started: Instant,
    edits: Vec<String>,
    shells: HashMap<String, String>,
    pub(crate) checks: Vec<Check>,
    pub(crate) cost: Option<f64>,
    pub(crate) end: Option<(RunEndKind, Option<String>)>,
    pub(crate) git: Option<tokio::task::JoinHandle<Option<crate::gitmark::GitMark>>>,
    pub(crate) recorded: bool,
}

impl RunTally {
    pub(crate) fn new(session: &str, cause: RunCause, cwd: &str) -> Self {
        Self {
            session: session.to_string(),
            cause,
            cwd: cwd.to_string(),
            first_event: 0,
            started: Instant::now(),
            edits: vec![],
            shells: HashMap::new(),
            checks: vec![],
            cost: None,
            end: None,
            git: None,
            recorded: false,
        }
    }

    pub(crate) fn tool_started(&mut self, id: &str, name: &str, input: &Value) {
        for p in edit_paths(name, input) {
            let shown = display_path(&self.cwd, &p);
            if !self
                .edits
                .iter()
                .any(|e| parzi_core::paths::same_path(e, &shown))
            {
                self.edits.push(shown);
            }
        }
        if let Some(cmd) = shell_command(name, input).filter(|c| is_check(c)) {
            self.shells.insert(id.to_string(), check_label(&cmd));
        }
    }

    pub(crate) fn tool_finished(&mut self, id: &str, ok: bool) {
        if let Some(cmd) = self.shells.remove(id) {
            self.checks.push(Check { cmd, ok });
        }
    }

    pub(crate) fn usage(&mut self, cost: Option<f64>) {
        if let Some(c) = cost {
            self.cost = Some(self.cost.unwrap_or(0.0) + c);
        }
    }

    pub(crate) fn edits(&self) -> &[String] {
        &self.edits
    }
}

#[cfg(test)]
mod tests;
