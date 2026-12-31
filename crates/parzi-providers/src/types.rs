use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    Auth,
    RateLimit,
    Overloaded,
    ContextOverflow,
    BadRequest,
    Process,
    SessionLost,
    Unsupported,
    Unknown,
}

impl ErrorClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::RateLimit => "rate_limit",
            Self::Overloaded => "overloaded",
            Self::ContextOverflow => "context_overflow",
            Self::BadRequest => "bad_request",
            Self::Process => "process",
            Self::SessionLost => "session_lost",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderError {
    pub class: ErrorClass,
    pub message: String,
}

impl ProviderError {
    pub fn new(class: ErrorClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }

    pub fn sniffed(class: ErrorClass, message: impl Into<String>) -> Self {
        let message = message.into();
        let class = match class {
            ErrorClass::Unknown => sniff_class(&message).unwrap_or(ErrorClass::Unknown),
            c => c,
        };
        Self { class, message }
    }

    pub fn process(message: impl Into<String>) -> Self {
        Self::new(ErrorClass::Process, message)
    }
}

fn has_number(text: &str, n: &str) -> bool {
    text.match_indices(n).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + n.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_digit()) && !after.is_some_and(|c| c.is_ascii_digit())
    })
}

fn sniff_class(message: &str) -> Option<ErrorClass> {
    let m = message.to_lowercase();
    let has = |s: &[&str]| {
        s.iter().any(|w| {
            if w.bytes().all(|b| b.is_ascii_digit()) {
                has_number(&m, w)
            } else {
                m.contains(w)
            }
        })
    };
    if has(&[
        "rate limit",
        "rate_limit",
        "ratelimit",
        "429",
        "quota exceeded",
        "too many requests",
    ]) {
        Some(ErrorClass::RateLimit)
    } else if has(&[
        "not signed in",
        "unauthorized",
        "401",
        "403",
        "authentication required",
        "invalid api key",
    ]) {
        Some(ErrorClass::Auth)
    } else if has(&[
        "context window",
        "context_length",
        "too many tokens",
        "context overflow",
    ]) {
        Some(ErrorClass::ContextOverflow)
    } else if has(&[
        "overloaded",
        "over capacity",
        "503",
        "service unavailable",
        "try again later",
    ]) {
        Some(ErrorClass::Overloaded)
    } else {
        None
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    SignedOut,
    NotInstalled,
    Disabled,
    Error,
    Unchecked,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub label: String,
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// The models this window limits, as lowercase words a model id
    /// contains ("opus", "claude"); empty when it limits every model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
}

impl UsageWindow {
    #[must_use]
    pub fn spent(&self, now: u64) -> bool {
        self.used_percent >= 100.0 && self.resets_at.is_none_or(|t| t > now)
    }

    #[must_use]
    pub fn current(&self, now: u64) -> bool {
        self.resets_at.is_some_and(|t| t > now)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// One entry for a family the agent lists per effort ("Gemini 4 Neon
    /// (High)", "(Low)"): the turn runs `{id}-{effort}`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub variants: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub provider: String,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default)]
    pub hint: String,
    #[serde(default)]
    pub usage: Vec<UsageWindow>,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    #[serde(default)]
    pub gated: bool,
    pub checked_at: u64,
}

impl ProviderStatus {
    pub fn new(provider: &str, state: State, hint: impl Into<String>) -> Self {
        Self {
            provider: provider.to_string(),
            state,
            version: None,
            account: None,
            hint: hint.into(),
            usage: vec![],
            models: vec![],
            gated: false,
            checked_at: now_secs(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolServer {
    pub name: String,
    pub url: String,
    pub token: String,
    /// Parzi serves the shell in this session (shell.exec and the rest) and
    /// refuses the agent's own shell tools, so an agent that can hide those should.
    pub shell: bool,
}

#[derive(Debug, Clone)]
pub struct TurnSpec {
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub instructions: Option<String>,
    pub resume: Option<serde_json::Value>,
    pub prompt: String,
    pub images: Vec<PathBuf>,
    pub tools: Option<ToolServer>,
    pub compact: bool,
    /// Folders besides `cwd` that are the session's own: its scratch folder and its records.
    pub folders: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProviderEvent {
    Session {
        resume: serde_json::Value,
    },
    TextDelta(String),
    ReasoningDelta(String),
    Message(String),
    Reasoning(String),
    ToolStarted {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    ToolFinished {
        id: String,
        name: String,
        ok: bool,
        output: String,
    },
    Usage {
        input: u64,
        output: u64,
        cost_usd: Option<f64>,
    },
    Context {
        used: u64,
        limit: u64,
    },
    Limits(Vec<UsageWindow>),
    Notice(String),
    Compacted {
        before: Option<u64>,
        after: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Completed,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    pub id: String,
    pub tool: String,
    pub name: String,
    pub title: String,
    pub input: serde_json::Value,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Deny(String),
}

#[async_trait::async_trait]
pub trait PermissionGate: Send + Sync {
    async fn decide(&self, request: PermissionRequest) -> PermissionDecision;
}

pub type EventTx = mpsc::UnboundedSender<ProviderEvent>;

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;

    fn gated(&self) -> bool;

    fn slow_start(&self) -> bool {
        false
    }

    async fn status(&self) -> ProviderStatus;

    /// The plan's limits right now, read from the agent's own source (what its `/usage` or
    /// `/status` shows), without a full status check.
    async fn usage(&self) -> Option<Vec<UsageWindow>> {
        None
    }

    async fn run_turn(
        &self,
        spec: TurnSpec,
        gate: Arc<dyn PermissionGate>,
        events: EventTx,
        cancel: CancellationToken,
    ) -> Result<TurnEnd, ProviderError>;
}

pub(crate) const INSTALL_HINT: &str = "Install it from Providers in Settings.";
pub(crate) const LOGIN_HINT: &str = "Sign in from Providers in Settings.";

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn tail(text: &str, max: usize) -> String {
    let t = text.trim();
    let n = t.chars().count();
    if n <= max {
        return t.to_string();
    }
    let skip = n - max;
    format!("…{}", t.chars().skip(skip).collect::<String>())
}

pub(crate) async fn sleep_until(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

pub(crate) async fn or_cancel<T>(
    cancel: &CancellationToken,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        v = work => Some(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_match_only_as_whole_numbers() {
        let class = |m: &str| ProviderError::sniffed(ErrorClass::Unknown, m).class;
        assert_eq!(class("HTTP 429 Too Many"), ErrorClass::RateLimit);
        assert_eq!(class("status: 401."), ErrorClass::Auth);
        assert_eq!(class("upstream said 503"), ErrorClass::Overloaded);
        assert_eq!(class("request id 14290 failed"), ErrorClass::Unknown);
        assert_eq!(class("took 5030ms"), ErrorClass::Unknown);
        assert_eq!(class("line 4012"), ErrorClass::Unknown);
    }

    #[tokio::test]
    async fn a_stop_before_the_work_never_starts_it() {
        let cancel = CancellationToken::new();
        assert_eq!(or_cancel(&cancel, async { 1 }).await, Some(1));
        cancel.cancel();
        let started = std::sync::atomic::AtomicBool::new(false);
        let got = or_cancel(&cancel, async {
            started.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .await;
        assert!(got.is_none() && !started.load(std::sync::atomic::Ordering::SeqCst));
    }
}
