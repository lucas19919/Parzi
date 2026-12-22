//! Talking to one connector: requests over stdio or HTTP, the MCP
//! handshake, and what a stdio connector asks of Parzi.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use parzi_core::error::Result;
use parzi_core::text::clip;
use parzi_providers::jsonrpc::{Incoming, Peer, RpcError};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{conn_err, with_tail, Conn, Inner, Stdio, PROTOCOL_VERSION, STDERR_WAIT, SUPPORTED};

impl Stdio {
    fn dead(&self) -> bool {
        self.peer.is_closed() || self.broken.load(Ordering::SeqCst)
    }

    /// The end of what the program wrote to stderr, once it has had a moment
    /// to finish writing.
    async fn tail(&self) -> String {
        let done = self.stderr_done.lock().ok().and_then(|mut d| d.take());
        if let Some(done) = done {
            let _ = tokio::time::timeout(STDERR_WAIT, done).await;
        }
        self.stderr.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

async fn http_send(
    conn: Arc<std::sync::Mutex<crate::mcp_http::HttpConn>>,
    name: &str,
    msg: Value,
    timeout: Duration,
) -> Result<Option<Value>> {
    let name = name.to_string();
    let out = tokio::task::spawn_blocking(move || {
        let mut c = conn
            .lock()
            .map_err(|_| crate::mcp_http::HttpError::Other("connection poisoned".into()))?;
        c.send(&msg, timeout)
    })
    .await
    .map_err(|e| conn_err(&name, e.to_string()))?;
    out.map_err(|e| match e {
        crate::mcp_http::HttpError::SignIn(challenge) => {
            crate::mcp_http::remember_challenge(&name, challenge);
            conn_err(
                &name,
                format!(
                    "{}: sign in to {name} in Settings › Connections",
                    crate::mcp_http::SIGN_IN
                ),
            )
        }
        crate::mcp_http::HttpError::Other(e) => conn_err(&name, e),
    })
}

impl Conn {
    pub(super) fn dead(&self) -> bool {
        match self {
            Self::Stdio(s) => s.dead(),
            Self::Http { .. } => false,
        }
    }

    /// One request. `Ok(Err(..))` is the connector refusing it; `Err` is the
    /// connector unreachable, stopped or too slow.
    pub(super) async fn request(
        &self,
        name: &str,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<std::result::Result<Value, String>> {
        match self {
            Self::Stdio(s) => {
                let id = s.peer.fresh_id();
                match tokio::time::timeout(timeout, s.peer.request_as(id, method, params)).await {
                    Ok(Ok(v)) => Ok(Ok(v)),
                    Ok(Err(e)) if e.code == RpcError::CLOSED => {
                        s.broken.store(true, Ordering::SeqCst);
                        let tail = s.tail().await;
                        Err(conn_err(
                            name,
                            with_tail(&format!("{method}: it stopped before it answered"), &tail),
                        ))
                    }
                    Ok(Err(e)) => Ok(Err(format!("server error {}: {e}", e.code))),
                    Err(_) => {
                        // The server keeps running; it is told to drop the work.
                        if method != "initialize" {
                            let note = json!({"requestId": id, "reason": "Parzi stopped waiting"});
                            if s.peer
                                .notify("notifications/cancelled", note)
                                .await
                                .is_err()
                            {
                                s.broken.store(true, Ordering::SeqCst);
                            }
                        }
                        Err(conn_err(
                            name,
                            format!("{method} timed out after {}s", timeout.as_secs().max(1)),
                        ))
                    }
                }
            }
            Self::Http { conn, next_id } => {
                let id = next_id.fetch_add(1, Ordering::Relaxed) + 1;
                let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
                let reply = http_send(conn.clone(), name, msg, timeout)
                    .await?
                    .unwrap_or(Value::Null);
                Ok(match reply.get("error") {
                    Some(err) => Err(format!("server error: {err}")),
                    None => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
                })
            }
        }
    }

    pub(super) async fn notify(&self, name: &str, method: &str, timeout: Duration) -> Result<()> {
        match self {
            Self::Stdio(s) => s.peer.notify(method, Value::Null).await.map_err(|e| {
                s.broken.store(true, Ordering::SeqCst);
                conn_err(name, e.to_string())
            }),
            Self::Http { conn, .. } => {
                let note = json!({"jsonrpc": "2.0", "method": method});
                http_send(conn.clone(), name, note, timeout)
                    .await
                    .map(|_| ())
            }
        }
    }

    pub(super) async fn shut(&self) {
        let Self::Stdio(s) = self else {
            return;
        };
        let child = s.child.lock().ok().and_then(|mut c| c.take());
        if let Some(mut child) = child {
            if let Some(pid) = child.id() {
                let _ =
                    tokio::task::spawn_blocking(move || parzi_providers::process::kill_tree(pid))
                        .await;
            }
            let _ = child.kill().await;
        }
    }
}

/// `initialize`, then `notifications/initialized`; the server's own info.
pub(super) async fn handshake(conn: &Conn, name: &str, timeout: Duration) -> Result<Value> {
    let capabilities = match conn {
        Conn::Stdio(_) => json!({"roots": {"listChanged": false}}),
        Conn::Http { .. } => json!({}),
    };
    let init = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": capabilities,
        "clientInfo": {"name": "parzi", "version": env!("CARGO_PKG_VERSION")},
    });
    let res = conn
        .request(name, "initialize", init, timeout)
        .await?
        .map_err(|m| conn_err(name, m))?;
    let version = res
        .get("protocolVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| conn_err(name, "initialize answered without protocolVersion"))?;
    if !SUPPORTED.contains(&version) {
        return Err(conn_err(
            name,
            format!(
                "it speaks MCP {version}, which Parzi does not (Parzi speaks {})",
                SUPPORTED.join(", ")
            ),
        ));
    }
    if version != PROTOCOL_VERSION {
        tracing::debug!(server = name, version, "mcp: server answered {version}");
    }
    if let Conn::Http { conn: h, .. } = conn {
        if let Ok(mut c) = h.lock() {
            c.set_protocol(version);
        }
    }
    conn.notify(name, "notifications/initialized", timeout)
        .await?;
    Ok(res.get("serverInfo").cloned().unwrap_or(Value::Null))
}

/// What a stdio connector asks or tells Parzi on its own.
pub(super) async fn serve_incoming(
    inner: Weak<Inner>,
    name: String,
    peer: Arc<Peer>,
    mut incoming: UnboundedReceiver<Incoming>,
) {
    while let Some(msg) = incoming.recv().await {
        match msg {
            Incoming::Request { id, method, .. } => {
                let answered = match method.as_str() {
                    "ping" => peer.respond(id, json!({})).await,
                    "roots/list" => {
                        let roots = inner.upgrade().map(|i| i.roots()).unwrap_or_default();
                        if roots.is_empty() {
                            peer.respond_error(id, -32601, "no session folder is open")
                                .await
                        } else {
                            peer.respond(id, json!({"roots": roots})).await
                        }
                    }
                    other => {
                        tracing::debug!(server = %name, method = other, "connector asked for something Parzi does not offer");
                        peer.respond_error(id, -32601, &format!("Parzi does not offer {other}"))
                            .await
                    }
                };
                if answered.is_err() {
                    break;
                }
            }
            Incoming::Notification { method, params } => match method.as_str() {
                "notifications/tools/list_changed" => {
                    tracing::info!(server = %name, "connector changed its tools; listing again");
                    if let Some(i) = inner.upgrade() {
                        Inner::start_listing(&i, &name);
                    }
                }
                "notifications/message" => {
                    tracing::debug!(server = %name, "connector log: {}", clip(&params.to_string(), 500));
                }
                other => tracing::trace!(server = %name, method = other, "connector notification"),
            },
            Incoming::Raw(line) => {
                tracing::debug!(server = %name, "connector wrote a line that is not JSON: {}", clip(&line, 200));
            }
        }
    }
}
