//! The connectors behind the manager: starting them, keeping their tool
//! lists, reaping idle ones, and calling their tools.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parzi_core::config::McpServerCfg;
use parzi_core::error::Result;
use parzi_providers::jsonrpc::Peer;
use serde_json::{json, Value};
use tokio::process::{Child, Command};

use super::conn::{handshake, serve_incoming};
use super::{
    child_env, conn_err, file_uri, Conn, Inner, Known, LiveServer, McpTool, Slot, Stdio,
    FAIL_BACKOFF, HANDSHAKE_FLOOR, MAX_PAGES, STALE_AFTER,
};

fn age(saved_ms: u64) -> Duration {
    Duration::from_millis(parzi_core::now_ms().saturating_sub(saved_ms))
}

impl Inner {
    pub(super) fn config_for(&self, name: &str) -> Option<McpServerCfg> {
        self.configs.read().ok()?.get(name).cloned()
    }

    pub(super) fn is_tool_exposed(&self, server: &str, tool: &str) -> bool {
        self.config_for(server)
            .is_some_and(|c| c.is_tool_exposed(tool))
    }

    pub(super) fn roots(&self) -> Vec<Value> {
        self.folders
            .lock()
            .map(|f| {
                f.iter()
                    .map(|p| {
                        let name = std::path::Path::new(p)
                            .file_name()
                            .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
                        json!({"uri": file_uri(p), "name": name})
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn slot_for(&self, name: &str) -> Slot {
        self.slots
            .lock()
            .await
            .entry(name.to_string())
            .or_default()
            .clone()
    }

    /// What `name` offered when last listed, and whether that is old.
    pub(super) fn cached(&self, name: &str, cfg: &McpServerCfg) -> Option<(Vec<McpTool>, bool)> {
        let key = crate::mcp_cache::key(name, cfg);
        if let Ok(known) = self.known.lock() {
            if let Some(k) = known.get(name).filter(|k| k.key == key) {
                return Some((k.tools.clone(), age(k.saved_ms) > STALE_AFTER));
            }
        }
        let saved = crate::mcp_cache::load(name, cfg)?;
        let stale = age(saved.saved_ms) > STALE_AFTER;
        if let Ok(mut known) = self.known.lock() {
            known.insert(
                name.to_string(),
                Known {
                    key,
                    tools: saved.tools.clone(),
                    saved_ms: saved.saved_ms,
                },
            );
        }
        Some((saved.tools, stale))
    }

    pub(super) fn remember(&self, name: &str, tools: &[McpTool]) {
        let Some(cfg) = self.config_for(name) else {
            return;
        };
        let key = crate::mcp_cache::key(name, &cfg);
        let saved_ms = crate::mcp_cache::save(name, &cfg, tools)
            .map_or_else(parzi_core::now_ms, |s| s.saved_ms);
        if let Ok(mut known) = self.known.lock() {
            known.insert(
                name.to_string(),
                Known {
                    key,
                    tools: tools.to_vec(),
                    saved_ms,
                },
            );
        }
        if let Ok(mut f) = self.failed.lock() {
            f.remove(name);
        }
    }

    /// Lists `name` in the background unless that is under way already.
    /// False when it failed a moment ago and is left alone for now.
    pub(super) fn start_listing(me: &Arc<Self>, name: &str) -> bool {
        let Some(cfg) = me.config_for(name).filter(|c| c.enabled) else {
            return false;
        };
        let key = crate::mcp_cache::key(name, &cfg);
        let backing_off = me.failed.lock().is_ok_and(|f| {
            f.get(name)
                .is_some_and(|(k, at, _)| *k == key && at.elapsed() < FAIL_BACKOFF)
        });
        if backing_off {
            return false;
        }
        {
            let Ok(mut l) = me.listing.lock() else {
                return false;
            };
            if l.contains_key(name) {
                return true;
            }
            l.insert(name.to_string(), Instant::now());
        }
        let (me, name) = (me.clone(), name.to_string());
        tokio::spawn(async move {
            let ran = me.is_running(&name).await;
            let res = me.list_tools(&name, true).await;
            if !ran {
                me.stop_unused(&name).await;
            }
            if let Ok(mut l) = me.listing.lock() {
                l.remove(&name);
            }
            if let Err(e) = res {
                tracing::info!(server = %name, "connector did not list its tools: {e}");
                if let Ok(mut f) = me.failed.lock() {
                    f.insert(name, (key, Instant::now(), e.to_string()));
                }
            }
            me.settled.send_modify(|n| *n = n.wrapping_add(1));
        });
        true
    }

    async fn is_running(&self, name: &str) -> bool {
        let slot = self.slot_for(name).await;
        let guard = slot.lock().await;
        guard.as_ref().is_some_and(|sv| !sv.conn.dead())
    }

    /// Stops a connector that was started only to list its tools, unless
    /// something picked it up meanwhile (then the idle reaper has it).
    async fn stop_unused(&self, name: &str) {
        let slot = self.slot_for(name).await;
        let mut guard = slot.lock().await;
        let unused = guard
            .as_ref()
            .is_some_and(|sv| Arc::strong_count(sv) == 1 && !sv.called.load(Ordering::SeqCst));
        if unused {
            Self::drop_live(&mut guard).await;
            tracing::debug!(server = %name, "mcp: listed, and stopped again");
        }
    }

    /// Waits for the listings of `names`, each at most `budget` from when it
    /// started, and never longer than `budget` from now.
    pub(super) async fn wait_listed(&self, names: &[String], budget: Duration) {
        let mut settled = self.settled.subscribe();
        let latest = Instant::now() + budget;
        loop {
            let due = self.listing.lock().ok().and_then(|l| {
                names
                    .iter()
                    .filter_map(|n| l.get(n))
                    .map(|started| *started + budget)
                    .max()
            });
            let Some(due) = due.map(|d| d.min(latest)) else {
                return;
            };
            if Instant::now() >= due {
                return;
            }
            let until = tokio::time::Instant::from_std(due);
            if tokio::time::timeout_at(until, settled.changed())
                .await
                .is_err()
            {
                return;
            }
        }
    }

    /// The live connection to `name`, started or reconnected if need be.
    /// Only starting holds the connector's slot; calls to a live one overlap.
    pub(super) async fn live(self: &Arc<Self>, name: &str) -> Result<Arc<LiveServer>> {
        let slot = self.slot_for(name).await;
        let mut guard = slot.lock().await;
        if let Some(sv) = guard.as_ref() {
            if !sv.conn.dead() {
                sv.touch();
                return Ok(sv.clone());
            }
            Self::drop_live(&mut guard).await;
        }
        let sv = Arc::new(self.connect(name).await?);
        *guard = Some(sv.clone());
        Self::spawn_reaper(name.to_string(), slot.clone(), self.idle_kill, sv.epoch);
        Ok(sv)
    }

    async fn connect(self: &Arc<Self>, name: &str) -> Result<LiveServer> {
        let cfg = self
            .config_for(name)
            .ok_or_else(|| conn_err(name, "no such connector"))?;
        if !cfg.enabled {
            return Err(conn_err(name, "the connector is switched off"));
        }
        self.starts.fetch_add(1, Ordering::Relaxed);
        let epoch = self.epoch.fetch_add(1, Ordering::Relaxed) + 1;
        let timeout = Duration::from_millis(cfg.timeout_ms.max(1_000));
        let wait = timeout.max(HANDSHAKE_FLOOR);
        let conn = if cfg.url.trim().is_empty() {
            self.spawn_stdio(name, &cfg)?
        } else {
            Conn::Http {
                conn: Arc::new(std::sync::Mutex::new(crate::mcp_http::HttpConn::new(
                    name, &cfg,
                ))),
                next_id: AtomicU64::new(0),
            }
        };
        let info = match handshake(&conn, name, wait).await {
            Ok(info) => info,
            Err(e) => {
                conn.shut().await;
                return Err(e);
            }
        };
        Ok(LiveServer {
            conn,
            info,
            tools: std::sync::Mutex::new(None),
            last_used: std::sync::Mutex::new(Instant::now()),
            busy: AtomicUsize::new(0),
            called: AtomicBool::new(false),
            epoch,
        })
    }

    fn spawn_stdio(self: &Arc<Self>, name: &str, cfg: &McpServerCfg) -> Result<Conn> {
        let program = parzi_providers::process::which(&cfg.command).ok_or_else(|| {
            conn_err(
                name,
                format!("`{}` isn't installed on this computer", cfg.command),
            )
        })?;
        let mut cmd = Command::new(program);
        cmd.args(&cfg.args)
            .env_clear()
            .envs(child_env(&cfg.env))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
        let mut child: Child = cmd
            .spawn()
            .map_err(|e| conn_err(name, format!("could not start `{}`: {e}", cfg.command)))?;
        parzi_providers::process::adopt(&child);
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(conn_err(name, "its pipes did not open"));
        };
        let (stderr, done) = match child.stderr.take() {
            Some(pipe) => parzi_providers::process::keep_tail(pipe),
            None => (Arc::default(), tokio::spawn(async {})),
        };
        let (peer, incoming) = Peer::start(name.to_string(), stdout, stdin);
        tokio::spawn(serve_incoming(
            Arc::downgrade(self),
            name.to_string(),
            peer.clone(),
            incoming,
        ));
        Ok(Conn::Stdio(Box::new(Stdio {
            peer,
            child: std::sync::Mutex::new(Some(child)),
            stderr,
            stderr_done: std::sync::Mutex::new(Some(done)),
            broken: AtomicBool::new(false),
        })))
    }

    fn spawn_reaper(name: String, slot: Slot, idle: Duration, epoch: u64) {
        let tick = std::cmp::max(idle / 2, Duration::from_secs(1));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                let mut guard = slot.lock().await;
                match guard.as_ref() {
                    Some(sv) if sv.epoch == epoch => {
                        let gone = sv.conn.dead();
                        let idle_now = sv.busy.load(Ordering::SeqCst) == 0 && sv.idle_for() >= idle;
                        if gone || idle_now {
                            Self::drop_live(&mut guard).await;
                            tracing::debug!(server = %name, "mcp: reaped idle server");
                            return;
                        }
                    }
                    _ => return,
                }
            }
        });
    }

    pub(super) async fn drop_live(guard: &mut Option<Arc<LiveServer>>) {
        if let Some(sv) = guard.take() {
            sv.conn.shut().await;
        }
    }

    fn timeout_for(&self, name: &str) -> Duration {
        Duration::from_millis(
            self.config_for(name)
                .map_or(30_000, |c| c.timeout_ms)
                .max(1_000),
        )
    }

    /// The connector's tools, every page of them; `fresh` asks again even
    /// when this connection listed them already.
    pub(super) async fn list_tools(
        self: &Arc<Self>,
        name: &str,
        fresh: bool,
    ) -> Result<Vec<McpTool>> {
        let sv = self.live(name).await?;
        if !fresh {
            if let Some(t) = sv.tools.lock().ok().and_then(|t| t.clone()) {
                return Ok(t);
            }
        }
        let _busy = sv.busy();
        let timeout = self.timeout_for(name);
        let mut out: Vec<McpTool> = vec![];
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        for _ in 0..MAX_PAGES {
            let params = cursor
                .as_ref()
                .map_or_else(|| json!({}), |c| json!({"cursor": c}));
            let page = sv
                .conn
                .request(name, "tools/list", params, timeout)
                .await?
                .map_err(|m| conn_err(name, m))?;
            out.extend(
                page.get("tools")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|t| McpTool::from_listing(name, t)),
            );
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(c) if !c.is_empty() && seen.insert(c.to_string()) => {
                    cursor = Some(c.to_string());
                }
                _ => break,
            }
        }
        if let Ok(mut t) = sv.tools.lock() {
            *t = Some(out.clone());
        }
        self.remember(name, &out);
        Ok(out)
    }

    pub(super) async fn call(
        self: &Arc<Self>,
        server: &str,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        let sv = self.live(server).await?;
        sv.called.store(true, Ordering::SeqCst);
        let _busy = sv.busy();
        let params = json!({"name": tool, "arguments": args});
        sv.conn
            .request(server, "tools/call", params, self.timeout_for(server))
            .await?
            .map_err(|m| conn_err(server, m))
    }
}
