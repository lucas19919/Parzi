use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use parzi_core::config::Billing;

use crate::billing;
use crate::jsonrpc::{Peer, RpcError};
use crate::process::{self, Proc};
use crate::setup;
use crate::types::{
    or_cancel, tail, ErrorClass, EventTx, PermissionGate, Provider, ProviderError, ProviderEvent,
    ProviderStatus, State, TurnEnd, TurnSpec, UsageWindow, INSTALL_HINT,
};

mod agents;
mod log_watch;
mod models;
mod pool;
mod probes;
mod turn;
mod unpacked;
mod updates;

pub use agents::agent;
pub use models::cached_models;
pub use pool::{drop_live_in, drop_parked};

use agents::{custom_agent, newest};
use models::{
    cache_stale, collapse_variants, default_efforts, remember_models, session_models, variant_for,
};
use pool::{
    can_resume, is_live, is_warm, park, park_live, take_live, take_warm, Conn, Live, Opened,
    Reused, WARMING,
};
use probes::{cursor_status, gemini_status, grok_status, opencode_status, remember_gemini_auth};
use turn::drive;

const SIGN_IN_WAIT: Duration = Duration::from_secs(300);
/// An agent that starts slowly takes about a minute. Past `START_SLOW` the
/// thread says so; past `START_LIMIT` it is not coming.
const START_SLOW: Duration = Duration::from_secs(75);
const START_LIMIT: Duration = Duration::from_secs(150);
const START_AGAIN: Duration = Duration::from_millis(700);
const QUIT_EARLY: Duration = Duration::from_secs(20);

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
    /// Kept running between turns: starting it, or opening a conversation, takes seconds.
    slow_start: bool,
    /// Unpacks itself at every start, so Parzi keeps an unpacked copy.
    unpacks: bool,
    /// What must be in place before it starts.
    prepare: fn() -> std::io::Result<()>,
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

pub struct Acp {
    agent: Agent,
    binary: String,
    billing: Billing,
}

/// Why an agent's program did not come up.
struct NoStart {
    error: ProviderError,
    timed_out: bool,
}

impl NoStart {
    fn message(&self) -> &str {
        &self.error.message
    }
}

impl From<ProviderError> for NoStart {
    fn from(error: ProviderError) -> Self {
        Self {
            error,
            timed_out: false,
        }
    }
}

impl From<NoStart> for ProviderError {
    fn from(no: NoStart) -> Self {
        no.error
    }
}

impl Acp {
    pub fn new(agent: Agent, binary: &str, billing: Billing) -> Self {
        Self {
            agent: newest(agent, binary),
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

    /// Starts the agent, from its unpacked copy when it has one.
    async fn open(&self, program: &Path, cwd: &Path) -> Result<Conn, ProviderError> {
        if !self.agent.unpacks {
            return self.start(program, cwd, vec![]).await.map_err(Into::into);
        }
        if let Some(env) = unpacked::env(self.agent.id, program) {
            match self.start(program, cwd, env).await {
                Ok(conn) => return Ok(conn),
                Err(e) => {
                    tracing::warn!(
                        provider = self.agent.id,
                        "its unpacked copy did not start: {}",
                        e.message()
                    );
                    // Too slow is the computer's doing; anything else, the copy's.
                    if !e.timed_out {
                        unpacked::forget(self.agent.id, program);
                    }
                }
            }
        }
        let conn = self.start(program, cwd, vec![]).await?;
        let acp = Acp::new(self.agent, &self.binary, self.billing);
        unpacked::make(acp, program.to_path_buf());
        Ok(conn)
    }

    async fn start(
        &self,
        program: &Path,
        cwd: &Path,
        with: Vec<(String, String)>,
    ) -> Result<Conn, NoStart> {
        let args: Vec<String> = self.agent.args.iter().map(|a| (*a).to_string()).collect();
        let mut env = billing::agent_env(self.agent.id, self.billing);
        env.set.extend((self.agent.env)());
        env.set.extend(with);
        (self.agent.prepare)().map_err(|e| {
            ProviderError::process(format!("{} could not be set up: {e}", self.agent.name))
        })?;
        let began = std::time::Instant::now();
        let mut proc = Proc::spawn(program, &args, cwd, &env).map_err(|e| {
            ProviderError::process(process::start_error(self.agent.name, program, &e))
        })?;
        let (Some(stdin), Some(stdout)) = (proc.child.stdin.take(), proc.child.stdout.take())
        else {
            proc.kill().await;
            return Err(ProviderError::process(format!(
                "{} started without stdio",
                self.agent.name
            ))
            .into());
        };
        let (peer, incoming) = Peer::start(self.agent.name, stdout, stdin);
        let wait = if self.agent.slow_start {
            START_LIMIT
        } else {
            Duration::from_secs(60)
        };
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
            Ok(init) => {
                tracing::info!(
                    provider = self.agent.id,
                    took_ms = began.elapsed().as_millis() as u64,
                    "agent started"
                );
                Ok(Conn {
                    proc,
                    peer,
                    incoming,
                    init,
                })
            }
            Err(e) => {
                let error = ProviderError::process(format!(
                    "{} did not start: {e} {}",
                    self.agent.name,
                    tail(&proc.stderr(), 400)
                ));
                proc.kill().await;
                Err(NoStart {
                    error,
                    timed_out: e.code == RpcError::TIMEOUT,
                })
            }
        }
    }

    async fn connect(&self, program: &Path, cwd: &Path) -> Result<Conn, ProviderError> {
        if let Some(conn) = take_warm(program, cwd) {
            return Ok(conn);
        }
        let began = std::time::Instant::now();
        let first = match self.open(program, cwd).await {
            Err(e) if e.class == ErrorClass::Process && began.elapsed() < QUIT_EARLY => e,
            other => return other,
        };
        // It quit by itself and was asked nothing yet: often its files were busy for a moment.
        tracing::warn!(
            provider = self.agent.id,
            "starting again: {}",
            first.message
        );
        tokio::time::sleep(START_AGAIN).await;
        self.open(program, cwd).await
    }

    /// `connect` for a turn someone is watching: a start that drags on says so.
    async fn connect_for_turn(
        &self,
        program: &Path,
        cwd: &Path,
        events: &EventTx,
    ) -> Result<Conn, ProviderError> {
        let connect = self.connect(program, cwd);
        tokio::pin!(connect);
        if let Ok(done) = tokio::time::timeout(START_SLOW, &mut connect).await {
            return done;
        }
        let _ = events.send(ProviderEvent::Notice(format!(
            "{} is taking longer than usual to start. Still waiting.",
            self.agent.name
        )));
        connect.await
    }

    async fn release(&self, program: PathBuf, mut conn: Conn, reusable: bool) {
        if reusable && self.agent.slow_start {
            park(program, None, conn);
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

    /// Starts an agent ahead of a message, unless one is up already: a spare, or the one that
    /// holds this conversation (`sid`). Only a slow one starts before its folder is known.
    pub fn warm(&self, sid: Option<&str>, folder: Option<&Path>) {
        let Some(program) = self.program() else {
            return;
        };
        if sid.is_some_and(|sid| is_live(&program, sid)) {
            return;
        }
        if self.agent.slow_start {
            self.warm_up(program);
        } else if let Some(folder) = folder.filter(|f| f.is_dir()) {
            self.warm_in(program, folder.to_path_buf());
        }
    }

    fn warm_in(&self, program: PathBuf, folder: PathBuf) {
        if is_warm(&program, Some(&folder)) || WARMING.swap(true, Ordering::SeqCst) {
            return;
        }
        let acp = Acp::new(self.agent, &self.binary, self.billing);
        tokio::spawn(async move {
            if let Ok(conn) = acp.open(&program, &folder).await {
                park(program, Some(folder), conn);
            }
            WARMING.store(false, Ordering::SeqCst);
        });
    }

    fn warm_up(&self, program: PathBuf) {
        if is_warm(&program, None) || WARMING.swap(true, Ordering::SeqCst) {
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
            status.version = if self.agent.unpacks {
                setup::installed_version(&program)
            } else {
                setup::app_version(&program)
            };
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
            // Slow starters report the disk cache. Re-learn it in the background when it goes
            // stale so new models arrive on their own; the next refresh picks them up.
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
        let mut live =
            earlier.and_then(|sid| take_live(&program, sid, &spec.cwd, tools.as_deref()));
        let mut second_try = false;
        let (conn, opened, outcome) = loop {
            let (mut conn, reused) = match live.take() {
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
                    let start = self.connect_for_turn(&program, &spec.cwd, &events);
                    let Some(conn) = or_cancel(&cancel, start).await else {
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
                gate.clone(),
                &events,
                &cancel,
                reused,
                &mut opened,
            )
            .await;
            let e = match outcome {
                Err(e) if e.class == ErrorClass::Process => e,
                other => break (conn, opened, other),
            };
            // An agent that got stuck before it was handed the message has
            // done nothing yet, so a fresh one can take over.
            if !opened.prompted && !second_try && !cancel.is_cancelled() {
                second_try = true;
                tracing::warn!(provider = self.agent.id, "starting over: {}", e.message);
                conn.proc.kill().await;
                let _ = events.send(ProviderEvent::Notice(format!(
                    "{} got stuck while starting. Trying once more.",
                    self.agent.name
                )));
                continue;
            }
            let failed =
                ProviderError::process(format!("{} {}", e.message, tail(&conn.proc.stderr(), 600)));
            break (conn, opened, Err(failed));
        };
        // A stopped turn the agent answered leaves it idle with the whole conversation loaded.
        let reusable = match &outcome {
            Ok(TurnEnd::Completed) => !opened.stalled,
            Ok(TurnEnd::Interrupted) => opened.stop_answered,
            _ => false,
        };
        if reusable && !opened.sid.is_empty() && can_resume(&conn.init) {
            let l = Live {
                id: 0,
                program,
                sid: opened.sid,
                cwd: spec.cwd.clone(),
                tools,
                model: spec.model.clone().filter(|m| !m.is_empty()),
                session: opened.session,
                commands: opened.commands,
                conn,
            };
            park_live(l, self.agent.slow_start);
        } else {
            self.release(program, conn, reusable).await;
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
