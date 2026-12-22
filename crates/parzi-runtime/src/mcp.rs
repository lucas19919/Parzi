use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parzi_core::config::McpServerCfg;
use parzi_core::error::{ParziError, Result};
use parzi_core::text::clip;
use parzi_providers::jsonrpc::Peer;
use serde_json::Value;
use tokio::process::Child;

mod conn;
mod servers;

/// The MCP version Parzi offers on both transports.
const PROTOCOL_VERSION: &str = "2025-06-18";
/// The versions a server may answer with. Parzi uses tools, pings, roots and
/// cancellation, which read the same in all of them.
const SUPPORTED: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_PAGES: usize = 100;
/// How long an error waits for the last of a stopped connector's stderr.
const STDERR_WAIT: Duration = Duration::from_millis(300);
const ROOTS_KEPT: usize = 8;

const HANDSHAKE_FLOOR: Duration = Duration::from_secs(10);

/// How long a session waits, all connectors together, for ones it has never
/// listed. The rest finish in the background for the next turn.
pub const COLD_LIST_BUDGET: Duration = Duration::from_secs(2);
/// A remembered list older than this is used, and listed again behind it.
const STALE_AFTER: Duration = Duration::from_secs(30 * 60);
/// A connector that failed to list is not tried again for a session this soon.
const FAIL_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub annotations: Value,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ServerDetails {
    pub title: String,
    pub website: String,
    pub icons: Vec<String>,
    pub tools: Vec<McpTool>,
}

impl McpTool {
    pub fn qualified(&self) -> String {
        format!("{}.{}", self.server, self.name)
    }

    fn from_listing(server: &str, t: &Value) -> Self {
        let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").trim().to_string();
        let hint = |k: &str| {
            t.pointer(&format!("/annotations/{k}"))
                .and_then(Value::as_bool)
                == Some(true)
        };
        let mut title = text(t.get("title"));
        if title.is_empty() {
            title = text(t.pointer("/annotations/title"));
        }
        Self {
            server: server.to_string(),
            name: t.get("name").and_then(Value::as_str).unwrap_or("?").into(),
            title,
            description: text(t.get("description")),
            read_only: hint("readOnlyHint"),
            destructive: hint("destructiveHint"),
            input_schema: t.get("inputSchema").cloned().unwrap_or(Value::Null),
            annotations: t
                .get("annotations")
                .filter(|a| a.is_object())
                .cloned()
                .unwrap_or(Value::Null),
        }
    }
}

/// A connector run as a program, spoken to over its stdin and stdout.
struct Stdio {
    peer: Arc<Peer>,
    child: std::sync::Mutex<Option<Child>>,
    stderr: Arc<std::sync::Mutex<String>>,
    stderr_done: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    broken: AtomicBool,
}

enum Conn {
    Stdio(Box<Stdio>),
    Http {
        conn: Arc<std::sync::Mutex<crate::mcp_http::HttpConn>>,
        next_id: AtomicU64,
    },
}

struct LiveServer {
    conn: Conn,
    info: Value,
    tools: std::sync::Mutex<Option<Vec<McpTool>>>,
    last_used: std::sync::Mutex<Instant>,
    busy: AtomicUsize,
    epoch: u64,
}

/// A call in flight: the idle reaper leaves the connector alone meanwhile.
struct Busy<'a>(&'a LiveServer);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
        self.0.touch();
    }
}

impl LiveServer {
    fn touch(&self) {
        if let Ok(mut t) = self.last_used.lock() {
            *t = Instant::now();
        }
    }

    fn idle_for(&self) -> Duration {
        self.last_used
            .lock()
            .map_or(Duration::ZERO, |t| t.elapsed())
    }

    fn busy(&self) -> Busy<'_> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        Busy(self)
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Arc<LiveServer>>>>;

/// A connector's tool list as last seen, from a listing or from disk.
struct Known {
    key: String,
    tools: Vec<McpTool>,
    saved_ms: u64,
}

pub struct McpManager {
    inner: Arc<Inner>,
}

struct Inner {
    configs: std::sync::RwLock<HashMap<String, McpServerCfg>>,
    slots: tokio::sync::Mutex<HashMap<String, Slot>>,
    idle_kill: Duration,
    epoch: AtomicU64,
    exposed_calls: AtomicU64,
    starts: AtomicU64,
    known: std::sync::Mutex<HashMap<String, Known>>,
    listing: std::sync::Mutex<HashMap<String, Instant>>,
    /// Connectors whose last listing failed: their settings key, when, and why.
    failed: std::sync::Mutex<HashMap<String, (String, Instant, String)>>,
    settled: tokio::sync::watch::Sender<u64>,
    folders: std::sync::Mutex<Vec<String>>,
}

const CHILD_ENV_PASSTHROUGH: &[&str] = &[
    "PATH",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "APPDATA",
    "USERPROFILE",
    "LANG",
    "LC_ALL",
    "PATHEXT",
    "COMSPEC",
    "WINDIR",
    "SYSTEMDRIVE",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "USERNAME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "GOPATH",
    "GOROOT",
    "JAVA_HOME",
    // How this machine reaches the internet. A uvx or npx connector installs
    // itself on first start; behind a company proxy or a TLS-inspecting
    // firewall it fails without these, and the agent only sees a tool that
    // never answers. Unix tools read both spellings of the proxy names.
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "UV_NATIVE_TLS",
    // Where packages come from, and where installers keep their caches and
    // settings, so a company mirror is used and nothing installs twice.
    "NPM_CONFIG_REGISTRY",
    "npm_config_registry",
    "UV_INDEX_URL",
    "UV_DEFAULT_INDEX",
    "UV_EXTRA_INDEX_URL",
    "PIP_INDEX_URL",
    "UV_CACHE_DIR",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
];

pub(crate) fn child_env(extra: &HashMap<String, String>) -> HashMap<String, String> {
    let parent: HashMap<String, String> = std::env::vars().collect();
    child_env_from(&parent, extra)
}

fn child_env_from(
    parent: &HashMap<String, String>,
    extra: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for k in CHILD_ENV_PASSTHROUGH {
        let hit = parent
            .get(*k)
            .map(|v| ((*k).to_string(), v.clone()))
            .or_else(|| {
                if !cfg!(windows) {
                    return None;
                }
                parent
                    .iter()
                    .find(|(pk, _)| pk.eq_ignore_ascii_case(k))
                    .map(|(pk, v)| (pk.clone(), v.clone()))
            });
        if let Some((name, v)) = hit {
            if !v.is_empty() {
                out.insert(name, v);
            }
        }
    }
    for (k, v) in extra {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// An error that names the connector it came from.
fn conn_err(name: &str, msg: impl Into<String>) -> ParziError {
    ParziError::Tool(name.into(), msg.into())
}

/// `msg`, then the last thing the connector said on stderr: its last line on
/// the same line, a few before it below.
fn with_tail(msg: &str, tail: &str) -> String {
    let lines: Vec<&str> = tail
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let Some(last) = lines.last() else {
        return msg.to_string();
    };
    let recent = lines[lines.len().saturating_sub(8)..].join("\n");
    format!("{msg}: {}\n{}", clip(last.trim(), 300), clip(&recent, 1500))
}

fn file_uri(path: &str) -> String {
    let p = path.replace('\\', "/");
    let p = if p.starts_with('/') {
        p
    } else {
        format!("/{p}")
    };
    let mut out = String::from("file://");
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl McpManager {
    /// A few lines for an agent's instructions on which connectors work
    /// right now, from what is already known: a weaker model that cannot
    /// see a connector's tools would otherwise rebuild them by hand or
    /// guess. None when no connector is on. Never starts a connector.
    #[must_use]
    pub fn status_note(&self) -> Option<String> {
        let configs: Vec<(String, McpServerCfg)> = {
            let c = self.inner.configs.read().ok()?;
            let mut v: Vec<_> = c
                .iter()
                .filter(|(_, cfg)| cfg.enabled)
                .map(|(n, cfg)| (n.clone(), cfg.clone()))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        if configs.is_empty() {
            return None;
        }
        let failed = self
            .inner
            .failed
            .lock()
            .ok()
            .map(|f| f.clone())
            .unwrap_or_default();
        let mut ready = vec![];
        let mut trouble = vec![];
        for (name, cfg) in &configs {
            let key = crate::mcp_cache::key(name, cfg);
            if let Some((_, _, why)) = failed.get(name).filter(|(k, _, _)| *k == key) {
                let why = why.lines().next().unwrap_or_default().trim();
                trouble.push(format!(
                    "- {name} is not working: {}",
                    parzi_core::text::clip(why, 160)
                ));
                continue;
            }
            match self.inner.cached(name, cfg) {
                Some((tools, _)) => {
                    let n = tools
                        .iter()
                        .filter(|t| cfg.is_tool_exposed(&t.name))
                        .count();
                    if n > 0 {
                        ready.push(format!("{name} ({n} tools)"));
                    }
                }
                None => trouble.push(format!(
                    "- {name} is still starting; its tools may appear on a later turn"
                )),
            }
        }
        let mut out = String::from(
            "# Connectors\n\nTools from the person's connectors come through the parzi server, named <connector>__<tool>.",
        );
        if !ready.is_empty() {
            out.push_str(&format!("\nWorking: {}.", ready.join(", ")));
        }
        if !trouble.is_empty() {
            out.push('\n');
            out.push_str(&trouble.join("\n"));
            out.push_str("\nWhen a task needs one that is not working, say so plainly so the person can fix it in Settings, Connectors. Do not rebuild what it does by hand.");
        }
        Some(out)
    }

    pub fn new(configs: HashMap<String, McpServerCfg>, idle_kill_secs: u64) -> Self {
        Self {
            inner: Arc::new(Inner {
                configs: std::sync::RwLock::new(configs),
                slots: tokio::sync::Mutex::new(HashMap::new()),
                idle_kill: Duration::from_secs(idle_kill_secs.max(10)),
                epoch: AtomicU64::new(0),
                exposed_calls: AtomicU64::new(0),
                starts: AtomicU64::new(0),
                known: std::sync::Mutex::default(),
                listing: std::sync::Mutex::default(),
                failed: std::sync::Mutex::default(),
                settled: tokio::sync::watch::channel(0).0,
                folders: std::sync::Mutex::default(),
            }),
        }
    }

    pub fn exposed_tools_calls(&self) -> u64 {
        self.inner.exposed_calls.load(Ordering::Relaxed)
    }

    /// How many times a connector was started or connected to.
    pub fn live_starts(&self) -> u64 {
        self.inner.starts.load(Ordering::Relaxed)
    }

    /// A folder a session works in: what a connector's `roots/list` answers.
    pub fn note_folder(&self, folder: &str) {
        let folder = folder.trim();
        if folder.is_empty() {
            return;
        }
        let scratch = parzi_core::paths::parzi_dir()
            .map(|d| d.join("scratch"))
            .ok();
        if scratch.is_some_and(|s| std::path::Path::new(folder).starts_with(s)) {
            return;
        }
        if let Ok(mut f) = self.inner.folders.lock() {
            f.retain(|x| x != folder);
            f.insert(0, folder.to_string());
            f.truncate(ROOTS_KEPT);
        }
    }

    pub(crate) async fn set_configs(&self, configs: HashMap<String, McpServerCfg>) {
        let dead: Vec<String> = {
            let old = self
                .inner
                .configs
                .read()
                .map(|c| c.clone())
                .unwrap_or_default();
            let slots = self.inner.slots.lock().await;
            slots
                .keys()
                .filter(|k| match (configs.get(*k), old.get(*k)) {
                    (Some(c), Some(o)) => {
                        !c.enabled || crate::mcp_cache::key(k, c) != crate::mcp_cache::key(k, o)
                    }
                    (Some(c), None) => !c.enabled,
                    (None, _) => true,
                })
                .cloned()
                .collect()
        };
        for k in dead {
            self.stop(&k).await;
        }
        if let Ok(mut w) = self.inner.configs.write() {
            *w = configs;
        }
    }

    pub fn is_tool_exposed(&self, server: &str, tool: &str) -> bool {
        self.inner.is_tool_exposed(server, tool)
    }

    pub fn tool_mode(&self, server: &str, tool: &str) -> Option<String> {
        self.inner.config_for(server)?.tool_mode(tool)
    }

    pub async fn exposed_tools(&self, name: &str) -> Result<Vec<McpTool>> {
        self.inner.exposed_calls.fetch_add(1, Ordering::Relaxed);
        let all = self.inner.list_tools(name, false).await?;
        Ok(all
            .into_iter()
            .filter(|t| self.is_tool_exposed(name, &t.name))
            .collect())
    }

    /// Every enabled connector's tools for a session, from what was listed
    /// before. A connector never listed gets a short try, at most `budget`
    /// for all of them together, and lists on in the background otherwise;
    /// an old list is used while a new one is fetched behind it.
    pub async fn session_tools(&self, budget: Duration) -> Vec<McpTool> {
        let mut configs: Vec<(String, McpServerCfg)> = self
            .inner
            .configs
            .read()
            .map(|c| {
                c.iter()
                    .filter(|(_, c)| c.enabled)
                    .map(|(k, c)| (k.clone(), c.clone()))
                    .collect()
            })
            .unwrap_or_default();
        configs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = vec![];
        let mut cold = vec![];
        for (name, cfg) in &configs {
            match self.inner.cached(name, cfg) {
                Some((tools, stale)) => {
                    if stale {
                        Inner::start_listing(&self.inner, name);
                    }
                    out.extend(tools);
                }
                None => {
                    if Inner::start_listing(&self.inner, name) {
                        cold.push(name.clone());
                    }
                }
            }
        }
        if !cold.is_empty() {
            self.inner.wait_listed(&cold, budget).await;
            for (name, cfg) in configs.iter().filter(|(n, _)| cold.contains(n)) {
                if let Some((tools, _)) = self.inner.cached(name, cfg) {
                    out.extend(tools);
                }
            }
        }
        out.retain(|t| self.is_tool_exposed(&t.server, &t.name));
        out
    }

    pub async fn details(&self, name: &str) -> Result<ServerDetails> {
        let tools = self.inner.list_tools(name, false).await?;
        let info = self.inner.live(name).await?.info.clone();
        let text = |k: &str| {
            info.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let icons = info
            .get("icons")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|i| i.get("src").and_then(Value::as_str))
            .filter(|s| s.starts_with("https://") || s.starts_with("data:image/"))
            .map(str::to_string)
            .collect();
        Ok(ServerDetails {
            title: if text("title").is_empty() {
                text("name")
            } else {
                text("title")
            },
            website: text("websiteUrl"),
            icons,
            tools,
        })
    }

    pub async fn call_tool(&self, server: &str, tool: &str, args: Value) -> (bool, String) {
        match self.call_raw(server, tool, args).await {
            Ok(res) => {
                let (ok, blocks) = crate::mcp_relay::relay_result(&res);
                let text = crate::mcp_relay::text_of(&blocks);
                if ok {
                    (true, text)
                } else {
                    (false, conn_err(server, text).to_string())
                }
            }
            Err(e) => (false, e.to_string()),
        }
    }

    /// A `tools/call` as the connector answered it, `isError` and all; `Err`
    /// when the connector could not be reached or broke the protocol.
    pub async fn call_raw(&self, server: &str, tool: &str, args: Value) -> Result<Value> {
        if !self.is_tool_exposed(server, tool) {
            return Err(conn_err(
                server,
                format!("`{tool}` is switched off for this connector"),
            ));
        }
        self.inner.call(server, tool, args).await
    }

    pub async fn stop(&self, name: &str) {
        let slot = self.inner.slots.lock().await.get(name).cloned();
        if let Some(slot) = slot {
            let mut guard = slot.lock().await;
            Inner::drop_live(&mut guard).await;
        }
    }

    pub async fn shutdown(&self) {
        let slots: Vec<Slot> = {
            let mut reg = self.inner.slots.lock().await;
            reg.drain().map(|(_, s)| s).collect()
        };
        for slot in slots {
            let mut guard = slot.lock().await;
            Inner::drop_live(&mut guard).await;
        }
    }
}

#[cfg(test)]
mod tests;
