use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use parzi_core::config::Billing;

use crate::billing::{self, AgentEnv};
use crate::jsonrpc::{Incoming, Peer, RpcError};
use crate::process::{self, Proc, STOP_GRACE};
use crate::setup;
use crate::types::{
    or_cancel, sleep_until, tail, ErrorClass, EventTx, ModelInfo, PermissionDecision,
    PermissionGate, PermissionRequest, Provider, ProviderError, ProviderEvent, ProviderStatus,
    State, TurnEnd, TurnSpec, UsageWindow, INSTALL_HINT, LOGIN_HINT,
};

const AUTH_REQUIRED: i64 = -32000;
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);
const WARM_FOR: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy)]
pub struct Agent {
    id: &'static str,
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    env: fn() -> Vec<(String, String)>,
    locate: fn() -> Option<PathBuf>,
    error_log: fn() -> Option<PathBuf>,
    gated: bool,
    slow_start: bool,
    compacts: bool,
    sign_in: Option<&'static str>,
    probe: Probe,
}

#[derive(Clone, Copy)]
enum Probe {
    OpencodeModels,
    GrokModels,
    CursorStatus,
    GeminiSettings,
    ListedBySession,
}

fn no_env() -> Vec<(String, String)> {
    vec![]
}

fn default_efforts() -> Vec<String> {
    ["low", "medium", "high", "xhigh", "max"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn opencode_env() -> Vec<(String, String)> {
    vec![
        (
            "OPENCODE_PERMISSION".into(),
            r#"{"edit":"ask","bash":"ask","webfetch":"ask","external_directory":"ask"}"#.into(),
        ),
        ("OPENCODE_DISABLE_PROJECT_CONFIG".into(), "1".into()),
    ]
}

fn antigravity_env() -> Vec<(String, String)> {
    let Some(tmp) = process::private_temp("antigravity") else {
        return vec![];
    };
    let tmp = tmp.display().to_string();
    vec![("TEMP".into(), tmp.clone()), ("TMP".into(), tmp)]
}

fn nowhere() -> Option<PathBuf> {
    None
}

fn opencode_log() -> Option<PathBuf> {
    Some(billing::opencode_data()?.join("log").join("opencode.log"))
}

pub fn agent(id: &str) -> Option<Agent> {
    Some(match id {
        "opencode" => Agent {
            id: "opencode",
            name: "OpenCode",
            program: "opencode",
            args: &["acp"],
            env: opencode_env,
            locate: nowhere,
            error_log: opencode_log,
            gated: true,
            slow_start: false,
            compacts: true,
            sign_in: None,
            probe: Probe::OpencodeModels,
        },
        "grok" => Agent {
            id: "grok",
            name: "Grok",
            program: "grok",
            args: &["--permission-mode", "default", "agent", "stdio"],
            env: no_env,
            locate: nowhere,
            error_log: nowhere,
            gated: false,
            slow_start: false,
            compacts: true,
            sign_in: None,
            probe: Probe::GrokModels,
        },
        "antigravity" => Agent {
            id: "antigravity",
            name: "Antigravity",
            program: "agy_acp_server",
            args: &[],
            env: antigravity_env,
            locate: setup::antigravity_program,
            error_log: nowhere,
            gated: false,
            slow_start: true,
            compacts: false,
            sign_in: Some("oauth-personal"),
            probe: Probe::GeminiSettings,
        },
        "cursor" => Agent {
            id: "cursor",
            name: "Cursor",
            program: "cursor-agent",
            args: &["acp"],
            env: no_env,
            locate: nowhere,
            error_log: nowhere,
            gated: false,
            slow_start: false,
            compacts: false,
            sign_in: None,
            probe: Probe::CursorStatus,
        },
        _ => return None,
    })
}

fn custom_agent(label: &str, args: &[String]) -> Agent {
    let label = {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            "ACP"
        } else {
            trimmed
        }
    };
    let key = format!("{label}\n{}", args.join("\n"));
    static CACHE: OnceLock<Mutex<HashMap<String, Agent>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(agent) = cache.get(&key) {
        return *agent;
    }
    let name: &'static str = Box::leak(label.to_string().into_boxed_str());
    let leaked: Vec<&'static str> = args
        .iter()
        .map(|a| &*Box::leak(a.clone().into_boxed_str()))
        .collect();
    let args: &'static [&'static str] = Box::leak(leaked.into_boxed_slice());
    let agent = Agent {
        id: "acp",
        name,
        program: "",
        args,
        env: no_env,
        locate: nowhere,
        error_log: nowhere,
        gated: true,
        slow_start: false,
        compacts: false,
        sign_in: None,
        probe: Probe::ListedBySession,
    };
    cache.insert(key, agent);
    agent
}

pub struct Acp {
    agent: Agent,
    binary: String,
    billing: Billing,
}

impl Acp {
    pub fn new(agent: Agent, binary: &str, billing: Billing) -> Self {
        Self {
            agent,
            binary: binary.to_string(),
            billing,
        }
    }

    pub fn custom(binary: &str, args: &[String], label: &str) -> Self {
        // Parzi cannot know what a command of the user's own bills, so it is left alone.
        Self::new(custom_agent(label, args), binary, Billing::ApiKey)
    }

    fn program(&self) -> Option<PathBuf> {
        if !self.binary.trim().is_empty() {
            return process::resolve(&self.binary);
        }
        process::resolve(self.agent.program).or_else(self.agent.locate)
    }

    fn not_installed(&self) -> ProviderError {
        ProviderError::process(format!(
            "{} is not installed. {INSTALL_HINT}",
            self.agent.name
        ))
    }

    async fn open(&self, program: &Path, cwd: &Path) -> Result<Conn, ProviderError> {
        let args: Vec<String> = self.agent.args.iter().map(|a| (*a).to_string()).collect();
        let mut env = billing::agent_env(self.agent.id, self.billing);
        env.set.extend((self.agent.env)());
        let mut proc = Proc::spawn(program, &args, cwd, &env).map_err(|e| {
            ProviderError::process(process::start_error(self.agent.name, program, &e))
        })?;
        let (Some(stdin), Some(stdout)) = (proc.child.stdin.take(), proc.child.stdout.take())
        else {
            proc.kill().await;
            return Err(ProviderError::process(format!(
                "{} started without stdio",
                self.agent.name
            )));
        };
        let (peer, incoming) = Peer::start(self.agent.name, stdout, stdin);
        let wait = Duration::from_secs(if self.agent.slow_start { 240 } else { 60 });
        let init = peer
            .request_within(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                    "clientInfo": {"name": "parzi", "title": "Parzi", "version": env!("CARGO_PKG_VERSION")},
                }),
                wait,
            )
            .await;
        match init {
            Ok(init) => Ok(Conn {
                proc,
                peer,
                incoming,
                init,
            }),
            Err(e) => {
                let err = ProviderError::process(format!(
                    "{} did not start: {e} {}",
                    self.agent.name,
                    tail(&proc.stderr(), 400)
                ));
                proc.kill().await;
                Err(err)
            }
        }
    }

    async fn connect(&self, program: &Path, cwd: &Path) -> Result<Conn, ProviderError> {
        if self.agent.slow_start {
            if let Some(conn) = take_warm(program) {
                return Ok(conn);
            }
        }
        self.open(program, cwd).await
    }

    async fn release(&self, program: PathBuf, mut conn: Conn, reusable: bool) {
        if reusable && self.agent.slow_start {
            park(program, conn);
        } else {
            conn.proc.kill().await;
        }
    }

    pub async fn sign_in(&self, started: impl FnOnce() + Send) -> Result<(), ProviderError> {
        let name = self.agent.name;
        let method = self.agent.sign_in.ok_or_else(|| {
            ProviderError::new(
                ErrorClass::BadRequest,
                format!("{name} signs in with its own command"),
            )
        })?;
        let program = self.program().ok_or_else(|| self.not_installed())?;
        let mut conn = self.connect(&program, &std::env::temp_dir()).await?;
        started();
        let answer = conn
            .peer
            .request_within("authenticate", json!({"methodId": method}), SIGN_IN_WAIT)
            .await;
        match answer {
            Ok(_) => {
                if matches!(self.agent.probe, Probe::GeminiSettings) {
                    remember_gemini_auth(method);
                }
                let learned = self.learn_models(&conn).await;
                self.release(program, conn, learned).await;
                Ok(())
            }
            Err(e) => {
                conn.proc.kill().await;
                Err(ProviderError::new(
                    ErrorClass::Auth,
                    format!("{name} sign-in did not finish: {e}"),
                ))
            }
        }
    }
}

impl Acp {
    /// What a turn on a subscription needs first: what would bill a key here is
    /// a stored login or a model choice, which the environment cannot change.
    fn refusal(&self, model: Option<&str>) -> Option<String> {
        if self.billing != Billing::Subscription {
            return None;
        }
        match self.agent.probe {
            Probe::GeminiSettings => gemini_status(self.agent)
                .account
                .is_some_and(|a| billing::is_key_label(&a))
                .then(|| billing::key_login(self.agent.name)),
            Probe::OpencodeModels => model
                .filter(|m| !m.is_empty() && !billing::opencode_allows(m))
                .map(|m| {
                    format!(
                        "{m} bills per token. Pick a model from your subscription, \
                         or choose API key for OpenCode in Settings, Providers."
                    )
                }),
            _ => None,
        }
    }

    async fn learn_models(&self, conn: &Conn) -> bool {
        let session = conn
            .peer
            .request_within(
                "session/new",
                json!({"cwd": std::env::temp_dir().display().to_string(), "mcpServers": []}),
                Duration::from_secs(120),
            )
            .await;
        match session {
            Ok(session) => {
                remember_models(self.agent.id, &session_models(&session));
                true
            }
            Err(_) => false,
        }
    }

    pub fn warm(&self) {
        if !self.agent.slow_start {
            return;
        }
        if let Some(program) = self.program() {
            self.warm_up(program);
        }
    }

    fn warm_up(&self, program: PathBuf) {
        if is_warm(&program) || WARMING.swap(true, Ordering::SeqCst) {
            return;
        }
        let acp = Acp::new(self.agent, &self.binary, self.billing);
        tokio::spawn(async move {
            if let Ok(conn) = acp.open(&program, &std::env::temp_dir()).await {
                let learned = acp.learn_models(&conn).await;
                acp.release(program, conn, learned).await;
            }
            WARMING.store(false, Ordering::SeqCst);
        });
    }
}

static WARMING: AtomicBool = AtomicBool::new(false);

fn models_cache(agent: &str) -> Option<PathBuf> {
    Some(
        parzi_core::paths::cache_dir()
            .ok()?
            .join("models")
            .join(format!("{agent}.json")),
    )
}

pub fn cached_models(agent: &str) -> Vec<ModelInfo> {
    models_cache(agent)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// How long a cached model list is trusted before it is quietly re-learned
/// in the background. Launches are in the news the day they land; a day-old
/// list is worth re-checking, and the check itself is throttled to this.
const MODEL_RELEARN_EVERY: Duration = Duration::from_secs(24 * 3600);

/// True at most once per MODEL_RELEARN_EVERY per agent, when its cached
/// model list is older than that. Missing or unreadable caches read as
/// fresh here: an empty list already learns through the warm path.
fn cache_stale(agent: &'static str) -> bool {
    static RELEARN_AT: OnceLock<Mutex<HashMap<&'static str, std::time::Instant>>> = OnceLock::new();
    let old = models_cache(agent)
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age >= MODEL_RELEARN_EVERY);
    if !old {
        return false;
    }
    let mut at = RELEARN_AT
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = std::time::Instant::now();
    if at
        .get(agent)
        .is_some_and(|t| now.duration_since(*t) < MODEL_RELEARN_EVERY)
    {
        return false;
    }
    at.insert(agent, now);
    true
}

fn remember_models(agent: &str, models: &[ModelInfo]) {
    let (Some(path), false) = (models_cache(agent), models.is_empty()) else {
        return;
    };
    let Ok(text) = serde_json::to_string(models) else {
        return;
    };
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    let _ = parzi_core::atomic_write(&path, text.as_bytes());
}

/// Efforts an agent can spell into its model names, lowest first.
const LEVELS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];

/// "Gemini 4 Neon (High)" listed as `gemini-4-neon-high` is Gemini 4 Neon at
/// high effort: (`gemini-4-neon`, "Gemini 4 Neon", "high").
fn split_variant(id: &str, name: &str) -> Option<(String, String, &'static str)> {
    let open = name.rfind(" (")?;
    let level = name[open + 2..].strip_suffix(')')?.to_lowercase();
    let level = *LEVELS.iter().find(|l| **l == level)?;
    let base = id.strip_suffix(&format!("-{level}"))?;
    Some((base.to_string(), name[..open].to_string(), level))
}

/// An agent that lists every effort as a model of its own (Antigravity) shows
/// one model per family, with those efforts; `variant_for` picks the one to run.
fn collapse_variants(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let split: Vec<_> = models
        .iter()
        .map(|m| split_variant(&m.id, &m.name))
        .collect();
    let count = |base: &str| split.iter().flatten().filter(|(b, _, _)| b == base).count();
    let mut out: Vec<ModelInfo> = vec![];
    for (m, s) in models.into_iter().zip(&split) {
        let Some((base, name, level)) = s.as_ref().filter(|(b, _, _)| count(b) > 1) else {
            out.push(m);
            continue;
        };
        let at = match out.iter().position(|o| o.variants && &o.id == base) {
            Some(at) => at,
            None => {
                out.push(ModelInfo {
                    id: base.clone(),
                    name: name.clone(),
                    images: m.images,
                    variants: true,
                    ..Default::default()
                });
                out.len() - 1
            }
        };
        let family = &mut out[at];
        family.is_default |= m.is_default;
        family.efforts.push((*level).to_string());
    }
    for m in out.iter_mut().filter(|m| m.variants) {
        m.efforts
            .sort_by_key(|e| LEVELS.iter().position(|l| l == e));
    }
    out
}

/// The model id a turn runs: a family's variant at the chosen effort (or
/// medium, or its lowest, when that effort isn't one it has); any other id
/// as it is.
fn variant_for(models: &[ModelInfo], id: &str, effort: Option<&str>) -> Option<String> {
    let family = models.iter().find(|m| m.variants && m.id == id)?;
    let has = |e: &str| family.efforts.iter().any(|x| x == e);
    let level = effort
        .filter(|e| has(e))
        .or_else(|| has("medium").then_some("medium"))
        .or_else(|| family.efforts.first().map(String::as_str))?;
    Some(format!("{id}-{level}"))
}

fn session_models(session: &Value) -> Vec<ModelInfo> {
    collapse_variants(listed_models(session))
}

fn listed_models(session: &Value) -> Vec<ModelInfo> {
    let model = |id: &str, name: Option<&str>, current: Option<&str>| ModelInfo {
        id: id.to_string(),
        name: name.unwrap_or(id).to_string(),
        is_default: current == Some(id),
        efforts: default_efforts(),
        images: None,
        ..Default::default()
    };
    if let Some(list) = session
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
    {
        let current = session
            .pointer("/models/currentModelId")
            .and_then(Value::as_str);
        return list
            .iter()
            .filter_map(|m| {
                let id = m.get("modelId")?.as_str()?;
                Some(model(id, m.get("name").and_then(Value::as_str), current))
            })
            .collect();
    }
    let Some(option) = session
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|opts| {
            opts.iter()
                .find(|o| o.get("id").and_then(Value::as_str) == Some("model"))
        })
    else {
        return vec![];
    };
    let current = option.get("currentValue").and_then(Value::as_str);
    option
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m.get("value")?.as_str()?;
            Some(model(id, m.get("name").and_then(Value::as_str), current))
        })
        .collect()
}

struct Conn {
    proc: Proc,
    peer: Arc<Peer>,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    init: Value,
}

static WARM: Mutex<Vec<(u64, PathBuf, Conn)>> = Mutex::new(Vec::new());
static WARM_ID: AtomicU64 = AtomicU64::new(0);

fn is_warm(program: &Path) -> bool {
    WARM.lock()
        .is_ok_and(|warm| warm.iter().any(|(_, p, _)| p == program))
}

fn take_warm(program: &Path) -> Option<Conn> {
    let mut warm = WARM.lock().ok()?;
    while let Some(i) = warm.iter().position(|(_, p, _)| p == program) {
        let (_, _, mut conn) = warm.remove(i);
        if !matches!(conn.proc.child.try_wait(), Ok(None)) {
            continue;
        }
        if conn.incoming.is_closed() {
            continue;
        }
        let mut asked = false;
        while let Ok(msg) = conn.incoming.try_recv() {
            asked |= matches!(msg, Incoming::Request { .. });
        }
        if !asked {
            return Some(conn);
        }
    }
    None
}

struct Live {
    id: u64,
    program: PathBuf,
    sid: String,
    cwd: PathBuf,
    tools: Option<String>,
    model: Option<String>,
    session: Value,
    commands: Vec<String>,
    conn: Conn,
}

#[derive(Default)]
struct Opened {
    sid: String,
    session: Value,
    commands: Vec<String>,
    stalled: bool,
    /// The turn was stopped and the agent answered the cancel: it is idle and
    /// still holds the conversation, so the next turn can use it as it is.
    stop_answered: bool,
}

struct Reused {
    sid: String,
    session: Value,
    model: Option<String>,
    commands: Vec<String>,
}

static LIVE: Mutex<Vec<Live>> = Mutex::new(Vec::new());
const LIVE_FOR: Duration = Duration::from_secs(10 * 60);
const LIVE_MAX: usize = 4;

fn take_live(program: &Path, sid: &str, cwd: &Path, tools: Option<&str>) -> Option<Live> {
    let mut live = LIVE.lock().ok()?;
    let i = live.iter().position(|l| {
        l.program == program && l.sid == sid && l.cwd == cwd && l.tools.as_deref() == tools
    })?;
    let mut l = live.remove(i);
    drop(live);
    if !matches!(l.conn.proc.child.try_wait(), Ok(None)) {
        return None;
    }
    if l.conn.incoming.is_closed() {
        return None;
    }
    let mut asked = false;
    while let Ok(msg) = l.conn.incoming.try_recv() {
        asked |= matches!(msg, Incoming::Request { .. });
    }
    (!asked).then_some(l)
}

/// Parked agents keep the environment they started with, so they go when what
/// an agent may bill changes.
pub fn drop_parked() {
    if let Ok(mut live) = LIVE.lock() {
        live.clear();
    }
    if let Ok(mut warm) = WARM.lock() {
        warm.clear();
    }
}

pub fn drop_live_in(cwd: &Path) -> usize {
    let Ok(mut live) = LIVE.lock() else {
        return 0;
    };
    let before = live.len();
    live.retain(|l| l.cwd != cwd);
    before - live.len()
}

fn park_live(mut l: Live) {
    l.id = WARM_ID.fetch_add(1, Ordering::Relaxed);
    let id = l.id;
    let Ok(mut live) = LIVE.lock() else {
        return;
    };
    live.push(l);
    while live.len() > LIVE_MAX {
        live.remove(0);
    }
    drop(live);
    tokio::spawn(async move {
        tokio::time::sleep(LIVE_FOR).await;
        let stale = LIVE.lock().ok().and_then(|mut live| {
            let i = live.iter().position(|l| l.id == id)?;
            Some(live.remove(i))
        });
        if let Some(mut l) = stale {
            l.conn.proc.kill().await;
        }
    });
}

fn can_resume(init: &Value) -> bool {
    init.pointer("/agentCapabilities/sessionCapabilities/resume")
        .is_some_and(|v| !v.is_null())
        || init
            .pointer("/agentCapabilities/loadSession")
            .and_then(Value::as_bool)
            == Some(true)
}

/// A conversation update replayed by session/load: what was said and done
/// before. The commands list and the like still count.
fn is_replay(m: &Incoming) -> bool {
    let Incoming::Notification { method, params } = m else {
        return false;
    };
    method == "session/update"
        && matches!(
            params
                .pointer("/update/sessionUpdate")
                .and_then(Value::as_str),
            Some(
                "user_message_chunk"
                    | "agent_message_chunk"
                    | "agent_thought_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "plan"
            )
        )
}

fn park(program: PathBuf, conn: Conn) {
    let id = WARM_ID.fetch_add(1, Ordering::Relaxed);
    let Ok(mut warm) = WARM.lock() else {
        return;
    };
    warm.push((id, program, conn));
    drop(warm);
    tokio::spawn(async move {
        tokio::time::sleep(WARM_FOR).await;
        let stale = WARM.lock().ok().and_then(|mut warm| {
            let i = warm.iter().position(|(n, ..)| *n == id)?;
            Some(warm.remove(i).2)
        });
        if let Some(mut conn) = stale {
            conn.proc.kill().await;
        }
    });
}

#[async_trait::async_trait]
impl Provider for Acp {
    fn id(&self) -> &'static str {
        self.agent.id
    }

    fn gated(&self) -> bool {
        self.agent.gated
    }

    /// What the agent's own `/usage` shows: Grok's credit window, OpenCode
    /// Go's spend limits, Antigravity's quota per model group.
    async fn usage(&self) -> Option<Vec<UsageWindow>> {
        if self.billing != Billing::Subscription {
            return None;
        }
        let id = self.agent.id;
        tokio::task::spawn_blocking(move || crate::plan_limits::read(id))
            .await
            .ok()
            .flatten()
    }

    fn slow_start(&self) -> bool {
        self.agent.slow_start
    }

    async fn status(&self) -> ProviderStatus {
        let Some(program) = self.program() else {
            let hint = if self.agent.id == "acp" {
                "Add its command in Settings."
            } else {
                ""
            };
            return ProviderStatus::new(self.agent.id, State::NotInstalled, hint);
        };
        let env = billing::agent_env(self.agent.id, self.billing);
        let mut status = match self.agent.probe {
            Probe::OpencodeModels => opencode_status(&program, self.agent, &env).await,
            Probe::GrokModels => grok_status(&program, self.agent, &env).await,
            Probe::CursorStatus => cursor_status(&program, self.agent, &env).await,
            Probe::GeminiSettings
                if self.billing == Billing::ApiKey
                    && billing::saved_key(self.agent.id).is_some() =>
            {
                let mut s = ProviderStatus::new(self.agent.id, State::Ready, "");
                s.account = Some("Gemini API key".into());
                s
            }
            Probe::GeminiSettings => gemini_status(self.agent),
            Probe::ListedBySession => ProviderStatus::new(self.agent.id, State::Ready, ""),
        };
        if status.models.is_empty() {
            status.models = collapse_variants(cached_models(self.agent.id));
            for m in &mut status.models {
                if m.efforts.is_empty() {
                    m.efforts = default_efforts();
                }
            }
            if status.models.is_empty() && self.agent.slow_start {
                self.warm_up(program.clone());
            }
        }
        if self.agent.slow_start {
            status.version = setup::installed_version(&program);
        } else if let Ok(mut conn) = self.open(&program, &std::env::temp_dir()).await {
            status.version = conn
                .init
                .pointer("/agentInfo/version")
                .or_else(|| conn.init.pointer("/_meta/agentVersion"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let asked = status.models.is_empty() && status.state == State::Ready;
            if asked
                && tokio::time::timeout(Duration::from_secs(30), self.learn_models(&conn))
                    .await
                    .unwrap_or(false)
            {
                status.models = cached_models(self.agent.id);
            }
            conn.proc.kill().await;
        }
        if self.agent.id == "antigravity"
            && status.version.as_deref().is_some_and(|v| {
                setup::version_key(v) < setup::version_key(setup::ANTIGRAVITY_VERSION)
            })
        {
            status.hint = format!(
                "{} is out — reinstall {} to get the newest models",
                setup::ANTIGRAVITY_VERSION,
                self.agent.name
            );
        }
        if self.agent.slow_start
            && matches!(status.state, State::Ready)
            && !status.models.is_empty()
            && cache_stale(self.agent.id)
        {
            // Slow starters report the disk cache. Re-learn it in the
            // background when it goes stale so new models arrive on their
            // own; the next refresh picks them up.
            if let Some(path) = self.program() {
                self.warm_up(path);
            }
        }
        billing::enforce(status, self.billing)
    }

    async fn run_turn(
        &self,
        spec: TurnSpec,
        gate: Arc<dyn PermissionGate>,
        events: EventTx,
        cancel: CancellationToken,
    ) -> Result<TurnEnd, ProviderError> {
        let program = self.program().ok_or_else(|| self.not_installed())?;
        process::existing_folder(&spec.cwd)?;
        let mut spec = spec;
        // A family picked with an effort runs as that effort's own model.
        if let Some(variant) = spec.model.as_deref().and_then(|m| {
            variant_for(
                &collapse_variants(cached_models(self.agent.id)),
                m,
                spec.effort.as_deref(),
            )
        }) {
            spec.model = Some(variant);
            spec.effort = None;
        }
        if let Some(why) = self.refusal(spec.model.as_deref()) {
            return Err(ProviderError::new(ErrorClass::Auth, why));
        }
        let tools = spec.tools.as_ref().map(|t| t.url.clone());
        let earlier = spec
            .resume
            .as_ref()
            .and_then(|r| r.get("session_id"))
            .and_then(Value::as_str);
        let live = earlier.and_then(|sid| take_live(&program, sid, &spec.cwd, tools.as_deref()));
        let (mut conn, reused) = match live {
            Some(l) => (
                l.conn,
                Some(Reused {
                    sid: l.sid,
                    session: l.session,
                    model: l.model,
                    commands: l.commands,
                }),
            ),
            None => {
                let Some(conn) = or_cancel(&cancel, self.connect(&program, &spec.cwd)).await else {
                    return Ok(TurnEnd::Interrupted);
                };
                (conn?, None)
            }
        };
        let mut opened = Opened::default();
        let outcome = drive(
            &conn.peer,
            &mut conn.incoming,
            &conn.init,
            self.agent,
            &spec,
            gate,
            &events,
            &cancel,
            reused,
            &mut opened,
        )
        .await;
        let outcome = match outcome {
            Err(e) if e.class == ErrorClass::Process => Err(ProviderError::process(format!(
                "{} {}",
                e.message,
                tail(&conn.proc.stderr(), 600)
            ))),
            other => other,
        };
        // A stopped turn the agent answered leaves it idle with the whole
        // conversation loaded. Killing it made the next message start the agent
        // and load the conversation again, which on a long session took over a
        // minute with nothing on screen.
        let reusable = match &outcome {
            Ok(TurnEnd::Completed) => !opened.stalled,
            Ok(TurnEnd::Interrupted) => opened.stop_answered,
            _ => false,
        };
        if reusable && !opened.sid.is_empty() && can_resume(&conn.init) {
            park_live(Live {
                id: 0,
                program,
                sid: opened.sid,
                cwd: spec.cwd.clone(),
                tools,
                model: spec.model.clone().filter(|m| !m.is_empty()),
                session: opened.session,
                commands: opened.commands,
                conn,
            });
        } else {
            self.release(program, conn, reusable).await;
        }
        outcome
    }
}

fn gemini_settings() -> Option<PathBuf> {
    let home = std::env::var_os("GEMINI_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".gemini")))?;
    Some(home.join("antigravity-acp").join("settings.json"))
}

fn gemini_auth_type(settings: &Value) -> Option<String> {
    settings
        .pointer("/auth/type")
        .or_else(|| settings.get("auth.type"))
        .or_else(|| settings.pointer("/security/auth/selectedType"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

fn is_keyed_gemini(kind: &str) -> bool {
    matches!(kind, "gemini-api-key" | "agent-platform" | "vertex-ai")
}

fn read_gemini_settings() -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(gemini_settings()?).ok()?).ok()
}

fn gemini_status(agent: Agent) -> ProviderStatus {
    let Some(kind) = read_gemini_settings().as_ref().and_then(gemini_auth_type) else {
        return ProviderStatus::new(agent.id, State::SignedOut, "");
    };
    let mut s = ProviderStatus::new(agent.id, State::Ready, "");
    s.account = Some(
        match kind.as_str() {
            "oauth-personal" => "Google account",
            "oauth-business" => "Gemini Enterprise",
            "gemini-api-key" => "Gemini API key",
            "agent-platform" | "vertex-ai" => "Agent Platform",
            other => other,
        }
        .to_string(),
    );
    s
}

fn remember_gemini_auth(method: &str) {
    let Some(path) = gemini_settings() else {
        return;
    };
    let mut settings = read_gemini_settings().unwrap_or_else(|| json!({}));
    if gemini_auth_type(&settings).is_some_and(|t| !is_keyed_gemini(&t)) {
        return;
    }
    let Some(root) = settings.as_object_mut() else {
        return;
    };
    let auth = root.entry("auth").or_insert_with(|| json!({}));
    let Some(auth) = auth.as_object_mut() else {
        return;
    };
    auth.insert("type".into(), json!(method));
    if let Ok(text) = serde_json::to_string_pretty(&settings) {
        let _ = parzi_core::atomic_write(&path, text.as_bytes());
    }
}

async fn cursor_status(program: &Path, agent: Agent, env: &AgentEnv) -> ProviderStatus {
    match process::output(program, &["status", "--format", "json"], 60, env).await {
        Some(out) => cursor_read(&out, agent),
        None => ProviderStatus::new(
            agent.id,
            State::Error,
            "`cursor-agent status` gave no answer.",
        ),
    }
}

fn cursor_read(out: &str, agent: Agent) -> ProviderStatus {
    let answer = out.find('{').and_then(|i| {
        serde_json::Deserializer::from_str(&out[i..])
            .into_iter::<Value>()
            .next()?
            .ok()
    });
    match answer {
        Some(v) if v.get("isAuthenticated").and_then(Value::as_bool) == Some(true) => {
            let mut s = ProviderStatus::new(agent.id, State::Ready, "");
            s.account = Some(
                v.pointer("/userInfo/email")
                    .and_then(Value::as_str)
                    .unwrap_or("Cursor account")
                    .to_string(),
            );
            s
        }
        Some(_) => ProviderStatus::new(agent.id, State::SignedOut, ""),
        None => ProviderStatus::new(
            agent.id,
            State::Error,
            format!("`cursor-agent status` said: {}", tail(out.trim(), 300)),
        ),
    }
}

async fn opencode_status(program: &Path, agent: Agent, env: &AgentEnv) -> ProviderStatus {
    let out = match process::stdout(program, &["models", "--verbose"], 60, env).await {
        Some(out) => Some(out),
        None => process::stdout(program, &["models"], 60, env).await,
    };
    let Some(out) = out else {
        return ProviderStatus::new(agent.id, State::Error, "`opencode models` gave no answer.");
    };
    opencode_read(&out, agent)
}

fn opencode_read(out: &str, agent: Agent) -> ProviderStatus {
    let is_id = |l: &str| {
        l.contains('/') && !l.contains(' ') && !l.contains('"') && !l.starts_with(['{', '}'])
    };
    let mut models: Vec<ModelInfo> = vec![];
    let mut details = String::new();
    let close = |models: &mut Vec<ModelInfo>, details: &mut String| {
        if let (Some(m), Ok(v)) = (models.last_mut(), serde_json::from_str::<Value>(details)) {
            m.images = v
                .pointer("/capabilities/input/image")
                .and_then(Value::as_bool);
        }
        details.clear();
    };
    for line in out.lines() {
        let l = line.trim();
        if is_id(l) && !line.starts_with(char::is_whitespace) {
            close(&mut models, &mut details);
            models.push(ModelInfo {
                id: l.to_string(),
                name: l.to_string(),
                is_default: false,
                efforts: default_efforts(),
                images: None,
                ..Default::default()
            });
        } else if !models.is_empty() {
            details.push_str(line);
            details.push('\n');
        }
    }
    close(&mut models, &mut details);
    if models.is_empty() {
        return ProviderStatus::new(agent.id, State::SignedOut, "");
    }
    let providers: HashSet<&str> = models
        .iter()
        .filter_map(|m| m.id.split('/').next())
        .collect();
    let mut s = ProviderStatus::new(agent.id, State::Ready, "");
    s.account = Some(format!(
        "{} provider{} connected",
        providers.len(),
        if providers.len() == 1 { "" } else { "s" }
    ));
    s.models = models;
    s
}

async fn grok_status(program: &Path, agent: Agent, env: &AgentEnv) -> ProviderStatus {
    match process::output(program, &["models"], 60, env).await {
        Some(out) => grok_read(&out, agent),
        None => ProviderStatus::new(agent.id, State::Error, "`grok models` gave no answer."),
    }
}

fn grok_read(out: &str, agent: Agent) -> ProviderStatus {
    let lower = out.to_lowercase();
    let mut s = ProviderStatus::new(agent.id, State::Ready, "");
    if lower.contains("you are logged in") {
        s.account = Some("Grok account".into());
    } else if lower.contains("you are using") && lower.contains("api_key") {
        s.account = Some("API key".into());
    }
    for line in out.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) else {
            continue;
        };
        let is_default = rest.contains("(default)");
        let id = rest.split_whitespace().next().unwrap_or("").to_string();
        if !id.is_empty() {
            s.models.push(ModelInfo {
                name: id.clone(),
                id,
                is_default,
                efforts: default_efforts(),
                images: None,
                ..Default::default()
            });
        }
    }
    if s.account.is_some() || !s.models.is_empty() {
        return s;
    }
    if lower.contains("not logged in") || lower.contains("not authenticated") {
        return ProviderStatus::new(agent.id, State::SignedOut, "");
    }
    ProviderStatus::new(
        agent.id,
        State::Error,
        format!("`grok models` said: {}", tail(out.trim(), 300)),
    )
}

fn option_for(options: &[Value], decision: &PermissionDecision) -> Option<String> {
    let prefer: &[&str] = match decision {
        PermissionDecision::Allow => &["allow_once", "reject_once", "reject_always"],
        PermissionDecision::Deny(_) => &["reject_once", "reject_always"],
    };
    prefer.iter().find_map(|kind| {
        options
            .iter()
            .find(|o| o.get("kind").and_then(Value::as_str) == Some(kind))
            .and_then(|o| o.get("optionId").and_then(Value::as_str))
            .map(str::to_string)
    })
}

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
struct Buffers {
    message: String,
    thought: String,
}

type Names = Arc<Mutex<HashMap<String, String>>>;

struct Seen {
    buffers: Buffers,
    names: Names,
    last_cost: Option<f64>,
    commands: Vec<String>,
    context: Option<u64>,
    /// Tool calls not yet reported finished, with the reply-text count when
    /// each started.
    open_tools: HashMap<String, u64>,
    /// Open commands, which run until they report finished however much the
    /// agent writes meanwhile (Antigravity sends a command to the background
    /// after a few seconds and narrates while it runs).
    open_commands: HashSet<String>,
    /// The agent started subagents of its own this turn (Antigravity's
    /// `invoke_subagent`). It says "waiting for the other one" and goes quiet
    /// while they think, then answers the prompt when they are done, so its
    /// silence is not a wedge.
    subagents: bool,
    /// How many non-empty reply chunks have streamed this turn.
    text_seq: u64,
    usage_after_reply: bool,
}

impl Seen {
    /// Whether an open tool call may still be working. A tool started before
    /// the latest reply text has been answered: the model wrote more after
    /// it, so it took its next step. Some agents (Antigravity) only report
    /// their read and edit calls finished when the whole prompt ends, and
    /// those must not hold the turn open once the reply is written.
    fn tools_running(&self) -> bool {
        !self.open_commands.is_empty() || self.open_tools.values().any(|&at| at == self.text_seq)
    }
}

fn listed_commands(u: &Value) -> Option<Vec<String>> {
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

/// Subagents an agent runs in the background (Grok's spawn_subagent). The
/// prompt answers as soon as the agent ends its own turn, but the subagents
/// keep working, ask for permissions, and wake the agent for a turn of its
/// own when they finish. The process has to stay with the turn until then.
#[derive(Default)]
struct Background {
    running: HashSet<String>,
    /// A finished subagent will wake the agent for one more turn.
    wake: bool,
    /// The prompt we sent: its own turn_completed is not the wake turn.
    prompt: Option<String>,
}

impl Background {
    fn note(&mut self, u: &Value) {
        let id = || {
            u.get("subagent_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
            "subagent_spawned" => {
                self.running.insert(id());
                if self.prompt.is_none() {
                    self.prompt = u
                        .get("parent_prompt_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
            "subagent_finished" => {
                self.running.remove(&id());
                if u.get("will_wake").and_then(Value::as_bool) == Some(true) {
                    self.wake = true;
                }
            }
            "turn_completed" => {
                let of = u.get("prompt_id").and_then(Value::as_str);
                if of.is_none() || of != self.prompt.as_deref() {
                    self.wake = false;
                }
            }
            _ => {}
        }
    }

    fn busy(&self) -> bool {
        !self.running.is_empty() || self.wake
    }
}

/// A turn the agent ran on its own after subagents woke it has no prompt
/// answer to carry its usage, so take it from its turn_completed.
fn woken_usage(u: &Value, ours: Option<&str>, events: &EventTx) {
    if u.get("sessionUpdate").and_then(Value::as_str) != Some("turn_completed") {
        return;
    }
    let of = u.get("prompt_id").and_then(Value::as_str);
    if of.is_some() && of == ours {
        return;
    }
    let Some(usage) = u.get("usage").filter(|v| v.is_object()) else {
        return;
    };
    let n = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
    let cost = usage
        .get("costUsdTicks")
        .and_then(Value::as_f64)
        .map(|t| t / 1e10);
    let _ = events.send(ProviderEvent::Usage {
        input: n("inputTokens"),
        output: n("outputTokens"),
        cost_usd: cost,
    });
}

fn update_of<'a>(method: &str, params: &'a Value, sid: &str) -> Option<&'a Value> {
    if !matches!(method, "session/update" | "_x.ai/session_notification") {
        return None;
    }
    let ours = params
        .get("sessionId")
        .and_then(Value::as_str)
        .is_none_or(|s| s == sid);
    ours.then(|| params.get("update")).flatten()
}

const COMMANDS_WAIT: Duration = Duration::from_secs(3);

impl Buffers {
    fn flush(&mut self, events: &EventTx) {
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

fn rpc_failure(agent: Agent, e: RpcError) -> ProviderError {
    match e.code {
        AUTH_REQUIRED => ProviderError::new(
            ErrorClass::Auth,
            format!("{} is not signed in. {LOGIN_HINT}", agent.name),
        ),
        RpcError::CLOSED | RpcError::TIMEOUT => ProviderError::process(e.to_string()),
        _ => ProviderError::sniffed(ErrorClass::Unknown, format!("{}: {e}", agent.name)),
    }
}

struct Answerer {
    peer: Arc<Peer>,
    gate: Arc<dyn PermissionGate>,
    names: Names,
    cancel_sent: CancellationToken,
}

impl Answerer {
    async fn answer(&self, id: Value, method: &str, params: Value) {
        if method == "session/request_permission" {
            let (peer, gate, sent) = (
                self.peer.clone(),
                self.gate.clone(),
                self.cancel_sent.clone(),
            );
            let names = self.names.clone();
            tokio::spawn(async move { permission(&peer, id, &params, gate, &names, &sent).await });
        } else {
            let _ = self
                .peer
                .respond_error(id, -32601, &format!("Parzi does not offer {method}"))
                .await;
        }
    }

    async fn meanwhile<T>(
        &self,
        work: impl std::future::Future<Output = T>,
        incoming: &mut mpsc::UnboundedReceiver<Incoming>,
        held: &mut Vec<Incoming>,
    ) -> T {
        tokio::pin!(work);
        loop {
            tokio::select! {
                out = &mut work => return out,
                Some(msg) = incoming.recv() => match msg {
                    Incoming::Request { id, method, params } => self.answer(id, &method, params).await,
                    other => held.push(other),
                },
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn drive(
    peer: &Arc<Peer>,
    incoming: &mut mpsc::UnboundedReceiver<Incoming>,
    init: &Value,
    agent: Agent,
    spec: &TurnSpec,
    gate: Arc<dyn PermissionGate>,
    events: &EventTx,
    cancel: &CancellationToken,
    reused: Option<Reused>,
    opened: &mut Opened,
) -> Result<TurnEnd, ProviderError> {
    let caps = init.get("agentCapabilities").unwrap_or(&Value::Null);
    let http_mcp = caps
        .pointer("/mcpCapabilities/http")
        .and_then(Value::as_bool)
        == Some(true);
    let resume_rpc = caps
        .pointer("/sessionCapabilities/resume")
        .is_some_and(|v| !v.is_null());
    // session/load is the stable way back into a session: the agent replays
    // the conversation first, which Parzi already has and drops.
    let load_rpc = caps.get("loadSession").and_then(Value::as_bool) == Some(true);
    let can_resume = resume_rpc || load_rpc;
    let images_ok = caps
        .pointer("/promptCapabilities/image")
        .and_then(Value::as_bool)
        == Some(true);
    let mcp_servers = match &spec.tools {
        Some(t) if http_mcp => json!([{
            "type": "http",
            "name": t.name,
            "url": t.url,
            "headers": [{"name": "Authorization", "value": format!("Bearer {}", t.token)}],
        }]),
        Some(_) => {
            let _ = events.send(ProviderEvent::Notice(format!(
                "{} cannot reach Parzi's tools (it does not take HTTP tool servers)",
                agent.name
            )));
            json!([])
        }
        None => json!([]),
    };
    let cwd = spec.cwd.display().to_string();
    let limit = Duration::from_secs(120);
    let earlier = spec
        .resume
        .as_ref()
        .and_then(|r| r.get("session_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let answers = Answerer {
        peer: peer.clone(),
        gate,
        names: Names::default(),
        cancel_sent: CancellationToken::new(),
    };
    let mut held: Vec<Incoming> = vec![];
    let mut fresh = true;
    let mut session = Value::Null;
    let mut sid = String::new();
    let live_model = reused.as_ref().map(|r| r.model.clone());
    let mut commands = vec![];
    if let Some(r) = reused {
        session = r.session;
        sid = r.sid;
        commands = r.commands;
        fresh = false;
    } else if let Some(id) = earlier.filter(|_| can_resume) {
        let method = if resume_rpc {
            "session/resume"
        } else {
            "session/load"
        };
        let resume = peer.request_within(
            method,
            json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp_servers}),
            limit,
        );
        let resumed = or_cancel(cancel, answers.meanwhile(resume, incoming, &mut held)).await;
        match resumed {
            None => return Ok(TurnEnd::Interrupted),
            Some(Ok(v)) => {
                if !resume_rpc {
                    // The replay came before the answer, so it is all here:
                    // held already, or still queued.
                    while let Ok(m) = incoming.try_recv() {
                        match m {
                            Incoming::Request { id, method, params } => {
                                answers.answer(id, &method, params).await;
                            }
                            other => held.push(other),
                        }
                    }
                    held.retain(|m| !is_replay(m));
                }
                session = v;
                sid = id;
                fresh = false;
            }
            Some(Err(e)) if e.code != AUTH_REQUIRED && e.not_found() => {
                return Err(ProviderError::new(
                    ErrorClass::SessionLost,
                    format!("{} could not resume the conversation: {e}", agent.name),
                ));
            }
            Some(Err(e)) => return Err(rpc_failure(agent, e)),
        }
    }
    if fresh {
        let open = peer.request_within(
            "session/new",
            json!({"cwd": cwd, "mcpServers": mcp_servers}),
            limit,
        );
        let opened = or_cancel(cancel, answers.meanwhile(open, incoming, &mut held)).await;
        let Some(opened) = opened else {
            return Ok(TurnEnd::Interrupted);
        };
        session = opened.map_err(|e| rpc_failure(agent, e))?;
        sid = session
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                ProviderError::new(
                    ErrorClass::Unknown,
                    format!("{} opened a session without an id", agent.name),
                )
            })?;
    }
    remember_models(agent.id, &session_models(&session));
    opened.sid = sid.clone();
    opened.session = session.clone();
    if can_resume {
        let _ = events.send(ProviderEvent::Session {
            resume: json!({"session_id": sid}),
        });
    }
    let wanted = spec.model.as_deref().filter(|m| !m.is_empty());
    let same_model = live_model.is_some_and(|m| m.as_deref() == wanted);
    if let Some(model) = wanted.filter(|_| !same_model) {
        let chosen = select_model(peer, &session, &sid, model, agent, events);
        let chosen = answers.meanwhile(chosen, incoming, &mut held);
        match or_cancel(cancel, chosen).await {
            None => return Ok(TurnEnd::Interrupted),
            Some(Err(e)) => return Err(e),
            Some(Ok(())) => {}
        }
    }
    if let Some(effort) = spec.effort.as_deref().filter(|e| !e.is_empty()) {
        let set = select_effort(peer, &session, &sid, effort);
        let set = answers.meanwhile(set, incoming, &mut held);
        if or_cancel(cancel, set).await.is_none() {
            return Ok(TurnEnd::Interrupted);
        }
    }
    for msg in &held {
        if let Incoming::Notification { method, params } = msg {
            if let Some(list) = update_of(method, params, &sid).and_then(listed_commands) {
                commands = list;
            }
        }
    }
    if spec.compact {
        if fresh {
            return Err(ProviderError::new(
                ErrorClass::Unsupported,
                format!("{} has no conversation here to compact", agent.name),
            ));
        }
        let lists = |c: &[String]| c.iter().any(|n| n == "compact");
        if !agent.compacts && !lists(&commands) {
            let wait = async {
                while let Some(msg) = incoming.recv().await {
                    match msg {
                        Incoming::Request { id, method, params } => {
                            answers.answer(id, &method, params).await;
                        }
                        Incoming::Notification { method, params } => {
                            let list = update_of(&method, &params, &sid).and_then(listed_commands);
                            held.push(Incoming::Notification { method, params });
                            if let Some(list) = list {
                                return Some(list);
                            }
                        }
                        Incoming::Raw(_) => {}
                    }
                }
                None
            };
            if let Ok(Some(list)) = tokio::time::timeout(COMMANDS_WAIT, wait).await {
                commands = list;
            }
            if !lists(&commands) {
                return Err(ProviderError::new(
                    ErrorClass::Unsupported,
                    format!("{} cannot compact its conversation", agent.name),
                ));
            }
        }
    }
    opened.commands.clone_from(&commands);
    let mut text = if spec.compact {
        format!("/compact {}", spec.prompt.trim())
            .trim_end()
            .to_string()
    } else {
        spec.prompt.clone()
    };
    if fresh {
        if let Some(i) = spec
            .instructions
            .as_deref()
            .filter(|i| !i.trim().is_empty())
        {
            text = format!("<instructions>\n{i}\n</instructions>\n\n{text}");
        }
    }
    let mut prompt = vec![json!({"type": "text", "text": text})];
    if images_ok {
        for p in &spec.images {
            match crate::image_base64(p) {
                Some((mime, data)) => {
                    prompt.push(json!({"type": "image", "mimeType": mime, "data": data}));
                }
                None => {
                    let _ = events.send(ProviderEvent::Notice(format!(
                        "{} was not sent: only PNG, JPEG, GIF or WebP images go",
                        p.display()
                    )));
                }
            }
        }
    } else if !spec.images.is_empty() {
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} takes no images; sent text only",
            agent.name
        )));
    }
    if cancel.is_cancelled() {
        return Ok(TurnEnd::Interrupted);
    }
    let (done_tx, mut done_rx) = tokio::sync::oneshot::channel();
    {
        let (peer, params) = (peer.clone(), json!({"sessionId": sid, "prompt": prompt}));
        tokio::spawn(async move {
            let _ = done_tx.send(peer.request("session/prompt", params).await);
        });
    }
    let mut seen = Seen {
        buffers: Buffers::default(),
        names: answers.names.clone(),
        last_cost: if fresh {
            Some(0.0)
        } else {
            spec.resume
                .as_ref()
                .and_then(|r| r.get("cost"))
                .and_then(Value::as_f64)
        },
        commands,
        context: None,
        open_tools: HashMap::new(),
        open_commands: HashSet::new(),
        subagents: false,
        text_seq: 0,
        usage_after_reply: false,
    };
    for msg in held {
        if let Incoming::Notification { method, params } = msg {
            if let Some(u) = update_of(&method, &params, &sid) {
                update(u, &sid, can_resume, &mut seen, events);
            }
        }
    }
    let mut silent = (agent.error_log)().map(|path| LoggedFailure::new(path, &sid));
    let mut interrupting = false;
    let mut stop_by: Option<tokio::time::Instant> = None;
    let mut open = true;
    let mut background = Background::default();
    // The prompt was answered but background subagents still work.
    let mut answered = false;
    // Some ACP servers in long sessions stream the whole reply and usage_update
    // with no open tools left, then never answer session/prompt. Settle cleanly
    // after a quiet grace window and drop the wedged connection instead of
    // hanging until the 20-minute idle cap.
    let mut settle_by: Option<tokio::time::Instant> = None;
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled(), if !interrupting => {
                interrupting = true;
                settle_by = None;
                stop_by = Some(tokio::time::Instant::now() + STOP_GRACE);
                let _ = peer.notify("session/cancel", json!({"sessionId": sid})).await;
                answers.cancel_sent.cancel();
            }
            () = sleep_until(stop_by) => {
                seen.buffers.flush(events);
                return Ok(TurnEnd::Interrupted);
            }
            () = sleep_until(settle_by), if !interrupting && !answered => {
                tracing::warn!(
                    session = %sid,
                    agent = agent.id,
                    "agent replied and reported usage, then went silent without ending the prompt; settling turn cleanly"
                );
                seen.buffers.flush(events);
                opened.commands.clone_from(&seen.commands);
                opened.stalled = true;
                let _ = peer.notify("session/cancel", json!({"sessionId": sid})).await;
                return Ok(TurnEnd::Completed);
            }
            msg = incoming.recv(), if open => {
                let Some(msg) = msg else {
                    open = false;
                    if answered {
                        seen.buffers.flush(events);
                        return Ok(TurnEnd::Completed);
                    }
                    continue;
                };
                match msg {
                    Incoming::Notification { method, params } => {
                        if let Some(u) = update_of(&method, &params, &sid) {
                            background.note(u);
                            update(u, &sid, can_resume, &mut seen, events);
                            if answered {
                                woken_usage(u, background.prompt.as_deref(), events);
                                if !background.busy() {
                                    seen.buffers.flush(events);
                                    return Ok(TurnEnd::Completed);
                                }
                            } else if !interrupting
                                && !background.busy()
                                && !seen.subagents
                                && seen.usage_after_reply
                                && !seen.tools_running()
                            {
                                settle_by = Some(tokio::time::Instant::now() + POST_USAGE_SETTLE);
                            } else {
                                settle_by = None;
                            }
                        }
                    }
                    Incoming::Request { id, method, params } => {
                        seen.usage_after_reply = false;
                        settle_by = None;
                        answers.answer(id, &method, params).await;
                    }
                    Incoming::Raw(_) => {}
                }
            }
            done = &mut done_rx, if !answered => {
                seen.buffers.flush(events);
                opened.commands.clone_from(&seen.commands);
                let answer = done.unwrap_or_else(|_| {
                    Err(RpcError {
                        code: RpcError::CLOSED,
                        message: format!("{} exited before it answered", agent.name),
                        data: None,
                    })
                });
                let answer = match answer {
                    Ok(v) => v,
                    Err(_) if interrupting => return Ok(TurnEnd::Interrupted),
                    Err(e) if e.code == RpcError::CLOSED => {
                        let sentence = e.to_string();
                        tracing::warn!("{} closed during the turn: {sentence}", agent.name);
                        let _ = events.send(ProviderEvent::Notice(sentence));
                        seen.buffers.flush(events);
                        return Ok(TurnEnd::Interrupted);
                    }
                    Err(e) => return Err(rpc_failure(agent, e)),
                };
                if let Some(u) = answer.get("usage").filter(|u| !u.is_null()) {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let _ = events.send(ProviderEvent::Usage { input: n("inputTokens"), output: n("outputTokens"), cost_usd: None });
                } else if let Some(u) = answer.pointer("/_meta/usage").filter(|u| u.is_object()) {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let cost = u.get("costUsdTicks").and_then(Value::as_f64).map(|t| t / 1e10);
                    let _ = events.send(ProviderEvent::Usage { input: n("inputTokens"), output: n("outputTokens"), cost_usd: cost });
                    let used = seen.context.unwrap_or_else(|| n("totalTokens").max(n("inputTokens") + n("outputTokens")));
                    if let Some(limit) = context_window(&session, spec.model.as_deref()).filter(|_| used > 0) {
                        let _ = events.send(ProviderEvent::Context { used, limit });
                    }
                }
                let reason = answer.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn");
                opened.stop_answered = reason == "cancelled" || interrupting;
                let end = match reason {
                    "cancelled" => Ok(TurnEnd::Interrupted),
                    "refusal" => Err(ProviderError::new(ErrorClass::BadRequest, format!("{} refused to continue", agent.name))),
                    "max_tokens" => {
                        let _ = events.send(ProviderEvent::Notice(format!("{} hit its output limit", agent.name)));
                        Ok(TurnEnd::Completed)
                    }
                    "max_turn_requests" => {
                        let _ = events.send(ProviderEvent::Notice(format!("{} hit its step limit", agent.name)));
                        Ok(TurnEnd::Completed)
                    }
                    _ if interrupting => Ok(TurnEnd::Interrupted),
                    _ => Ok(TurnEnd::Completed),
                };
                if matches!(end, Ok(TurnEnd::Completed)) && background.busy() && open {
                    answered = true;
                    continue;
                }
                return end;
            }
            () = sleep_until(silent.as_ref().map(|w| w.next)), if !interrupting => {
                let Some(watch) = silent.as_mut() else { continue };
                if let Some(why) = watch.check().await {
                    tracing::warn!(session = %sid, "{} went silent after an error it logged: {why}", agent.name);
                    seen.buffers.flush(events);
                    return Err(ProviderError::sniffed(
                        ErrorClass::Unknown,
                        format!("{} stopped: {why}", agent.name),
                    ));
                }
            }
        }
    }
}

fn context_window(session: &Value, wanted: Option<&str>) -> Option<u64> {
    let models = session.get("models")?;
    let current = wanted
        .filter(|m| !m.is_empty())
        .or_else(|| models.get("currentModelId").and_then(Value::as_str))?;
    models
        .get("availableModels")?
        .as_array()?
        .iter()
        .find(|m| m.get("modelId").and_then(Value::as_str) == Some(current))?
        .pointer("/_meta/totalContextTokens")
        .and_then(Value::as_u64)
}

async fn select_model(
    peer: &Peer,
    session: &Value,
    sid: &str,
    model: &str,
    agent: Agent,
    events: &EventTx,
) -> Result<(), ProviderError> {
    let limit = Duration::from_secs(30);
    let has_model_option = session
        .get("configOptions")
        .and_then(Value::as_array)
        .is_some_and(|opts| {
            opts.iter()
                .any(|o| o.get("id").and_then(Value::as_str) == Some("model"))
        });
    let result = if has_model_option {
        peer.request_within(
            "session/set_config_option",
            json!({"sessionId": sid, "configId": "model", "value": model}),
            limit,
        )
        .await
        .map(|_| ())
    } else if session.get("models").is_some_and(|m| !m.is_null()) {
        peer.request_within(
            "session/set_model",
            json!({"sessionId": sid, "modelId": model}),
            limit,
        )
        .await
        .map(|_| ())
    } else {
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} offers no model choice here: it runs its own, not {model}",
            agent.name
        )));
        Ok(())
    };
    // Going on would run the work on a model nobody chose, so the turn stops here.
    result.map_err(|e| {
        let why = format!(
            "{} would not switch to {model}, so nothing ran: {e}",
            agent.name
        );
        if e.code == RpcError::TIMEOUT || e.code == RpcError::CLOSED {
            ProviderError::process(why)
        } else {
            ProviderError::new(ErrorClass::BadRequest, why)
        }
    })
}

/// OpenCode can log a failed model call, such as a used-up quota, and then wait
/// with nothing on the protocol and no answer to the prompt. Its log is the only
/// place that says why, so a turn reads it. A call it retries moves on in the
/// log, so only an error that stays the session's last word counts.
struct LoggedFailure {
    path: PathBuf,
    sid: String,
    next: tokio::time::Instant,
    seen: Option<(String, tokio::time::Instant)>,
}

const POST_USAGE_SETTLE: Duration = Duration::from_millis(if cfg!(test) { 120 } else { 20_000 });
const LOG_CHECK_EVERY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 15_000 });
const LOG_STUCK_AFTER: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 60_000 });
const LOG_TAIL: u64 = 256 * 1024;

impl LoggedFailure {
    fn new(path: PathBuf, sid: &str) -> Self {
        Self {
            path,
            sid: sid.to_string(),
            next: tokio::time::Instant::now() + LOG_CHECK_EVERY,
            seen: None,
        }
    }

    async fn check(&mut self) -> Option<String> {
        self.next = tokio::time::Instant::now() + LOG_CHECK_EVERY;
        let (path, sid) = (self.path.clone(), self.sid.clone());
        let last = tokio::task::spawn_blocking(move || last_log_line(&path, &sid))
            .await
            .ok()
            .flatten();
        let Some((line, error)) = last.and_then(|l| logged_error(&l).map(|e| (l, e))) else {
            self.seen = None;
            return None;
        };
        match &self.seen {
            Some((old, since)) if *old == line => {
                (since.elapsed() >= LOG_STUCK_AFTER).then_some(error)
            }
            _ => {
                self.seen = Some((line, tokio::time::Instant::now()));
                None
            }
        }
    }
}

/// The session's last line, leaving out its side job of naming the session.
fn last_log_line(path: &Path, sid: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL)))
        .ok()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    let tag = format!("session.id={sid}");
    String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .find(|l| l.contains(&tag) && !l.contains(" small=true "))
        .map(str::to_string)
}

fn logged_error(line: &str) -> Option<String> {
    if !line.contains(r#"message="stream error""#) {
        return None;
    }
    let text = line
        .split_once(r#"error.error=""#)
        .map_or("", |(_, t)| t.split("\" ").next().unwrap_or(t))
        .trim_end_matches('"');
    let text = text
        .split_once(": ")
        .filter(|(kind, _)| kind.ends_with("Error"))
        .map_or(text, |(_, message)| message)
        .replace("\\\"", "\"");
    Some(if text.is_empty() {
        "its model call failed and it is not saying why".to_string()
    } else {
        text
    })
}

async fn select_effort(peer: &Peer, session: &Value, sid: &str, effort: &str) {
    let limit = Duration::from_secs(15);
    let has_effort_option = session
        .get("configOptions")
        .and_then(Value::as_array)
        .is_some_and(|opts| {
            opts.iter().any(|o| {
                matches!(
                    o.get("id").and_then(Value::as_str),
                    Some("effort" | "effortLevel" | "reasoningEffort")
                )
            })
        });
    if !has_effort_option {
        return;
    }
    for id in ["effort", "effortLevel", "reasoningEffort"] {
        let ok = peer
            .request_within(
                "session/set_config_option",
                json!({"sessionId": sid, "configId": id, "value": effort}),
                limit,
            )
            .await
            .is_ok();
        if ok {
            return;
        }
    }
}

fn update(u: &Value, sid: &str, resumable: bool, seen: &mut Seen, events: &EventTx) {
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

fn tool_ok(status: &str, output: &str) -> bool {
    status == "completed" || (status == "failed" && output.contains("approved but never executed"))
}

async fn permission(
    peer: &Peer,
    id: Value,
    params: &Value,
    gate: Arc<dyn PermissionGate>,
    names: &Names,
    cancelled: &CancellationToken,
) {
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    let locations: Vec<String> = call
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|l| l.get("path").and_then(Value::as_str).map(str::to_string))
        .collect();
    let kind = match call.get("kind").and_then(Value::as_str) {
        Some(k) => k,
        None if !locations.is_empty() => "edit",
        None => "other",
    };
    let paths = if matches!(kind, "edit" | "delete" | "move") {
        locations
    } else {
        vec![]
    };
    let call_id = call
        .get("toolCallId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let name = names
        .lock()
        .ok()
        .and_then(|n| n.get(&call_id).cloned())
        .unwrap_or_default();
    let request = PermissionRequest {
        id: call_id,
        tool: kind.to_string(),
        name,
        title: call
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_string(),
        input: call.get("rawInput").cloned().unwrap_or(Value::Null),
        paths,
    };
    let options: Vec<Value> = params
        .get("options")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    tracing::debug!(
        "permission asked: {} ({}), options {:?}",
        request.title,
        request.tool,
        options
            .iter()
            .filter_map(|o| o.get("kind").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
    );
    let decision = or_cancel(cancelled, gate.decide(request)).await;
    tracing::debug!("permission decided: {decision:?}");
    let chosen =
        decision.and_then(|d| option_for(&options, &d).filter(|_| !cancelled.is_cancelled()));
    let outcome = match chosen {
        Some(option_id) => json!({"outcome": {"outcome": "selected", "optionId": option_id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    };
    let _ = peer.respond(id, outcome).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ToolServer;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    fn listed(id: &str, name: &str, default: bool) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            name: name.into(),
            is_default: default,
            efforts: default_efforts(),
            ..Default::default()
        }
    }

    #[test]
    fn a_model_listed_per_effort_shows_once_with_its_efforts() {
        let shown = collapse_variants(vec![
            listed("gemini-4-neon-high", "Gemini 4 Neon (High)", false),
            listed("gemini-4-neon-xhigh", "Gemini 4 Neon (XHigh)", false),
            listed("gemini-4-neon-medium", "Gemini 4 Neon (Medium)", true),
            listed("gemini-4-neon-low", "Gemini 4 Neon (Low)", false),
            listed("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)", false),
            listed("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)", false),
            listed("solo-high", "Solo (High)", false),
            listed("grok-4.7", "Grok 4.7", false),
        ]);
        let rows: Vec<(&str, &str, Vec<&str>, bool)> = shown
            .iter()
            .map(|m| {
                (
                    m.id.as_str(),
                    m.name.as_str(),
                    m.efforts.iter().map(String::as_str).collect(),
                    m.variants,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "gemini-4-neon",
                    "Gemini 4 Neon",
                    vec!["low", "medium", "high", "xhigh"],
                    true
                ),
                (
                    "gemini-3.8-flash",
                    "Gemini 3.8 Flash",
                    vec!["low", "high"],
                    true
                ),
                // A single variant, or a model with no effort in its name, stays as listed.
                (
                    "solo-high",
                    "Solo (High)",
                    default_efforts().iter().map(String::as_str).collect(),
                    false
                ),
                (
                    "grok-4.7",
                    "Grok 4.7",
                    default_efforts().iter().map(String::as_str).collect(),
                    false
                ),
            ]
        );
        assert!(
            shown[0].is_default,
            "the default variant makes its family the default"
        );
        // Collapsing twice (a cached list) changes nothing.
        assert_eq!(collapse_variants(shown.clone()), shown);
    }

    #[test]
    fn a_family_runs_the_variant_for_the_chosen_effort() {
        let shown = collapse_variants(vec![
            listed("gemini-4-neon-high", "Gemini 4 Neon (High)", false),
            listed("gemini-4-neon-medium", "Gemini 4 Neon (Medium)", false),
            listed("gemini-4-neon-low", "Gemini 4 Neon (Low)", false),
            listed("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)", false),
            listed("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)", false),
        ]);
        let pick = |id: &str, effort: Option<&str>| variant_for(&shown, id, effort);
        assert_eq!(
            pick("gemini-4-neon", Some("high")).as_deref(),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            pick("gemini-4-neon", Some("max")).as_deref(),
            Some("gemini-4-neon-medium"),
            "an effort it lacks runs medium"
        );
        assert_eq!(
            pick("gemini-4-neon", None).as_deref(),
            Some("gemini-4-neon-medium")
        );
        assert_eq!(
            pick("gemini-3.8-flash", None).as_deref(),
            Some("gemini-3.8-flash-low"),
            "no medium: its lowest"
        );
        // A saved variant id, or any other model, runs as it is.
        assert_eq!(pick("gemini-4-neon-high", Some("low")), None);
        assert_eq!(pick("grok-4.7", Some("high")), None);
    }

    struct Gate(PermissionDecision, std::sync::Mutex<Vec<PermissionRequest>>);

    #[test]
    fn untyped_vendor_failures_are_sniffed() {
        let rate = ProviderError::sniffed(
            ErrorClass::Unknown,
            "OpenCode: Internal error: Rate limit exceeded. {\"errorName\":\"APIError\"}",
        );
        assert_eq!(rate.class, ErrorClass::RateLimit);
        let plain = ProviderError::sniffed(ErrorClass::Unknown, "something odd happened");
        assert_eq!(plain.class, ErrorClass::Unknown);
        let kept = ProviderError::sniffed(ErrorClass::Auth, "Rate limit exceeded");
        assert_eq!(kept.class, ErrorClass::Auth);
    }

    #[async_trait::async_trait]
    impl PermissionGate for Gate {
        async fn decide(&self, r: PermissionRequest) -> PermissionDecision {
            self.1.lock().unwrap().push(r);
            self.0.clone()
        }
    }

    fn spec(resume: Option<Value>) -> TurnSpec {
        TurnSpec {
            cwd: std::env::temp_dir(),
            model: Some("opencode/big-pickle".into()),
            effort: None,
            instructions: Some("stay in scope".into()),
            resume,
            prompt: "hi".into(),
            images: vec![],
            compact: false,
            tools: Some(ToolServer {
                name: "parzi".into(),
                url: "http://127.0.0.1:1/mcp/t".into(),
                token: "t".into(),
                shell: true,
            }),
        }
    }

    async fn read(
        lines: &mut tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    ) -> Value {
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
    }

    async fn send(w: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>, v: Value) {
        w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
    }

    fn init() -> Value {
        json!({"protocolVersion": 1, "agentCapabilities": {
            "loadSession": true,
            "mcpCapabilities": {"http": true},
            "promptCapabilities": {"image": true},
            "sessionCapabilities": {"resume": {}}
        }})
    }

    #[tokio::test]
    async fn grok_says_its_context_and_cost_under_meta() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            for (input, cached) in [(8000, 0), (9000, 8800)] {
                send(&mut w, json!({"jsonrpc": "2.0", "method": "_x.ai/session_notification", "params": {"sessionId": "S0", "update": {
                    "sessionUpdate": "response_completed", "usage": {"input_tokens": input, "cache_read_input_tokens": cached, "output_tokens": 196}
                }}})).await;
            }
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn", "_meta": {"usage": {
                    "inputTokens": 17803, "outputTokens": 193, "totalTokens": 35000, "costUsdTicks": 116511200
                }}}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut spec = spec(Some(json!({"session_id": "S0"})));
        spec.model = Some("grok-4.7".into());
        let session = json!({"sessionId": "S0", "models": {"currentModelId": "grok-4.7", "availableModels": [
            {"modelId": "grok-4.7", "_meta": {"totalContextTokens": 256000}}
        ]}});
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("grok").unwrap(),
            &spec,
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session,
                model: Some("grok-4.7".into()),
                commands: vec![],
            }),
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        server.await.unwrap();
        drop(tx);
        let mut got = vec![];
        while let Some(e) = rx.recv().await {
            got.push(e);
        }
        assert!(got.contains(&ProviderEvent::Context {
            used: 17996,
            limit: 256_000
        }));
        assert!(got.iter().any(|e| matches!(e, ProviderEvent::Usage { input: 17803, output: 193, cost_usd: Some(c) } if (c - 0.011_651_12).abs() < 1e-9)));
    }

    #[tokio::test]
    async fn grok_keeps_the_turn_until_its_background_subagent_reports() {
        // Recorded from grok 1.0.70: the prompt is answered at LAUNCHED, the
        // subagent then asks for a permission, finishes, and wakes Grok.
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            let note = |sid: &str, update: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": update}});
            send(&mut w, note("S0", json!({"sessionUpdate": "subagent_spawned", "subagent_id": "A1", "parent_prompt_id": "P1"}))).await;
            send(&mut w, note("S0", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "LAUNCHED"}}))).await;
            send(&mut w, note("S0", json!({"sessionUpdate": "turn_completed", "prompt_id": "P1", "usage": {"inputTokens": 100, "outputTokens": 5}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
            send(&mut w, json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                "sessionId": "A1", "toolCall": {"toolCallId": "t1", "title": "Run ls"},
                "options": [{"optionId": "ok", "kind": "allow_once", "name": "Allow"}]
            }})).await;
            let answered = read(&mut lines).await;
            assert_eq!(
                answered["id"], 7,
                "the subagent's ask is answered after the prompt: {answered}"
            );
            send(&mut w, note("A1", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "subagent words"}}))).await;
            send(&mut w, note("S0", json!({"sessionUpdate": "subagent_finished", "subagent_id": "A1", "will_wake": true}))).await;
            send(&mut w, note("S0", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "REPORTED"}}))).await;
            send(
                &mut w,
                note(
                    "S0",
                    json!({"sessionUpdate": "turn_completed", "prompt_id": "subagent-completed-A1",
                "usage": {"inputTokens": 200, "outputTokens": 7, "costUsdTicks": 30_000_000}}),
                ),
            )
            .await;
            // Hold the line open: the turn must end on the wake turn, not on a close.
            let _ = tokio::time::timeout(Duration::from_secs(2), lines.next_line()).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let spec = spec(Some(json!({"session_id": "S0"})));
        let started = std::time::Instant::now();
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("grok").unwrap(),
            &spec,
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({"sessionId": "S0"}),
                model: None,
                commands: vec![],
            }),
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "ended on the wake turn, not the close"
        );
        server.await.unwrap();
        drop(tx);
        let mut got = vec![];
        while let Some(e) = rx.recv().await {
            got.push(e);
        }
        assert!(
            got.contains(&ProviderEvent::Message("LAUNCHED".into())),
            "{got:?}"
        );
        assert!(
            got.contains(&ProviderEvent::Message("REPORTED".into())),
            "{got:?}"
        );
        assert!(!got
            .iter()
            .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("subagent words"))));
        assert!(got.iter().any(|e| matches!(e, ProviderEvent::Usage { input: 200, output: 7, cost_usd: Some(c) } if (c - 0.003).abs() < 1e-9)), "{got:?}");
        assert!(
            !got.iter()
                .any(|e| matches!(e, ProviderEvent::Usage { input: 100, .. })),
            "the first turn is counted once, by its answer"
        );
    }

    #[tokio::test]
    async fn a_live_session_goes_straight_to_the_prompt() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            assert_eq!(prompt["params"]["sessionId"], "S0");
            let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
            assert_eq!(text, "hi", "a live session has its instructions already");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut opened = Opened::default();
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({"sessionId": "S0"}),
                model: Some("opencode/big-pickle".into()),
                commands: vec![],
            }),
            &mut opened,
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        assert_eq!(opened.sid, "S0", "kept for the next turn");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_closed_prompt_ends_interrupted_and_another_peer_still_answers() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            drop(w);
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("OpenCode", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({"sessionId": "S0"}),
                model: Some("opencode/big-pickle".into()),
                commands: vec![],
            }),
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Interrupted);
        drop(tx);
        let mut notices = vec![];
        while let Some(e) = rx.recv().await {
            if let ProviderEvent::Notice(text) = e {
                notices.push(text);
            }
        }
        assert!(
            notices
                .iter()
                .any(|t| t.contains("exited before it answered")),
            "{notices:?}"
        );
        server.await.unwrap();

        let (client_io, server_io) = tokio::io::duplex(1024);
        let (cr, cw) = tokio::io::split(client_io);
        let (other, _incoming) = Peer::start("Other", cr, cw);
        let (sr, mut sw) = tokio::io::split(server_io);
        let other_server = tokio::spawn(async move {
            let mut lines = BufReader::new(sr).lines();
            let req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            let answer = json!({"jsonrpc": "2.0", "id": req["id"], "result": {"ok": true}});
            sw.write_all(format!("{answer}\n").as_bytes())
                .await
                .unwrap();
        });
        let result = other.request("ping", json!({})).await.unwrap();
        assert_eq!(result["ok"], true);
        other_server.await.unwrap();
    }

    #[tokio::test]
    async fn a_new_session_gets_parzi_tools_instructions_and_a_gate() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let new = read(&mut lines).await;
            assert_eq!(new["method"], "session/new");
            assert_eq!(new["params"]["mcpServers"][0]["type"], "http");
            assert_eq!(new["params"]["mcpServers"][0]["name"], "parzi");
            send(&mut w, json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1", "configOptions": [{"id": "model", "type": "select"}]}})).await;
            let model = read(&mut lines).await;
            assert_eq!(model["method"], "session/set_config_option");
            assert_eq!(model["params"]["value"], "opencode/big-pickle");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": model["id"], "result": {}}),
            )
            .await;
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
            assert!(text.starts_with("<instructions>\nstay in scope"), "{text}");
            let update = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S1", "update": u}});
            send(&mut w, update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "plan"}}))).await;
            send(&mut w, update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Edit"}}))).await;
            send(&mut w, update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ing"}}))).await;
            send(&mut w, update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Edit a.rs", "kind": "edit", "status": "pending", "rawInput": {"path": "a.rs"}}))).await;
            send(&mut w, json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {
                "sessionId": "S1",
                "toolCall": {"toolCallId": "c1", "title": "Edit a.rs", "kind": "edit", "locations": [{"path": "a.rs"}]},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
            }})).await;
            let answer = read(&mut lines).await;
            assert_eq!(answer["id"], 9);
            assert_eq!(answer["result"]["outcome"]["optionId"], "no");
            send(&mut w, update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed", "content": [{"type": "content", "content": {"type": "text", "text": "denied"}}]}))).await;
            send(&mut w, update(json!({"sessionUpdate": "usage_update", "used": 900, "size": 200000, "cost": {"amount": 0.02, "currency": "USD"}}))).await;
            send(&mut w, update(json!({"sessionUpdate": "usage_update", "used": 950, "size": 200000, "cost": {"amount": 0.05, "currency": "USD"}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Deny("lease held".into()),
            std::sync::Mutex::new(vec![]),
        ));
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &spec(None),
            gate.clone(),
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        server.await.unwrap();
        assert_eq!(gate.1.lock().unwrap()[0].paths, vec!["a.rs".to_string()]);
        drop(tx);
        let mut got = vec![];
        while let Some(e) = rx.recv().await {
            got.push(e);
        }
        assert!(got.contains(&ProviderEvent::Session {
            resume: json!({"session_id": "S1"})
        }));
        assert!(got.contains(&ProviderEvent::Reasoning("plan".into())));
        assert!(got.contains(&ProviderEvent::Message("Editing".into())));
        assert!(got.iter().any(|e| matches!(e, ProviderEvent::ToolFinished { id, ok: false, output, .. } if id == "c1" && output == "denied")));
        let cost: f64 = got
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::Usage {
                    cost_usd: Some(c), ..
                } => Some(*c),
                _ => None,
            })
            .sum();
        assert!(
            (cost - 0.05).abs() < 1e-9,
            "a new session bills from zero: {cost}"
        );
        assert!(got.contains(&ProviderEvent::Session {
            resume: json!({"session_id": "S1", "cost": 0.05})
        }));
    }

    #[tokio::test]
    async fn a_resumed_session_skips_the_instructions() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let resume = read(&mut lines).await;
            assert_eq!(resume["method"], "session/resume");
            assert_eq!(resume["params"]["sessionId"], "S0");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": resume["id"], "result": {}}),
            )
            .await;
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["params"]["sessionId"], "S0");
            assert_eq!(prompt["params"]["prompt"][0]["text"], "hi");
            send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "cancelled"}})).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut s = spec(Some(json!({"session_id": "S0"})));
        s.model = None;
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &s,
            gate,
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Interrupted);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn an_agent_without_resume_loads_its_session_and_the_replay_is_dropped() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let load = read(&mut lines).await;
            assert_eq!(load["method"], "session/load");
            assert_eq!(load["params"]["sessionId"], "S0");
            let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            send(&mut w, note(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old question"}}))).await;
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old answer"}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": load["id"], "result": {}}),
            )
            .await;
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["params"]["sessionId"], "S0");
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "new answer"}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut s = spec(Some(json!({"session_id": "S0"})));
        s.model = None;
        let load_only = json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}});
        let end = drive(
            &peer,
            &mut incoming,
            &load_only,
            agent("opencode").unwrap(),
            &s,
            gate,
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        let mut said = String::new();
        while let Ok(e) = rx.try_recv() {
            if let ProviderEvent::TextDelta(t) | ProviderEvent::Message(t) = e {
                said.push_str(&t);
            }
        }
        assert!(said.contains("new answer"), "{said}");
        assert!(
            !said.contains("old answer"),
            "the replay is not said again: {said}"
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn auth_required_names_the_way_in() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let new = read(&mut lines).await;
            send(&mut w, json!({"jsonrpc": "2.0", "id": new["id"], "error": {"code": -32000, "message": "Authentication required"}})).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let err = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("grok").unwrap(),
            &spec(None),
            gate,
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(err.class, ErrorClass::Auth);
        assert!(err.message.contains("Grok"), "{err}");
        server.await.unwrap();
    }

    async fn resume_fails_with(code: i64, message: &'static str) -> ProviderError {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let resume = read(&mut lines).await;
            assert_eq!(resume["method"], "session/resume");
            send(&mut w, json!({"jsonrpc": "2.0", "id": resume["id"], "error": {"code": code, "message": message}})).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let err = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            gate,
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap_err();
        server.await.unwrap();
        err
    }

    #[tokio::test]
    async fn only_a_missing_session_is_a_lost_conversation() {
        let lost = resume_fails_with(-32603, "Session S0 not found").await;
        assert_eq!(lost.class, ErrorClass::SessionLost);
        let coded = resume_fails_with(RpcError::NOT_FOUND, "Resource").await;
        assert_eq!(coded.class, ErrorClass::SessionLost);
        let other = resume_fails_with(-32603, "Internal error: disk full").await;
        assert_ne!(other.class, ErrorClass::SessionLost);
        assert!(other.message.contains("disk full"), "{other}");
    }

    struct Undecided;

    #[async_trait::async_trait]
    impl PermissionGate for Undecided {
        async fn decide(&self, _r: PermissionRequest) -> PermissionDecision {
            std::future::pending().await
        }
    }

    #[tokio::test]
    async fn a_stop_answers_a_pending_permission_as_cancelled() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let new = read(&mut lines).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1"}}),
            )
            .await;
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            send(&mut w, json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
                "sessionId": "S1",
                "toolCall": {"toolCallId": "c1", "title": "Run ls", "kind": "execute"},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
            }}))
            .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            stop.cancel();
            assert_eq!(read(&mut lines).await["method"], "session/cancel");
            let answer = read(&mut lines).await;
            assert_eq!(answer["id"], 5);
            assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
            send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "cancelled"}})).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut s = spec(None);
        s.model = None;
        let mut opened = Opened::default();
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &s,
            Arc::new(Undecided),
            &tx,
            &cancel,
            None,
            &mut opened,
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Interrupted);
        assert!(
            opened.stop_answered,
            "an answered stop keeps the agent for the next turn"
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_stop_while_the_session_opens_sends_no_prompt() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let server = tokio::spawn(async move {
            let (r, _w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            assert_eq!(read(&mut lines).await["method"], "session/new");
            stop.cancel();
            let next = tokio::time::timeout(Duration::from_millis(300), lines.next_line()).await;
            assert!(next.is_err(), "nothing follows a stop: {next:?}");
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut opened = Opened::default();
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("opencode").unwrap(),
            &spec(None),
            gate,
            &tx,
            &cancel,
            None,
            &mut opened,
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Interrupted);
        assert!(
            !opened.stop_answered,
            "a stop before the prompt leaves the agent mid-request"
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn what_the_agent_asks_while_the_session_opens_is_answered() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let new = read(&mut lines).await;
            assert_eq!(new["method"], "session/new");
            send(&mut w, json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                "sessionId": "S1",
                "toolCall": {"toolCallId": "c0", "title": "Edit a.rs", "kind": "edit", "locations": [{"path": "a.rs"}]},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
            }}))
            .await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": 8, "method": "fs/read_text_file", "params": {}}),
            )
            .await;
            let mut answers = vec![];
            for _ in 0..2 {
                let a = tokio::time::timeout(Duration::from_secs(5), read(&mut lines))
                    .await
                    .expect("answered while the session opens, not left hanging");
                answers.push(a);
            }
            answers.sort_by_key(|a| a["id"].as_i64());
            assert_eq!(answers[0]["result"]["outcome"]["optionId"], "yes");
            assert_eq!(answers[1]["error"]["code"], -32601);
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1"}}),
            )
            .await;
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut s = spec(None);
        s.model = None;
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent("antigravity").unwrap(),
            &s,
            gate.clone(),
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap();
        assert_eq!(end, TurnEnd::Completed);
        server.await.unwrap();
        assert_eq!(gate.1.lock().unwrap().len(), 1, "the gate decided it");
    }

    #[test]
    fn opencode_counts_each_provider_once() {
        let opencode = agent("opencode").unwrap();
        let out = "anthropic/claude-sonnet-4-5\nopenai/gpt-5\nanthropic/claude-opus-4-1\n";
        let s = opencode_read(out, opencode);
        assert_eq!(s.state, State::Ready);
        assert_eq!(s.models.len(), 3);
        assert_eq!(s.account.as_deref(), Some("2 providers connected"));
        assert_eq!(opencode_read("", opencode).state, State::SignedOut);
    }

    #[tokio::test]
    #[ignore = "needs OpenCode installed and signed in"]
    async fn opencode_live_lists_models_with_image_support() {
        let opencode = agent("opencode").unwrap();
        let program = process::resolve("opencode").expect("opencode on PATH");
        let s = opencode_status(&program, opencode, &AgentEnv::default()).await;
        assert_eq!(s.state, State::Ready, "{}", s.hint);
        for m in &s.models {
            println!("{} images={:?}", m.id, m.images);
        }
        assert!(
            s.models.iter().all(|m| m.images.is_some()),
            "verbose gives every model's input kinds"
        );
    }

    #[test]
    fn opencode_verbose_says_which_models_see_images() {
        let opencode = agent("opencode").unwrap();
        let out = concat!(
            "opencode/beam-free\n{\n",
            "  \"id\": \"beam-free\",\n",
            "  \"api\": {\"npm\": \"@ai-sdk/openai-compatible\"},\n",
            "  \"capabilities\": {\"input\": {\"text\": true, \"image\": false}}\n}\n",
            "anthropic/claude-sonnet-4-5\n{\n",
            "  \"capabilities\": {\"input\": {\"image\": true}}\n}\n",
        );
        let s = opencode_read(out, opencode);
        let seen: Vec<_> = s.models.iter().map(|m| (m.id.as_str(), m.images)).collect();
        assert_eq!(
            seen,
            [
                ("opencode/beam-free", Some(false)),
                ("anthropic/claude-sonnet-4-5", Some(true))
            ]
        );
    }

    #[test]
    fn grok_models_output_reads_sign_in_and_models() {
        let grok = agent("grok").unwrap();
        let out = "You are logged in with grok.com.\n\nDefault model: grok-4.6\n\nAvailable models:\n  * grok-4.6 (default)\n  - grok-4.5\n";
        let s = grok_read(out, grok);
        assert_eq!(s.state, State::Ready);
        let ids: Vec<(&str, bool)> = s
            .models
            .iter()
            .map(|m| (m.id.as_str(), m.is_default))
            .collect();
        assert_eq!(ids, vec![("grok-4.6", true), ("grok-4.5", false)]);

        let refreshed = format!("Token expired, not logged in; refreshing…\n{out}");
        assert_eq!(
            grok_read(&refreshed, grok).state,
            State::Ready,
            "a refresh on the way is not a sign-out"
        );
        assert_eq!(
            grok_read("You are not logged in. Run `grok login`.\n", grok).state,
            State::SignedOut
        );
        let odd = grok_read("error: network unreachable\n", grok);
        assert_eq!(odd.state, State::Error);
        assert!(odd.hint.contains("network unreachable"), "{}", odd.hint);
    }

    #[test]
    fn a_permission_prompt_ended_after_its_call_ran_is_no_failure() {
        assert!(tool_ok("completed", ""));
        assert!(tool_ok(
            "failed",
            "Tool call was approved but never executed."
        ));
        assert!(!tool_ok("failed", "denied"));
        assert!(!tool_ok("in_progress", ""));
    }

    #[test]
    fn cursor_status_reads_its_json() {
        let cursor = agent("cursor").unwrap();
        let out = "{\n  \"status\": \"unauthenticated\",\n  \"isAuthenticated\": false,\n  \"message\": \"Not logged in\"\n}\n";
        assert_eq!(cursor_read(out, cursor).state, State::SignedOut);
        let signed =
            r#"{"status":"authenticated","isAuthenticated":true,"userInfo":{"email":"a@b.c"}}"#;
        let s = cursor_read(&format!("update available\n{signed}\n"), cursor);
        assert_eq!(s.state, State::Ready);
        assert_eq!(s.account.as_deref(), Some("a@b.c"));
        assert_eq!(cursor_read("boom", cursor).state, State::Error);
    }

    #[test]
    fn models_come_from_the_session_or_its_model_option() {
        let listed = json!({"models": {
            "availableModels": [
                {"modelId": "gemini-3.8-flash-high", "name": "Gemini 3.8 Flash (High)"},
                {"modelId": "gemini-pro-agent", "name": "Gemini 3.1 Pro (High)"}
            ],
            "currentModelId": "gemini-pro-agent"
        }});
        let got = session_models(&listed);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].name, "Gemini 3.1 Pro (High)");
        assert!(got[1].is_default && !got[0].is_default);

        let option = json!({"configOptions": [
            {"id": "mode", "options": [{"value": "yolo"}]},
            {"id": "model", "currentValue": "b", "options": [{"value": "a", "name": "A"}, {"value": "b"}]}
        ]});
        let got = session_models(&option);
        assert_eq!(
            got.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["A", "b"]
        );
        assert!(got[1].is_default);
        assert!(session_models(&json!({"sessionId": "S"})).is_empty());
    }

    #[test]
    fn a_missing_model_cache_is_not_stale() {
        // Nothing on disk: the empty list already learns through the warm
        // path, so there is nothing for the staleness check to schedule.
        assert!(!cache_stale("no-such-agent-for-staleness-test"));
    }

    #[test]
    fn an_older_server_counts_as_outdated() {
        assert!(setup::version_key("1.3.0") < setup::version_key(setup::ANTIGRAVITY_VERSION));
        assert_eq!(setup::ANTIGRAVITY_VERSION, "1.4.0");
    }

    #[test]
    fn antigravity_sign_in_is_the_auth_type_it_saved() {
        assert_eq!(
            gemini_auth_type(&json!({"auth": {"type": "oauth-personal"}})).as_deref(),
            Some("oauth-personal")
        );
        assert_eq!(
            gemini_auth_type(&json!({"security": {"auth": {"selectedType": "gemini-api-key"}}}))
                .as_deref(),
            Some("gemini-api-key")
        );
        assert_eq!(gemini_auth_type(&json!({"auth": {"type": ""}})), None);
        assert_eq!(gemini_auth_type(&json!({})), None);
    }

    #[test]
    fn an_allow_is_one_action_and_never_a_standing_grant() {
        let always = json!({"optionId": "always", "kind": "allow_always", "name": "Always"});
        let once = json!({"optionId": "once", "kind": "allow_once", "name": "Once"});
        let no = json!({"optionId": "no", "kind": "reject_once", "name": "No"});
        let all = [always.clone(), once, no.clone()];
        assert_eq!(
            option_for(&all, &PermissionDecision::Allow).as_deref(),
            Some("once")
        );
        assert_eq!(
            option_for(&all, &PermissionDecision::Deny("no".into())).as_deref(),
            Some("no")
        );
        let standing_only = [always.clone(), no];
        assert_eq!(
            option_for(&standing_only, &PermissionDecision::Allow).as_deref(),
            Some("no")
        );
        assert_eq!(option_for(&[always], &PermissionDecision::Allow), None);
    }

    async fn live_turn<F, Fut>(
        agent_id: &str,
        spec: TurnSpec,
        commands: Vec<String>,
        gate: Arc<Gate>,
        other_end: F,
    ) -> (Result<TurnEnd, ProviderError>, Vec<ProviderEvent>)
    where
        F: FnOnce(
                tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
                tokio::io::WriteHalf<tokio::io::DuplexStream>,
            ) -> Fut
            + Send
            + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, w) = tokio::io::split(theirs);
            other_end(BufReader::new(r).lines(), w).await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let end = drive(
            &peer,
            &mut incoming,
            &init(),
            agent(agent_id).unwrap(),
            &spec,
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({"sessionId": "S0"}),
                model: spec.model.clone(),
                commands,
            }),
            &mut Opened::default(),
        )
        .await;
        server.abort();
        drop(tx);
        let mut got = vec![];
        while let Some(e) = rx.recv().await {
            got.push(e);
        }
        (end, got)
    }

    fn gate() -> Arc<Gate> {
        Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ))
    }

    #[tokio::test]
    async fn grok_compacts_when_asked_and_says_how_much() {
        let mut spec = spec(Some(json!({"session_id": "S0"})));
        spec.model = None;
        spec.compact = true;
        spec.prompt = "the API shape".into();
        let (end, got) = live_turn("grok", spec, vec![], gate(), |mut lines, mut w| async move {
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact the API shape");
            send(&mut w, json!({"jsonrpc": "2.0", "method": "_x.ai/session_notification", "params": {"sessionId": "S0", "update": {
                "sessionUpdate": "auto_compact_completed", "tokens_before": 90000, "tokens_after": 12000
            }}})).await;
            send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})).await;
        })
        .await;
        assert_eq!(end.unwrap(), TurnEnd::Completed);
        assert!(got.contains(&ProviderEvent::Compacted {
            before: Some(90_000),
            after: Some(12_000)
        }));
    }

    #[tokio::test]
    async fn an_agent_that_lists_no_compact_cannot_be_asked_to() {
        let mut spec = spec(Some(json!({"session_id": "S0"})));
        spec.compact = true;
        let (end, _) = live_turn(
            "cursor",
            spec.clone(),
            vec!["review".into()],
            gate(),
            |_l, _w| async {},
        )
        .await;
        assert_eq!(end.unwrap_err().class, ErrorClass::Unsupported);
        let (end, _) = live_turn("cursor", spec, vec!["compact".into()], gate(), |mut lines, mut w| async move {
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact hi");
            send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})).await;
        })
        .await;
        assert_eq!(end.unwrap(), TurnEnd::Completed);
    }

    #[tokio::test]
    async fn a_permission_ask_names_the_tool_the_call_started_as() {
        let gate = gate();
        let (end, _) = live_turn("grok", spec(Some(json!({"session_id": "S0"}))), vec![], gate.clone(), |mut lines, mut w| async move {
            let prompt = read(&mut lines).await;
            let update = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            send(&mut w, update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "image_gen", "kind": "other", "rawInput": {"prompt": "an apple"}}))).await;
            send(&mut w, json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
                "sessionId": "S0",
                "toolCall": {"toolCallId": "c1", "title": "An apple on white", "kind": "other", "rawInput": {"prompt": "an apple"}},
                "options": [{"optionId": "yes", "kind": "allow_once"}]
            }})).await;
            let answer = read(&mut lines).await;
            assert_eq!(answer["result"]["outcome"]["optionId"], "yes");
            send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})).await;
        })
        .await;
        assert_eq!(end.unwrap(), TurnEnd::Completed);
        let asked = gate.1.lock().unwrap();
        assert_eq!(asked[0].tool, "other");
        assert_eq!(asked[0].name, "image_gen");
    }

    const STREAM_ERROR: &str = r#"timestamp=2026-10-31T13:00:42.545Z level=ERROR run=0c1778f0 message="stream error" providerID=opencode modelID=big-pickle session.id=S0 small=false agent=build mode=primary error.error="AI_APICallError: Free usage limit reached. Subscribe to keep going: https://opencode.ai/go""#;
    const TITLE_ERROR: &str = r#"timestamp=2026-10-31T13:00:43.000Z level=ERROR run=0c1778f0 message="stream error" providerID=opencode modelID=nano session.id=S0 small=true agent=title mode=primary error.error="AI_APICallError: Insufficient account funds""#;
    const MOVED_ON: &str = "timestamp=2026-10-31T13:00:50.000Z level=INFO run=0c1778f0 message=loop session.id=S0 step=2";

    fn log_with(name: &str, lines: &[&str]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("parzi-oc-{name}-{}.log", std::process::id()));
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    #[test]
    fn a_logged_error_reads_as_what_went_wrong() {
        assert_eq!(
            logged_error(STREAM_ERROR).unwrap(),
            "Free usage limit reached. Subscribe to keep going: https://opencode.ai/go"
        );
        assert_eq!(logged_error(MOVED_ON), None);
        let bare = r#"level=ERROR message="stream error" session.id=S0 small=false"#;
        assert!(logged_error(bare).unwrap().contains("not saying why"));
    }

    #[test]
    fn only_the_session_s_own_work_counts_in_the_log() {
        let path = log_with("own", &[STREAM_ERROR, TITLE_ERROR]);
        assert_eq!(last_log_line(&path, "S0").as_deref(), Some(STREAM_ERROR));
        assert_eq!(last_log_line(&path, "other"), None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(last_log_line(&path, "S0"), None, "no log, no opinion");
    }

    #[tokio::test]
    async fn an_error_it_recovers_from_is_not_a_failure() {
        let path = log_with("recovers", &[STREAM_ERROR]);
        let mut watch = LoggedFailure::new(path.clone(), "S0");
        assert_eq!(
            watch.check().await,
            None,
            "first sight only starts the clock"
        );
        std::fs::write(&path, format!("{STREAM_ERROR}\n{MOVED_ON}\n")).unwrap();
        tokio::time::sleep(LOG_STUCK_AFTER * 2).await;
        assert_eq!(watch.check().await, None);
        assert!(watch.seen.is_none(), "moving on clears the clock");
        std::fs::remove_file(&path).unwrap();
    }

    fn silent_log() -> Option<PathBuf> {
        Some(std::env::temp_dir().join(format!("parzi-oc-silent-{}.log", std::process::id())))
    }

    #[tokio::test]
    async fn post_usage_stall_flushes_reply_and_marks_connection_stalled() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "All done."}}))).await;
            send(
                &mut w,
                note(json!({"sessionUpdate": "usage_update", "used": 289000, "size": 1000000})),
            )
            .await;
            // Never answer session/prompt; wait for cancel notification.
            let cancel = read(&mut lines).await;
            assert_eq!(cancel["method"], "session/cancel");
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut opened = Opened::default();
        let res = drive(
            &peer,
            &mut incoming,
            &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
            agent("antigravity").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            Arc::new(Gate(
                PermissionDecision::Allow,
                std::sync::Mutex::new(vec![]),
            )),
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({}),
                model: None,
                commands: vec![],
            }),
            &mut opened,
        )
        .await;
        assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
        assert!(
            opened.stalled,
            "stalled turn must not park connection for reuse"
        );
        let mut got = vec![];
        while let Ok(e) = rx.try_recv() {
            got.push(e);
        }
        assert!(
            got.iter()
                .any(|e| matches!(e, ProviderEvent::Message(m) if m == "All done.")),
            "reply should be flushed: {got:?}"
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_read_left_open_does_not_hold_a_written_reply() {
        // Antigravity reports its view_file calls finished only when the
        // prompt ends. When it then wedges after the reply, the open read
        // must not keep the turn alive until the idle cap.
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            send(&mut w, note(json!({"sessionUpdate": "tool_call", "toolCallId": "v1", "title": "Running view_file", "status": "in_progress"}))).await;
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "The file says hello."}}))).await;
            send(
                &mut w,
                note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200_000})),
            )
            .await;
            let cancel = read(&mut lines).await;
            assert_eq!(cancel["method"], "session/cancel");
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut opened = Opened::default();
        let res = tokio::time::timeout(
            POST_USAGE_SETTLE * 20,
            drive(
                &peer,
                &mut incoming,
                &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
                agent("antigravity").unwrap(),
                &spec(Some(json!({"session_id": "S0"}))),
                Arc::new(Gate(
                    PermissionDecision::Allow,
                    std::sync::Mutex::new(vec![]),
                )),
                &tx,
                &CancellationToken::new(),
                Some(Reused {
                    sid: "S0".into(),
                    session: json!({}),
                    model: None,
                    commands: vec![],
                }),
                &mut opened,
            ),
        )
        .await
        .expect("the turn should settle, not wait for the idle cap");
        assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
        assert!(opened.stalled);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn post_usage_settle_waits_while_tool_is_still_running() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Running check."}}))).await;
            send(&mut w, note(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "shell", "status": "in_progress"}))).await;
            send(
                &mut w,
                note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200000})),
            )
            .await;
            tokio::time::sleep(POST_USAGE_SETTLE + Duration::from_millis(80)).await;
            send(&mut w, note(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "rawOutput": "ok"}))).await;
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Finished."}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut opened = Opened::default();
        let res = drive(
            &peer,
            &mut incoming,
            &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
            agent("antigravity").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            Arc::new(Gate(
                PermissionDecision::Allow,
                std::sync::Mutex::new(vec![]),
            )),
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({}),
                model: None,
                commands: vec![],
            }),
            &mut opened,
        )
        .await;
        assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
        assert!(!opened.stalled, "open tool must prevent premature settle");
        let mut got = vec![];
        while let Ok(e) = rx.try_recv() {
            got.push(e);
        }
        assert!(got
            .iter()
            .any(|e| matches!(e, ProviderEvent::Message(m) if m == "Finished.")));
        server.await.unwrap();
    }

    /// Antigravity's own traffic, as probed: the subagent call reports done at
    /// once, the agent says it is waiting and reports usage, then goes quiet
    /// while its subagents think; or it sends a command to the background and
    /// narrates while it runs. Neither silence is a wedge.
    async fn quiet_while_working(lead: Vec<Value>) -> (Result<TurnEnd, ProviderError>, Opened) {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
            for u in lead {
                send(&mut w, note(u)).await;
            }
            send(
                &mut w,
                note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200000})),
            )
            .await;
            tokio::time::sleep(POST_USAGE_SETTLE * 3).await;
            send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Both are done."}}))).await;
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut opened = Opened::default();
        let res = drive(
            &peer,
            &mut incoming,
            &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
            agent("antigravity").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            Arc::new(Gate(
                PermissionDecision::Allow,
                std::sync::Mutex::new(vec![]),
            )),
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({}),
                model: None,
                commands: vec![],
            }),
            &mut opened,
        )
        .await;
        server.await.unwrap();
        (res, opened)
    }

    #[tokio::test]
    async fn waiting_on_its_own_subagents_is_not_a_wedge() {
        let (res, opened) = quiet_while_working(vec![
            json!({"sessionUpdate": "tool_call", "toolCallId": "s1", "title": "Run invoke_subagent?", "kind": "other", "status": "pending",
                   "rawInput": {"Subagents": [{"Prompt": "a"}, {"Prompt": "b"}]}}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "s1", "status": "completed", "rawOutput": "Launch subagents"}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Started two subagents; waiting for both."}}),
        ])
        .await;
        assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
        assert!(
            !opened.stalled,
            "the turn waits for the subagents instead of killing them"
        );
    }

    #[tokio::test]
    async fn a_command_running_in_the_background_holds_the_turn() {
        let (res, opened) = quiet_while_working(vec![
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "scripts/test.sh e2e", "kind": "execute", "status": "pending",
                   "rawInput": {"CommandLine": "scripts/test.sh e2e", "WaitMsBeforeAsync": 5000}}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Updated the tests; running them now."}}),
        ])
        .await;
        assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
        assert!(
            !opened.stalled,
            "narrating while a command runs does not end the turn"
        );
    }

    #[tokio::test]
    async fn an_agent_silent_after_a_logged_error_ends_the_turn_with_that_error() {
        std::fs::write(silent_log().unwrap(), format!("{STREAM_ERROR}\n")).unwrap();
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        // It takes the prompt and never answers, as OpenCode does on a used-up quota.
        let server = tokio::spawn(async move {
            let (r, w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["method"], "session/prompt");
            let _ = lines.next_line().await;
            drop(w);
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut opencode = agent("opencode").unwrap();
        opencode.error_log = silent_log;
        let spec = spec(Some(json!({"session_id": "S0"})));
        let failed = drive(
            &peer,
            &mut incoming,
            &init(),
            opencode,
            &spec,
            gate,
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({"sessionId": "S0"}),
                model: None,
                commands: vec![],
            }),
            &mut Opened::default(),
        )
        .await
        .unwrap_err();
        assert!(
            failed
                .message
                .starts_with("OpenCode stopped: Free usage limit reached"),
            "{}",
            failed.message
        );
        drop(peer);
        server.abort();
        std::fs::remove_file(silent_log().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_model_it_will_not_switch_to_stops_the_turn_before_the_prompt() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let new = read(&mut lines).await;
            assert_eq!(new["method"], "session/new");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": new["id"], "result": {
                    "sessionId": "S1",
                    "configOptions": [{"id": "model", "currentValue": "opencode/big-pickle"}],
                }}),
            )
            .await;
            let set = read(&mut lines).await;
            assert_eq!(set["method"], "session/set_config_option");
            send(&mut w, json!({"jsonrpc": "2.0", "id": set["id"], "error": {"code": -32602, "message": "unknown model"}})).await;
            // The turn ends here: nothing more arrives, and certainly no prompt.
            let more = tokio::time::timeout(Duration::from_millis(200), lines.next_line()).await;
            assert!(more.map_or(true, |line| line.unwrap_or(None).is_none()));
        });
        let (r, w) = tokio::io::split(ours);
        let (peer, mut incoming) = Peer::start("Test", r, w);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut spec = spec(None);
        spec.model = Some("opencode-go/muse".into());
        let mut opencode = agent("opencode").unwrap();
        opencode.error_log = nowhere;
        let failed = drive(
            &peer,
            &mut incoming,
            &init(),
            opencode,
            &spec,
            gate,
            &tx,
            &CancellationToken::new(),
            None,
            &mut Opened::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(failed.class, ErrorClass::BadRequest);
        assert!(
            failed
                .message
                .contains("would not switch to opencode-go/muse, so nothing ran"),
            "{}",
            failed.message
        );
        drop(peer);
        drop(incoming);
        server.await.unwrap();
    }

    #[tokio::test]
    #[ignore = "needs OpenCode installed with its free model out of quota"]
    async fn opencode_live_says_why_a_used_up_model_went_silent() {
        let provider = Acp::new(agent("opencode").unwrap(), "", Billing::ApiKey);
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        ));
        let mut spec = spec(None);
        spec.prompt = "Reply with the single word: ok".into();
        spec.cwd = std::env::temp_dir();
        let failed = provider
            .run_turn(spec, gate, tx, CancellationToken::new())
            .await
            .unwrap_err();
        println!("{:?}: {}", failed.class, failed.message);
        assert!(
            failed.message.starts_with("OpenCode stopped: "),
            "{}",
            failed.message
        );
    }

    #[tokio::test]
    #[ignore = "needs Antigravity installed and signed in"]
    async fn antigravity_live_keeps_the_agent_after_a_stop() {
        let provider = Acp::new(agent("antigravity").unwrap(), "", Billing::Subscription);
        let gate = Arc::new(Gate(
            PermissionDecision::Deny("no tools in this check".into()),
            std::sync::Mutex::new(vec![]),
        ));
        let mut first = spec(None);
        first.model = None;
        first.tools = None;
        first.cwd = std::env::temp_dir();
        first.prompt = "Write a 2000-word essay about rivers. No tools.".into();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let watch = tokio::spawn(async move {
            let mut sid = None;
            let mut text = 0;
            while let Some(e) = rx.recv().await {
                match e {
                    ProviderEvent::Session { resume } => {
                        sid = resume["session_id"].as_str().map(str::to_string);
                    }
                    ProviderEvent::TextDelta(_) => {
                        text += 1;
                        if text == 3 {
                            stop.cancel();
                        }
                    }
                    _ => {}
                }
            }
            sid
        });
        let end = provider
            .run_turn(first, gate.clone(), tx, cancel)
            .await
            .unwrap();
        assert_eq!(end, TurnEnd::Interrupted);
        let sid = watch.await.unwrap().expect("a session id");
        let program = provider.program().unwrap();
        assert!(
            LIVE.lock()
                .unwrap()
                .iter()
                .any(|l| l.program == program && l.sid == sid),
            "the stopped agent is kept for the next turn"
        );
        let mut next = spec(Some(json!({"session_id": sid})));
        next.model = None;
        next.tools = None;
        next.cwd = std::env::temp_dir();
        next.prompt = "Reply with the single word: ok".into();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let t = std::time::Instant::now();
        let end = provider
            .run_turn(next, gate, tx, CancellationToken::new())
            .await
            .unwrap();
        let mut reply = String::new();
        while let Ok(e) = rx.try_recv() {
            if let ProviderEvent::TextDelta(piece) = e {
                reply.push_str(&piece);
            }
        }
        println!("next turn {end:?} in {:?}: {reply:?}", t.elapsed());
        assert_eq!(end, TurnEnd::Completed);
        // What the next message cost before: a new agent loading the conversation.
        drop_parked();
        let mut cold = spec(Some(json!({"session_id": sid})));
        cold.model = None;
        cold.tools = None;
        cold.prompt = "Reply with the single word: ok".into();
        let (tx, _rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Gate(
            PermissionDecision::Deny("no tools in this check".into()),
            std::sync::Mutex::new(vec![]),
        ));
        let t = std::time::Instant::now();
        let end = provider
            .run_turn(cold, gate, tx, CancellationToken::new())
            .await
            .unwrap();
        println!("same turn on a new agent {end:?} in {:?}", t.elapsed());
        drop_parked();
    }
}
