//! A live connection to Parzi on a remote machine: requests and their
//! answers, and the events it sends.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::oneshot;

use super::{last_line, spawn_error, Transport, CONNECT, MAX_REPLY, REMOTE_BIN};
use crate::provision;

type Waiters = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;
type EventSink = Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<Value>>>>;

pub struct Link {
    stdin: tokio::sync::Mutex<ChildStdin>,
    waiters: Waiters,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    events: EventSink,
    stderr: Arc<Mutex<String>>,
    _child: Child,
    reader: tokio::task::JoinHandle<()>,
    pub version: String,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Link {
    pub async fn open(transport: &Transport) -> Result<Self, String> {
        let mut cmd = transport.command(&format!("{REMOTE_BIN} rpc"));
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(spawn_error)?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr_pipe = child.stderr.take().ok_or("no stderr")?;
        let stderr = Arc::new(Mutex::new(String::new()));
        let sink = stderr.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr_pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut s = sink.lock().unwrap_or_else(|e| e.into_inner());
                if s.len() > 8 * 1024 {
                    s.clear();
                }
                s.push_str(&line);
                s.push('\n');
            }
        });
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        let hello = tokio::time::timeout(
            CONNECT,
            provision::read_line_capped(&mut reader, &mut buf, MAX_REPLY),
        )
        .await;
        let why = || {
            let s = stderr.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let line = last_line(&s);
            if line.is_empty() {
                "the remote did not answer".to_string()
            } else {
                line
            }
        };
        match hello {
            Ok(Ok(n)) if n > 0 => {}
            Ok(_) => return Err(why()),
            Err(_) => return Err(format!("the remote did not answer in time ({})", why())),
        }
        let hello: Value = serde_json::from_slice(&buf).map_err(|_| {
            format!(
                "the remote answered something else: {}",
                String::from_utf8_lossy(&buf).trim()
            )
        })?;
        if hello.get("rpc").and_then(Value::as_str) != Some("parzi") {
            return Err("the remote is not running parzi rpc".into());
        }
        if let Some(e) = hello.get("error").and_then(Value::as_str) {
            return Err(e.to_string());
        }
        let version = hello
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let waiters: Waiters = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let events: EventSink = Arc::default();
        let reader = tokio::spawn(pump(reader, waiters.clone(), alive.clone(), events.clone()));
        Ok(Self {
            stdin: tokio::sync::Mutex::new(stdin),
            waiters,
            next: AtomicU64::new(1),
            alive,
            events,
            stderr,
            _child: child,
            reader,
            version,
        })
    }

    pub async fn subscribe(&self) -> Result<tokio::sync::mpsc::UnboundedReceiver<Value>, String> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        *self.events.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let mut stdin = self.stdin.lock().await;
        let sent = match stdin.write_all(b"{\"op\":\"subscribe\"}\n").await {
            Ok(()) => stdin.flush().await,
            Err(e) => Err(e),
        };
        sent.map_err(|_| self.dead_reason())?;
        Ok(rx)
    }

    #[must_use]
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub async fn call(&self, op: &str, body: Value, wait: Duration) -> Result<Value, String> {
        if !self.alive() {
            return Err(self.dead_reason());
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut req = if body.is_object() { body } else { json!({}) };
        req["rid"] = json!(id);
        req["op"] = json!(op);
        let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        line.push('\n');
        let (tx, rx) = oneshot::channel();
        self.waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let sent = {
            let mut stdin = self.stdin.lock().await;
            match stdin.write_all(line.as_bytes()).await {
                Ok(()) => stdin.flush().await,
                Err(e) => Err(e),
            }
        };
        if sent.is_err() {
            self.waiters
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            self.alive.store(false, Ordering::Relaxed);
            return Err(self.dead_reason());
        }
        let reply = match tokio::time::timeout(wait, rx).await {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => return Err(self.dead_reason()),
            Err(_) => {
                self.waiters
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                return Err(format!("the remote did not answer `{op}` in time"));
            }
        };
        if reply.get("ok").and_then(Value::as_bool) == Some(false) {
            return Err(reply
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("failed")
                .to_string());
        }
        Ok(reply)
    }

    fn dead_reason(&self) -> String {
        let s = self
            .stderr
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let line = last_line(&s);
        if line.is_empty() {
            "the link to the remote closed".into()
        } else {
            format!("the link to the remote closed ({line})")
        }
    }
}

async fn pump(
    mut reader: BufReader<tokio::process::ChildStdout>,
    waiters: Waiters,
    alive: Arc<AtomicBool>,
    events: EventSink,
) {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match provision::read_line_capped(&mut reader, &mut buf, MAX_REPLY).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(mut v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        if let Some(ev) = v.get_mut("event").map(Value::take) {
            if let Some(tx) = events.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                let _ = tx.send(ev);
            }
            continue;
        }
        let Some(obj) = v.as_object_mut() else {
            continue;
        };
        let id = match obj.get("rid").and_then(Value::as_u64) {
            Some(rid) => {
                obj.remove("rid");
                rid
            }
            None => match obj.get("id").and_then(Value::as_u64) {
                Some(old) => {
                    obj.remove("id");
                    old
                }
                None => continue,
            },
        };
        let tx = waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        if let Some(tx) = tx {
            let _ = tx.send(v);
        }
    }
    alive.store(false, Ordering::Relaxed);
    waiters.lock().unwrap_or_else(|e| e.into_inner()).clear();
    events.lock().unwrap_or_else(|e| e.into_inner()).take();
}
