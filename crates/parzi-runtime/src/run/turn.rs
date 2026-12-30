//! One turn: the agent's events as they stream in, what is kept of them,
//! and the watch that stops a turn that hangs or loops.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parzi_core::store::Event;
use parzi_providers::{PermissionGate, ProviderError, ProviderEvent, TurnEnd, TurnSpec};
use serde_json::Value;

use super::{EngineRun, Outcome};
use crate::handler::RunEvent;
use crate::orchestrator::{set_run_session, VendorSession};
use crate::tools::{display_name, humanize_tool_call};

/// A turn that produces no provider events for this long is treated as stuck.
const IDLE_LIMIT: Duration = Duration::from_mins(20);
/// An agent repeating the very same tool call this many times in a row is
/// looping. Long turns of different calls are fine: budget and Stop cover those.
const REPEAT_LIMIT: u32 = 30;
/// How often a quiet turn says so in the log, so a hang leaves evidence.
const QUIET_LOG_EVERY: Duration = Duration::from_mins(2);
/// How long to let a cancelled turn wind down before giving up on it.
const POST_CANCEL_GRACE: Duration = Duration::from_secs(15);

const OUTPUT_CHARS: usize = 20_000;
/// What the window shows of a step's output (it shows no more saved either).
const LIVE_OUTPUT_CHARS: usize = 6_000;

enum TurnHalt {
    Quiet,
    Loopy,
}

#[derive(Default)]
struct Turn {
    pending: Option<String>,
    partial: String,
    started: HashMap<String, Instant>,
}

fn cancel_notice(text: &str) -> bool {
    let t = text.trim().to_ascii_lowercase();
    !t.is_empty() && t.len() <= 100 && (t.contains("cancelled") || t.contains("canceled"))
}

/// The session's own folders outside the one it works in.
fn own_folders(session: &str, cwd: &str) -> Vec<PathBuf> {
    [
        parzi_core::paths::scratch_dir(session),
        parzi_core::paths::sessions_dir().map(|d| d.join(session)),
    ]
    .into_iter()
    .flatten()
    .filter(|d| d.is_dir() && d.as_path() != std::path::Path::new(cwd))
    .collect()
}

impl EngineRun {
    pub(super) async fn turn(&self, text: &str, pictures: &[PathBuf], compact: bool) -> Outcome {
        let registration = self
            .p
            .mcp
            .as_ref()
            .map(|m| m.register(&self.p.session_id, self.p.host.clone()));
        if let Some(r) = &registration {
            self.p.host.link_shell(&r.server.url);
        }
        let spec = TurnSpec {
            cwd: PathBuf::from(&self.p.cwd),
            model: self.p.model.clone(),
            effort: self.p.effort.clone(),
            instructions: Some(self.p.instructions.clone()).filter(|i| !i.trim().is_empty()),
            resume: self.resume.lock().ok().and_then(|r| r.clone()),
            prompt: text.to_string(),
            images: pictures.to_vec(),
            tools: registration.as_ref().map(|r| r.server.clone()),
            compact,
            folders: own_folders(&self.p.session_id, &self.p.cwd),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let turn_cancel = self.p.cancel.child_token();
        let mut task = {
            let provider = self.p.provider.clone();
            let gate: Arc<dyn PermissionGate> = self.p.host.clone();
            let cancel = turn_cancel.clone();
            tokio::spawn(async move { provider.run_turn(spec, gate, tx, cancel).await })
        };
        let mut turn = Turn::default();
        let mut paused: Option<String> = None;
        let mut closed: Option<String> = None;
        let mut watch = TurnWatch::new();
        let mut next_quiet_log = tokio::time::Instant::now() + QUIET_LOG_EVERY;
        let mut stop_logged = false;
        let mut halt: Option<TurnHalt> = None;
        loop {
            let wake = next_quiet_log.min(watch.last_at + IDLE_LIMIT);
            tokio::select! {
                () = self.p.cancel.cancelled(), if !stop_logged => {
                    stop_logged = true;
                    self.log_quiet("stop asked", &watch);
                }
                got = tokio::time::timeout_at(wake, rx.recv()) => match got {
                    Err(_) if watch.last_at.elapsed() < IDLE_LIMIT => {
                        self.log_quiet("turn is quiet", &watch);
                        next_quiet_log = tokio::time::Instant::now() + QUIET_LOG_EVERY;
                    }
                    Err(_) => {
                        // No provider events for a long while: the agent went
                        // quiet. Stop waiting on it instead of hanging forever.
                        self.log_quiet("turn went quiet for too long; cancelling", &watch);
                        turn_cancel.cancel();
                        halt = Some(TurnHalt::Quiet);
                        break;
                    }
                    Ok(None) => break,
                    Ok(Some(ev)) => {
                        next_quiet_log = tokio::time::Instant::now() + QUIET_LOG_EVERY;
                        if watch.saw(&ev) >= REPEAT_LIMIT {
                            // The agent keeps making the same call without ever
                            // finishing: stop it instead of looping forever.
                            self.log_quiet("turn keeps repeating one tool call; cancelling", &watch);
                            turn_cancel.cancel();
                            halt = Some(TurnHalt::Loopy);
                            break;
                        }
                        if let ProviderEvent::Notice(ref text) = ev {
                            if text.contains("exited before it answered") {
                                closed = Some(text.clone());
                            }
                        }
                        if let Some(reason) = self.on_event(ev, &mut turn) {
                            if paused.is_none() {
                                paused = Some(reason);
                                turn_cancel.cancel();
                            }
                        }
                    }
                }
            }
        }
        let result = if let Some(kind) = halt {
            // Give a wedged driver a short grace period to wind down, then
            // stop waiting no matter what. select! pins the branches itself.
            tokio::select! {
                biased;
                _ = &mut task => {}
                () = tokio::time::sleep(POST_CANCEL_GRACE) => {}
            }
            task.abort();
            while let Ok(ev) = rx.try_recv() {
                let _ = self.on_event(ev, &mut turn);
            }
            let name = parzi_providers::display_name(&self.p.provider_id);
            Err(ProviderError::process(match kind {
                TurnHalt::Quiet => format!(
                    "{name} went quiet for too long with no output, so the turn was stopped. Send again to continue."
                ),
                TurnHalt::Loopy => format!(
                    "{name} kept calling the same tool without finishing ({REPEAT_LIMIT} times in a row), so the turn was stopped. Send again to continue."
                ),
            }))
        } else {
            task.await.unwrap_or_else(|e| {
                Err(ProviderError::process(format!("the provider stopped: {e}")))
            })
        };
        drop(registration);
        let completed = paused.is_none() && matches!(result, Ok(TurnEnd::Completed));
        if !completed {
            if turn.pending.as_deref().is_some_and(cancel_notice) {
                turn.pending = None;
            }
            if cancel_notice(&turn.partial) {
                turn.partial.clear();
            }
        }
        self.flush(&mut turn, completed);
        if !completed {
            self.keep_partial(&mut turn);
        }
        if let Some(reason) = paused {
            return Outcome::Paused(reason);
        }
        match result {
            Ok(TurnEnd::Completed) => Outcome::Completed,
            Ok(TurnEnd::Interrupted) => match closed.filter(|_| !self.p.cancel.is_cancelled()) {
                Some(reason) => Outcome::Closed(reason),
                None => Outcome::Interrupted,
            },
            Err(_) if self.p.cancel.is_cancelled() => Outcome::Interrupted,
            Err(e) => Outcome::Failed(e),
        }
    }

    fn log_quiet(&self, what: &str, watch: &TurnWatch) {
        tracing::warn!(
            session = %self.p.session_id,
            provider = %self.p.provider_id,
            quiet_secs = watch.last_at.elapsed().as_secs(),
            last_event = watch.last_kind,
            pending_tools = %watch.pending_names(),
            "{what}"
        );
    }

    fn flush(&self, turn: &mut Turn, done: bool) {
        if let Some(text) = turn.pending.take() {
            if self.caught(&text, true) {
                return;
            }
            self.save_reply(text, done);
        }
    }

    fn keep_partial(&self, turn: &mut Turn) {
        let partial = std::mem::take(&mut turn.partial);
        if !partial.trim().is_empty() && !self.caught("", false) {
            self.save_reply(partial, false);
        }
    }

    /// Saves words the agent said, and copies of the pictures in them.
    fn save_reply(&self, text: String, done: bool) {
        let p = &self.p;
        let said = Event::Assistant { text, done };
        let _ = p.store.append(&p.session_id, &said);
        // After it: a copy belongs to the replies saved up to its own time.
        if let Event::Assistant { text, .. } = &said {
            crate::reply_pictures::keep_all(&p.store, &p.session_id, &p.cwd, text);
        }
    }

    fn on_event(&self, ev: ProviderEvent, turn: &mut Turn) -> Option<String> {
        let sid = &self.p.session_id;
        match ev {
            ProviderEvent::Session { resume } => {
                if let Ok(mut r) = self.resume.lock() {
                    *r = Some(resume.clone());
                }
                set_run_session(
                    sid,
                    Some(VendorSession {
                        provider: self.p.provider_id.clone(),
                        resume,
                    }),
                );
            }
            ProviderEvent::TextDelta(t) => {
                turn.partial.push_str(&t);
                self.count_estimate(&t);
                if !self.caught("", false) {
                    self.p.sink.emit(RunEvent::Text(t));
                }
            }
            ProviderEvent::ReasoningDelta(text) => {
                self.count_estimate(&text);
                if !self.caught("", false) {
                    self.p.sink.emit(RunEvent::Reasoning { text });
                }
            }
            ProviderEvent::Message(text) => {
                self.flush(turn, false);
                turn.pending = Some(text);
                turn.partial.clear();
            }
            ProviderEvent::Reasoning(text) => {
                if !self.caught("", false) {
                    let _ = self.p.store.append(sid, &Event::Reasoning { text });
                }
            }
            ProviderEvent::ToolStarted { id, name, input } => {
                self.flush(turn, false);
                turn.started.insert(id.clone(), Instant::now());
                let shown = display_name(&name);
                let label = humanize_tool_call(&name, &input);
                crate::run_hooks::tool_started(&self.p.tally, &id, &shown, &input);
                if let Some(todo) = parzi_core::widgets::todo_from_agent(&shown, &input) {
                    let _ = self.p.store.append(
                        sid,
                        &Event::Widget {
                            fence: "parzi-todo".into(),
                            payload: todo.clone(),
                        },
                    );
                    let _ = self
                        .p
                        .store
                        .set_plan(sid, parzi_core::store::SessionPlan::from_payload(&todo));
                    self.p.sink.emit(RunEvent::Todo { todo });
                }
                let _ = self.p.store.append(
                    sid,
                    &Event::ToolCall {
                        id: id.clone(),
                        name: shown.clone(),
                        args: input.clone(),
                    },
                );
                self.p.sink.emit(RunEvent::ToolCall {
                    id,
                    name: shown,
                    label,
                    args: input,
                });
            }
            ProviderEvent::ToolFinished {
                id,
                name,
                ok,
                output,
            } => {
                let ms = turn.started.remove(&id).map_or(0, |t| {
                    t.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
                });
                let shown = display_name(&name);
                self.tally(|t| t.tool_finished(&id, ok));
                let output: String = output.chars().take(OUTPUT_CHARS).collect();
                let live: String = output.chars().take(LIVE_OUTPUT_CHARS).collect();
                let _ = self.p.store.append(
                    sid,
                    &Event::ToolResult {
                        id: id.clone(),
                        name: shown.clone(),
                        ok,
                        output,
                        ms,
                    },
                );
                self.p.sink.emit(RunEvent::ToolResult {
                    id,
                    name: shown,
                    ok,
                    ms,
                    output: live,
                });
            }
            ProviderEvent::Usage {
                input,
                output,
                cost_usd,
            } => {
                self.usage_seen.store(true, Ordering::Relaxed);
                if cost_usd.is_some() {
                    self.cost_seen.store(true, Ordering::Relaxed);
                }
                let cost = cost_usd.unwrap_or(0.0);
                self.tally(|t| t.usage(cost_usd));
                let _ = self.p.store.add_usage(sid, input, output, cost);
                self.p.sink.emit(RunEvent::Usage {
                    tokens_in: input,
                    tokens_out: output,
                    cost_usd: cost,
                });
                let spent = self.spent.lock().ok().map(|mut s| {
                    s.0 = s.0.saturating_add(input.saturating_add(output));
                    s.1 += cost;
                    *s
                })?;
                if !self.p.budget.is_unlimited() {
                    return self.p.budget.exceeded(spent.0, spent.1);
                }
            }
            ProviderEvent::Context { used, limit } => {
                let _ = self.p.store.set_context(sid, used, limit);
                self.p.sink.emit(RunEvent::Context { used, limit });
            }
            ProviderEvent::Limits(windows) => {
                self.p.status.update_usage(&self.p.provider_id, &windows);
            }
            ProviderEvent::Notice(text) => self.note(text),
            ProviderEvent::Compacted { before, after } => {
                if self.p.compact {
                    if let Ok(mut c) = self.compacted.lock() {
                        *c = Some((before, after));
                    }
                } else {
                    self.flush(turn, false);
                    let _ = self.p.store.append(
                        sid,
                        &Event::Checkpoint {
                            summary: String::new(),
                            before,
                            after,
                        },
                    );
                    self.p.sink.emit(RunEvent::Notice {
                        text: format!(
                            "{} compacted the conversation",
                            parzi_providers::display_name(&self.p.provider_id)
                        ),
                    });
                }
                if let Some(used) = after {
                    let limit = self.p.store.get(sid).map_or(0, |m| m.context_limit);
                    let _ = self.p.store.set_context(sid, used, limit);
                    self.p.sink.emit(RunEvent::Context { used, limit });
                }
            }
        }
        None
    }

    fn count_estimate(&self, text: &str) {
        if self.usage_seen.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut est) = self.est_tokens.lock() {
            *est = est.saturating_add((text.chars().count() as u64).div_ceil(4));
        }
    }
}
/// What a turn last heard from its agent: the evidence a hang leaves behind,
/// and the count of one tool call repeated in a row.
struct TurnWatch {
    last_at: tokio::time::Instant,
    last_kind: &'static str,
    pending: HashMap<String, String>,
    last_call: Option<(String, Value)>,
    repeats: u32,
}

impl TurnWatch {
    fn new() -> Self {
        Self {
            last_at: tokio::time::Instant::now(),
            last_kind: "none",
            pending: HashMap::new(),
            last_call: None,
            repeats: 0,
        }
    }

    /// Notes an event and returns how many times in a row its tool call has been made.
    fn saw(&mut self, ev: &ProviderEvent) -> u32 {
        self.last_at = tokio::time::Instant::now();
        self.last_kind = match ev {
            ProviderEvent::Session { .. } => "session",
            ProviderEvent::TextDelta(_) | ProviderEvent::Message(_) => "text",
            ProviderEvent::ReasoningDelta(_) | ProviderEvent::Reasoning(_) => "reasoning",
            ProviderEvent::ToolStarted { .. } => "tool_started",
            ProviderEvent::ToolFinished { .. } => "tool_finished",
            ProviderEvent::Usage { .. } | ProviderEvent::Context { .. } => "usage",
            ProviderEvent::Limits(_) => "limits",
            ProviderEvent::Notice(_) => "notice",
            ProviderEvent::Compacted { .. } => "compacted",
        };
        match ev {
            ProviderEvent::ToolStarted { id, name, input } => {
                self.pending.insert(id.clone(), name.clone());
                let empty = input.is_null() || input.as_object().is_some_and(|o| o.is_empty());
                let same = self
                    .last_call
                    .as_ref()
                    .is_some_and(|(n, i)| n == name && i == input);
                self.repeats = match (empty, same) {
                    (true, _) => 0,
                    (false, true) => self.repeats + 1,
                    (false, false) => 1,
                };
                self.last_call = Some((name.clone(), input.clone()));
                self.repeats
            }
            ProviderEvent::ToolFinished { id, .. } => {
                self.pending.remove(id);
                0
            }
            _ => 0,
        }
    }

    fn pending_names(&self) -> String {
        let mut names: Vec<&str> = self.pending.values().map(String::as_str).collect();
        names.sort_unstable();
        let more = names.len().saturating_sub(5);
        names.truncate(5);
        let list = names.join(",");
        if more > 0 {
            format!("{list} and {more} more")
        } else {
            list
        }
    }
}
