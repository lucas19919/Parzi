//! What an agent streams during a turn: reply and thought text, tool calls,
//! usage, and the commands it offers.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::types::{EventTx, ProviderEvent};

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().map(text_of).collect::<Vec<_>>().join("\n"),
        Value::Object(o) => {
            if let Some(t) = o.get("text").and_then(Value::as_str) {
                return t.to_string();
            }
            o.get("content").map(text_of).unwrap_or_default()
        }
        _ => String::new(),
    }
}

#[derive(Default)]
pub(super) struct Buffers {
    message: String,
    thought: String,
}

impl Buffers {
    pub(super) fn flush(&mut self, events: &EventTx) {
        let thought = std::mem::take(&mut self.thought);
        if !thought.trim().is_empty() {
            let _ = events.send(ProviderEvent::Reasoning(thought));
        }
        let message = std::mem::take(&mut self.message);
        if !message.trim().is_empty() {
            let _ = events.send(ProviderEvent::Message(message));
        }
    }
}

pub(super) type Names = Arc<Mutex<HashMap<String, String>>>;

pub(super) struct Seen {
    pub(super) buffers: Buffers,
    pub(super) names: Names,
    pub(super) last_cost: Option<f64>,
    pub(super) commands: Vec<String>,
    pub(super) context: Option<u64>,
    /// Tool calls not yet reported finished, with the reply-text count when
    /// each started.
    pub(super) open_tools: HashMap<String, u64>,
    /// Open commands, which run until they report finished however much the
    /// agent writes meanwhile (Antigravity sends a command to the background
    /// after a few seconds and narrates while it runs).
    pub(super) open_commands: HashSet<String>,
    /// The agent started subagents of its own this turn (Antigravity's
    /// `invoke_subagent`). It says "waiting for the other one" and goes quiet
    /// while they think, then answers the prompt when they are done, so its
    /// silence is not a wedge.
    pub(super) subagents: bool,
    /// How many non-empty reply chunks have streamed this turn.
    pub(super) text_seq: u64,
    pub(super) usage_after_reply: bool,
}

impl Seen {
    /// Whether an open tool call may still be working. A tool started before
    /// the latest reply text has been answered: the model wrote more after
    /// it, so it took its next step. Some agents (Antigravity) only report
    /// their read and edit calls finished when the whole prompt ends, and
    /// those must not hold the turn open once the reply is written.
    pub(super) fn tools_running(&self) -> bool {
        !self.open_commands.is_empty() || self.open_tools.values().any(|&at| at == self.text_seq)
    }
}

pub(super) fn listed_commands(u: &Value) -> Option<Vec<String>> {
    if u.get("sessionUpdate").and_then(Value::as_str) != Some("available_commands_update") {
        return None;
    }
    Some(
        u.get("availableCommands")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.get("name").and_then(Value::as_str))
            .map(|n| n.trim_start_matches('/').to_string())
            .collect(),
    )
}

pub(super) fn update(u: &Value, sid: &str, resumable: bool, seen: &mut Seen, events: &EventTx) {
    let chunk = || u.get("content").map(text_of).unwrap_or_default();
    let buffers = &mut seen.buffers;
    let last_cost = &mut seen.last_cost;
    match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
        "agent_message_chunk" => {
            seen.usage_after_reply = false;
            let t = chunk();
            if !t.trim().is_empty() {
                seen.text_seq += 1;
            }
            buffers.message.push_str(&t);
            let _ = events.send(ProviderEvent::TextDelta(t));
        }
        "agent_thought_chunk" => {
            seen.usage_after_reply = false;
            let t = chunk();
            buffers.thought.push_str(&t);
            let _ = events.send(ProviderEvent::ReasoningDelta(t));
        }
        "tool_call" => {
            seen.usage_after_reply = false;
            buffers.flush(events);
            let id = u
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = u
                .get("title")
                .or_else(|| u.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            if let Ok(mut names) = seen.names.lock() {
                names.insert(id.clone(), name.clone());
            }
            let _ = events.send(ProviderEvent::ToolStarted {
                id: id.clone(),
                name: name.clone(),
                input: u.get("rawInput").cloned().unwrap_or(Value::Null),
            });
            let input = u.get("rawInput").unwrap_or(&Value::Null);
            if input
                .get("Subagents")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                seen.subagents = true;
            }
            if !finish_tool(u, &id, &name, events) && !id.is_empty() {
                if u.get("kind").and_then(Value::as_str) == Some("execute") {
                    seen.open_commands.insert(id.clone());
                }
                seen.open_tools.insert(id, seen.text_seq);
            }
        }
        "tool_call_update" => {
            seen.usage_after_reply = false;
            let id = u
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = seen
                .names
                .lock()
                .ok()
                .and_then(|n| n.get(&id).cloned())
                .unwrap_or_else(|| "tool".into());
            if finish_tool(u, &id, &name, events) {
                seen.open_tools.remove(&id);
                seen.open_commands.remove(&id);
            }
        }
        "usage_update" => {
            if let (Some(used), Some(limit)) = (
                u.get("used").and_then(Value::as_u64),
                u.get("size").and_then(Value::as_u64),
            ) {
                let _ = events.send(ProviderEvent::Context { used, limit });
            }
            if let Some(total) = u.pointer("/cost/amount").and_then(Value::as_f64) {
                let delta = total - last_cost.unwrap_or(total);
                *last_cost = Some(total);
                if delta > 0.0 {
                    let _ = events.send(ProviderEvent::Usage {
                        input: 0,
                        output: 0,
                        cost_usd: Some(delta),
                    });
                }
                if resumable {
                    let _ = events.send(ProviderEvent::Session {
                        resume: json!({"session_id": sid, "cost": total}),
                    });
                }
            }
            if !seen.buffers.message.trim().is_empty() && !seen.tools_running() {
                seen.usage_after_reply = true;
            }
        }
        "available_commands_update" => {
            if let Some(list) = listed_commands(u) {
                seen.commands = list;
            }
        }
        "response_completed" => {
            let n = |k: &str| {
                u.pointer(&format!("/usage/{k}"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            let used = n("input_tokens")
                + n("cache_read_input_tokens")
                + n("cache_creation_input_tokens")
                + n("output_tokens");
            if used > 0 {
                seen.context = Some(used);
            }
            if !seen.buffers.message.trim().is_empty() && !seen.tools_running() {
                seen.usage_after_reply = true;
            }
        }
        "auto_compact_completed" => {
            buffers.flush(events);
            let n = |k: &str| u.get(k).and_then(Value::as_u64);
            seen.context = n("tokens_after");
            let _ = events.send(ProviderEvent::Compacted {
                before: n("tokens_before"),
                after: n("tokens_after"),
            });
        }
        _ => {}
    }
}

fn finish_tool(u: &Value, id: &str, name: &str, events: &EventTx) -> bool {
    let status = u.get("status").and_then(Value::as_str).unwrap_or("");
    if !matches!(status, "completed" | "failed" | "cancelled" | "canceled") {
        return false;
    }
    let mut output = u.get("content").map(text_of).unwrap_or_default();
    if output.trim().is_empty() {
        output = u
            .get("rawOutput")
            .map(|o| o.as_str().map_or_else(|| o.to_string(), str::to_string))
            .unwrap_or_default();
    }
    let _ = events.send(ProviderEvent::ToolFinished {
        id: id.to_string(),
        name: name.to_string(),
        ok: tool_ok(status, &output),
        output,
    });
    true
}

pub(super) fn tool_ok(status: &str, output: &str) -> bool {
    status == "completed" || (status == "failed" && output.contains("approved but never executed"))
}
