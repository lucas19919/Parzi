//! The stream-json link to Claude Code: lines in, control requests out and
//! the answers matched back to them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot, Mutex};

use crate::jsonrpc::{read_line, Line, MAX_LINE};
use crate::types::{ErrorClass, ProviderError};

type Waiters = std::sync::Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>;

pub(super) struct Link {
    stdin: Mutex<Option<Box<dyn AsyncWrite + Send + Unpin>>>,
    pub(super) waiters: Waiters,
    counter: AtomicU64,
    closed: AtomicBool,
}

struct Waiting<'a> {
    waiters: &'a Waiters,
    id: &'a str,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Ok(mut w) = self.waiters.lock() {
            w.remove(self.id);
        }
    }
}

impl Link {
    pub(super) fn start<R, W>(reader: R, writer: W) -> (Arc<Self>, mpsc::UnboundedReceiver<Value>)
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let link = Arc::new(Self {
            stdin: Mutex::new(Some(Box::new(writer))),
            waiters: std::sync::Mutex::new(HashMap::new()),
            counter: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let reading = link.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(reader);
            let mut buf = Vec::new();
            loop {
                match read_line(&mut reader, &mut buf, MAX_LINE).await {
                    Ok(Line::Eof) | Err(_) => break,
                    Ok(Line::Dropped(n)) => {
                        tracing::warn!(
                            "dropped a {n}-byte line from Claude Code: over the 32 MiB cap"
                        );
                        continue;
                    }
                    Ok(Line::Text) => {}
                }
                let text = String::from_utf8_lossy(&buf);
                let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
                    continue;
                };
                if v.get("type").and_then(Value::as_str) == Some("control_response") {
                    reading.settle(&v);
                } else if tx.send(v).is_err() {
                    break;
                }
            }
            reading.fail_all();
        });
        (link, rx)
    }

    pub(super) async fn send(&self, v: &Value) -> Result<(), ProviderError> {
        let mut line = v.to_string();
        line.push('\n');
        let mut guard = self.stdin.lock().await;
        let w = guard
            .as_mut()
            .ok_or_else(|| ProviderError::process("Claude Code input is closed"))?;
        w.write_all(line.as_bytes())
            .await
            .map_err(|e| ProviderError::process(format!("writing to Claude Code: {e}")))?;
        w.flush()
            .await
            .map_err(|e| ProviderError::process(format!("writing to Claude Code: {e}")))
    }

    pub(super) async fn close(&self) {
        if let Some(mut w) = self.stdin.lock().await.take() {
            let _ = w.shutdown().await;
        }
    }

    pub(super) async fn control(
        &self,
        request: Value,
        limit: Duration,
    ) -> Result<Value, ProviderError> {
        let n = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!(
            "req_{n}_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let subtype = request
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or("request")
            .to_string();
        let (tx, rx) = oneshot::channel();
        if let Ok(mut w) = self.waiters.lock() {
            w.insert(id.clone(), tx);
        }
        let _waiting = Waiting {
            waiters: &self.waiters,
            id: &id,
        };
        if self.closed.load(Ordering::Acquire) {
            return Err(ProviderError::process(format!(
                "Claude Code exited during {subtype}"
            )));
        }
        self.send(&json!({"type": "control_request", "request_id": id, "request": request}))
            .await?;
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => Err(ProviderError::new(
                ErrorClass::Unknown,
                format!("Claude Code refused {subtype}: {e}"),
            )),
            Ok(Err(_)) => Err(ProviderError::process(format!(
                "Claude Code exited during {subtype}"
            ))),
            Err(_) => Err(ProviderError::process(format!(
                "Claude Code did not answer {subtype} within {}s",
                limit.as_secs()
            ))),
        }
    }

    fn settle(&self, v: &Value) {
        let Some(r) = v.get("response") else { return };
        let Some(id) = r.get("request_id").and_then(Value::as_str) else {
            return;
        };
        let Some(waiter) = self.waiters.lock().ok().and_then(|mut w| w.remove(id)) else {
            return;
        };
        let outcome = if r.get("subtype").and_then(Value::as_str) == Some("error") {
            Err(r
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("error")
                .to_string())
        } else {
            Ok(r.get("response").cloned().unwrap_or(Value::Null))
        };
        let _ = waiter.send(outcome);
    }

    fn fail_all(&self) {
        self.closed.store(true, Ordering::Release);
        if let Ok(mut w) = self.waiters.lock() {
            w.clear();
        }
    }

    pub(super) async fn answer(&self, request_id: &str, response: Value) {
        let _ = self
            .send(&json!({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": request_id, "response": response},
            }))
            .await;
    }

    pub(super) async fn answer_error(&self, request_id: &str, error: &str) {
        let _ = self
            .send(&json!({
                "type": "control_response",
                "response": {"subtype": "error", "request_id": request_id, "error": error},
            }))
            .await;
    }
}
