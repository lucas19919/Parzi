use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::process::{self, Proc};
use parzi_core::config::Billing;

use crate::billing::{agent_env, enforce, AgentEnv};
use crate::types::{
    tail, ErrorClass, EventTx, ModelInfo, PermissionGate, Provider, ProviderError, ProviderStatus,
    State, TurnEnd, TurnSpec, UsageWindow, INSTALL_HINT,
};

mod args;
mod link;
mod turn;
mod usage;

use args::{turn_args, TurnFiles};
use link::Link;
use turn::drive;
use usage::{oauth_token, plan_usage, UsageFetch};

pub const ID: &str = "claude";

pub struct Claude {
    binary: String,
    billing: Billing,
}

impl Claude {
    pub fn new(binary: &str, billing: Billing) -> Self {
        Self {
            binary: binary.to_string(),
            billing,
        }
    }

    fn program(&self) -> Option<PathBuf> {
        process::resolve(if self.binary.trim().is_empty() {
            "claude"
        } else {
            &self.binary
        })
    }
}

#[async_trait::async_trait]
impl Provider for Claude {
    fn id(&self) -> &'static str {
        ID
    }

    fn gated(&self) -> bool {
        true
    }

    async fn status(&self) -> ProviderStatus {
        let Some(program) = self.program() else {
            return ProviderStatus::new(ID, State::NotInstalled, "");
        };
        let version = process::first_line(&program, &["--version"])
            .await
            .map(|l| l.split_whitespace().next().unwrap_or(&l).to_string());
        let env = agent_env(ID, self.billing);
        let auth = process::output(&program, &["auth", "status"], 30, &env)
            .await
            .and_then(|out| first_json_object(&out));
        let mut status = match &auth {
            Some(a) if a.get("loggedIn").and_then(Value::as_bool) == Some(true) => {
                let mut s = ProviderStatus::new(ID, State::Ready, "");
                s.account = Some(account_label(a));
                s
            }
            Some(_) => ProviderStatus::new(ID, State::SignedOut, ""),
            None => ProviderStatus::new(
                ID,
                State::Error,
                "`claude auth status` gave no answer; check the Claude Code install.",
            ),
        };
        status.version = version;
        if status.state == State::Ready {
            match handshake(&program, &env).await {
                Ok(init) => {
                    status.models = models_from_init(&init);
                    settle_login(&mut status, &init);
                }
                Err(e) => status.hint = format!("Signed in, but the model list failed: {e}"),
            }
        }
        enforce(status, self.billing)
    }

    async fn usage(&self) -> Option<Vec<UsageWindow>> {
        if self.billing != Billing::Subscription {
            return None;
        }
        // An expired token is renewed by Claude Code itself, which a quick
        // `claude auth status` makes it do; Parzi never writes its sign-in.
        let mut refreshed = false;
        let token = match tokio::task::spawn_blocking(oauth_token)
            .await
            .ok()
            .flatten()
        {
            Some(t) => t,
            None => {
                refreshed = true;
                let program = self.program()?;
                let env = agent_env(ID, self.billing);
                let _ = process::output(&program, &["auth", "status"], 30, &env).await;
                tokio::task::spawn_blocking(oauth_token)
                    .await
                    .ok()
                    .flatten()?
            }
        };
        match tokio::task::spawn_blocking(move || plan_usage(&token))
            .await
            .ok()?
        {
            UsageFetch::Ok(windows) => Some(windows),
            UsageFetch::Unauthorized if !refreshed => {
                let program = self.program()?;
                let env = agent_env(ID, self.billing);
                let _ = process::output(&program, &["auth", "status"], 30, &env).await;
                let fresh = tokio::task::spawn_blocking(oauth_token)
                    .await
                    .ok()
                    .flatten()?;
                match tokio::task::spawn_blocking(move || plan_usage(&fresh))
                    .await
                    .ok()?
                {
                    UsageFetch::Ok(windows) => Some(windows),
                    UsageFetch::Unauthorized | UsageFetch::Unavailable => None,
                }
            }
            UsageFetch::Unauthorized | UsageFetch::Unavailable => None,
        }
    }

    async fn run_turn(
        &self,
        spec: TurnSpec,
        gate: Arc<dyn PermissionGate>,
        events: EventTx,
        cancel: CancellationToken,
    ) -> Result<TurnEnd, ProviderError> {
        let program = self.program().ok_or_else(|| {
            ProviderError::process(format!("Claude Code is not installed. {INSTALL_HINT}"))
        })?;
        if spec.compact && spec.resume.is_none() {
            return Err(ProviderError::new(
                ErrorClass::Unsupported,
                "Claude has no conversation here to compact",
            ));
        }
        if cancel.is_cancelled() {
            return Ok(TurnEnd::Interrupted);
        }
        process::existing_folder(&spec.cwd)?;
        let scratch = TurnFiles::write(&spec)?;
        let args = turn_args(&spec, &scratch)?;
        let env = agent_env(ID, self.billing);
        let mut proc = Proc::spawn(&program, &args, &spec.cwd, &env).map_err(|e| {
            ProviderError::process(process::start_error("Claude Code", &program, &e))
        })?;
        let stdin = proc.child.stdin.take();
        let stdout = proc.child.stdout.take();
        let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
            proc.kill().await;
            return Err(ProviderError::process("Claude Code started without stdio"));
        };
        let outcome = drive(stdout, stdin, &spec, self.billing, gate, &events, &cancel).await;
        let outcome = match outcome {
            Err(e) if e.class == ErrorClass::Process => Err(ProviderError::process(format!(
                "{} {}",
                e.message,
                tail(&proc.stderr(), 600)
            ))),
            other => other,
        };
        let grace = match &outcome {
            Ok(TurnEnd::Interrupted) => Duration::from_secs(1),
            Err(e) if e.class == ErrorClass::Process => Duration::ZERO,
            Ok(TurnEnd::Completed) | Err(_) => Duration::from_secs(5),
        };
        let _ = tokio::time::timeout(grace, proc.child.wait()).await;
        proc.kill().await;
        outcome
    }
}

fn account_label(auth: &Value) -> String {
    match auth.get("subscriptionType").and_then(Value::as_str) {
        Some("max") => "Claude Max".into(),
        Some("pro") => "Claude Pro".into(),
        Some("team") => "Claude Team".into(),
        Some("enterprise") => "Claude Enterprise".into(),
        Some(other) if !other.is_empty() => format!("Claude {other}"),
        _ => match auth.get("authMethod").and_then(Value::as_str) {
            Some(m) if m.contains("key") => "API key".into(),
            _ => "Claude account".into(),
        },
    }
}

fn key_in_use(init: &Value) -> bool {
    init.pointer("/account/apiKeySource")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty() && s != "none")
}

/// `auth status` also reads settings.json, which turns skip with
/// `--setting-sources=`. The handshake runs like a turn, so it has the last word.
fn settle_login(status: &mut ProviderStatus, init: &Value) {
    if key_in_use(init) {
        status.account = Some("API key".into());
    } else if status.account.as_deref() == Some("API key") {
        let token = init
            .pointer("/account/tokenSource")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty() && s != "none");
        if token {
            status.account = init.get("account").map(account_label);
        } else {
            status.account = None;
            status.state = State::SignedOut;
        }
    }
}

fn first_json_object(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(text.get(start..=end)?).ok()
}

fn models_from_init(init: &Value) -> Vec<ModelInfo> {
    let Some(list) = init.get("models").and_then(Value::as_array) else {
        return vec![];
    };
    list.iter()
        .filter_map(|m| {
            let id = m.get("value").and_then(Value::as_str)?.to_string();
            let name = m
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_string();
            let efforts = m
                .get("supportedEffortLevels")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            Some(ModelInfo {
                is_default: id == "default",
                id,
                name,
                efforts,
                context_limit: Some(200_000),
                images: Some(true),
                pdf: Some(true),
                audio: Some(false),
                video: Some(false),
                reasoning: Some(true),
                tools: Some(true),
                ..Default::default()
            })
        })
        .collect()
}

async fn handshake(program: &Path, env: &AgentEnv) -> Result<Value, ProviderError> {
    let args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
        "--setting-sources=",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let cwd = std::env::temp_dir();
    let mut proc = Proc::spawn(program, &args, &cwd, env)
        .map_err(|e| ProviderError::process(process::start_error("Claude Code", program, &e)))?;
    let (Some(stdin), Some(stdout)) = (proc.child.stdin.take(), proc.child.stdout.take()) else {
        proc.kill().await;
        return Err(ProviderError::process("Claude Code started without stdio"));
    };
    let (link, mut incoming) = Link::start(stdout, stdin);
    let pump = tokio::spawn(async move { while incoming.recv().await.is_some() {} });
    let init = link
        .control(
            json!({"subtype": "initialize", "hooks": null}),
            Duration::from_secs(45),
        )
        .await;
    pump.abort();
    proc.kill().await;
    init
}

#[cfg(test)]
mod tests;
