//! A running turn: Codex's notifications turned into Parzi's events, and
//! the errors it reports classed.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::types::{ErrorClass, EventTx, ProviderError, ProviderEvent, TurnEnd};

use super::windows;

pub(super) struct Turn {
    pub(super) thread: String,
    pub(super) turn: String,
    pub(super) file_paths: HashMap<String, Vec<String>>,
    last_error: Option<ProviderError>,
    pub(super) interrupting: bool,
}

impl Turn {
    pub(super) fn new(thread: String, turn: String) -> Self {
        Self {
            thread,
            turn,
            file_paths: HashMap::new(),
            last_error: None,
            interrupting: false,
        }
    }

    fn ours(&self, params: &Value) -> bool {
        params
            .get("threadId")
            .and_then(Value::as_str)
            .is_none_or(|t| t == self.thread)
    }

    pub(super) fn notification(
        &mut self,
        method: &str,
        p: &Value,
        events: &EventTx,
    ) -> Result<Option<TurnEnd>, ProviderError> {
        if !self.ours(p) {
            return Ok(None);
        }
        let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match method {
            "item/agentMessage/delta" => {
                let _ = events.send(ProviderEvent::TextDelta(s("delta")));
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let _ = events.send(ProviderEvent::ReasoningDelta(s("delta")));
            }
            "item/started" => {
                if let Some(item) = p.get("item") {
                    self.item_started(item, events);
                }
            }
            "item/completed" => {
                if let Some(item) = p.get("item") {
                    item_completed(item, events);
                }
            }
            "thread/tokenUsage/updated" => {
                let u = p.get("tokenUsage").unwrap_or(&Value::Null);
                let n = |path: &str| u.pointer(path).and_then(Value::as_u64).unwrap_or(0);
                let (input, output) = (n("/last/inputTokens"), n("/last/outputTokens"));
                let _ = events.send(ProviderEvent::Usage {
                    input,
                    output,
                    cost_usd: None,
                });
                if let Some(limit) = u.get("modelContextWindow").and_then(Value::as_u64) {
                    let _ = events.send(ProviderEvent::Context {
                        used: input + output,
                        limit,
                    });
                }
            }
            "account/rateLimits/updated" => {
                let w = windows(p.get("rateLimits").unwrap_or(&Value::Null));
                if !w.is_empty() {
                    let _ = events.send(ProviderEvent::Limits(w));
                }
            }
            "model/rerouted" => {
                let _ = events.send(ProviderEvent::Notice(format!(
                    "Codex switched from {} to {}",
                    s("fromModel"),
                    s("toModel")
                )));
            }
            "error" => {
                let err = turn_error(p.get("error").unwrap_or(&Value::Null));
                if p.get("willRetry").and_then(Value::as_bool) == Some(true) {
                    let _ = events.send(ProviderEvent::Notice(format!("Codex is retrying: {err}")));
                } else {
                    self.last_error = Some(err);
                }
            }
            "turn/completed" => {
                let turn = p.get("turn").unwrap_or(&Value::Null);
                let id = turn.get("id").and_then(Value::as_str).unwrap_or("");
                if !self.turn.is_empty() && !id.is_empty() && id != self.turn {
                    return Ok(None);
                }
                return match turn.get("status").and_then(Value::as_str).unwrap_or("") {
                    "interrupted" => Ok(Some(TurnEnd::Interrupted)),
                    "failed" => Err(match turn.get("error").filter(|e| !e.is_null()) {
                        Some(e) => turn_error(e),
                        None => self.last_error.take().unwrap_or_else(|| {
                            ProviderError::new(
                                ErrorClass::Unknown,
                                "Codex ended the turn as failed",
                            )
                        }),
                    }),
                    _ if self.interrupting => Ok(Some(TurnEnd::Interrupted)),
                    _ => Ok(Some(TurnEnd::Completed)),
                };
            }
            _ => {}
        }
        Ok(None)
    }

    fn item_started(&mut self, item: &Value, events: &EventTx) {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let (name, input) = match item.get("type").and_then(Value::as_str).unwrap_or("") {
            "commandExecution" => (
                "shell".to_string(),
                json!({"command": item.get("command"), "cwd": item.get("cwd")}),
            ),
            "fileChange" => {
                let paths: Vec<String> = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.get("path").and_then(Value::as_str).map(str::to_string))
                    .collect();
                self.file_paths.insert(id.clone(), paths.clone());
                ("edit".to_string(), json!({"paths": paths}))
            }
            "mcpToolCall" => (
                format!(
                    "{}.{}",
                    item.get("server").and_then(Value::as_str).unwrap_or("mcp"),
                    item.get("tool").and_then(Value::as_str).unwrap_or("tool")
                ),
                item.get("arguments").cloned().unwrap_or(Value::Null),
            ),
            "webSearch" => (
                "web_search".to_string(),
                json!({"query": item.get("query")}),
            ),
            _ => return,
        };
        let _ = events.send(ProviderEvent::ToolStarted { id, name, input });
    }
}

fn item_completed(item: &Value, events: &EventTx) {
    let id = item
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let status = item
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("completed");
    let finished = |name: &str, ok: bool, output: String| {
        let _ = events.send(ProviderEvent::ToolFinished {
            id: id.clone(),
            name: name.to_string(),
            ok,
            output,
        });
    };
    match item.get("type").and_then(Value::as_str).unwrap_or("") {
        "contextCompaction" => {
            let _ = events.send(ProviderEvent::Compacted {
                before: None,
                after: None,
            });
        }
        "agentMessage" => {
            let text = item.get("text").and_then(Value::as_str).unwrap_or("");
            if !text.trim().is_empty() {
                let _ = events.send(ProviderEvent::Message(text.to_string()));
            }
        }
        "reasoning" => {
            let mut parts = vec![];
            for key in ["summary", "content"] {
                for p in item
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(t) = p.as_str().or_else(|| p.get("text").and_then(Value::as_str)) {
                        parts.push(t.to_string());
                    }
                }
            }
            let text = parts.join("\n\n");
            if !text.trim().is_empty() {
                let _ = events.send(ProviderEvent::Reasoning(text));
            }
        }
        "commandExecution" => {
            let exit = item.get("exitCode").and_then(Value::as_i64);
            finished(
                "shell",
                status == "completed" && exit.is_none_or(|c| c == 0),
                item.get("aggregatedOutput")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
        }
        "fileChange" => {
            let paths: Vec<&str> = item
                .get("changes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|c| c.get("path").and_then(Value::as_str))
                .collect();
            finished("edit", status == "completed", paths.join("\n"));
        }
        "mcpToolCall" => {
            let ok = status == "completed" && item.get("error").is_none_or(Value::is_null);
            let output = match item.get("error").filter(|e| !e.is_null()) {
                Some(e) => e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_string(),
                None => item
                    .pointer("/result/content")
                    .and_then(Value::as_array)
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(|p| p.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default(),
            };
            let name = format!(
                "{}.{}",
                item.get("server").and_then(Value::as_str).unwrap_or("mcp"),
                item.get("tool").and_then(Value::as_str).unwrap_or("tool")
            );
            finished(&name, ok, output);
        }
        "webSearch" => finished("web_search", true, String::new()),
        _ => {}
    }
}

pub(super) fn turn_error(e: &Value) -> ProviderError {
    let message = e
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Codex reported an error")
        .to_string();
    let info = e.get("codexErrorInfo").unwrap_or(&Value::Null);
    let kind = info
        .as_str()
        .map(str::to_string)
        .or_else(|| info.as_object().and_then(|o| o.keys().next().cloned()))
        .unwrap_or_default();
    let class = match kind.as_str() {
        "unauthorized" => ErrorClass::Auth,
        "usageLimitExceeded" | "rateLimitExceeded" | "sessionBudgetExceeded" => {
            ErrorClass::RateLimit
        }
        "serverOverloaded"
        | "internalServerError"
        | "httpConnectionFailed"
        | "responseStreamConnectionFailed"
        | "responseStreamDisconnected" => ErrorClass::Overloaded,
        "contextWindowExceeded" => ErrorClass::ContextOverflow,
        "badRequest" => ErrorClass::BadRequest,
        _ => ErrorClass::Unknown,
    };
    ProviderError::new(class, message)
}
