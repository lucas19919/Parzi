//! What each agent's own status check says: Gemini's settings file,
//! `cursor-agent status`, `opencode models` and `grok models`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::billing::AgentEnv;
use crate::process;
use crate::types::{tail, ModelInfo, ProviderStatus, State};

use super::models::default_efforts;
use super::Agent;

fn gemini_settings() -> Option<PathBuf> {
    let home = std::env::var_os("GEMINI_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".gemini")))?;
    Some(home.join("antigravity-acp").join("settings.json"))
}

pub(super) fn gemini_auth_type(settings: &Value) -> Option<String> {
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

pub(super) fn gemini_status(agent: Agent) -> ProviderStatus {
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

pub(super) fn remember_gemini_auth(method: &str) {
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

pub(super) async fn cursor_status(program: &Path, agent: Agent, env: &AgentEnv) -> ProviderStatus {
    match process::output(program, &["status", "--format", "json"], 60, env).await {
        Some(out) => cursor_read(&out, agent),
        None => ProviderStatus::new(
            agent.id,
            State::Error,
            "`cursor-agent status` gave no answer.",
        ),
    }
}

pub(super) fn cursor_read(out: &str, agent: Agent) -> ProviderStatus {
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

pub(super) async fn opencode_status(
    program: &Path,
    agent: Agent,
    env: &AgentEnv,
) -> ProviderStatus {
    let out = match process::stdout(program, &["models", "--verbose"], 60, env).await {
        Some(out) => Some(out),
        None => process::stdout(program, &["models"], 60, env).await,
    };
    let Some(out) = out else {
        return ProviderStatus::new(agent.id, State::Error, "`opencode models` gave no answer.");
    };
    opencode_read(&out, agent)
}

pub(super) fn opencode_read(out: &str, agent: Agent) -> ProviderStatus {
    let is_id = |l: &str| {
        l.contains('/') && !l.contains(' ') && !l.contains('"') && !l.starts_with(['{', '}'])
    };
    let mut models: Vec<ModelInfo> = vec![];
    let mut details = String::new();
    let close = |models: &mut Vec<ModelInfo>, details: &mut String| {
        if let (Some(m), Ok(v)) = (models.last_mut(), serde_json::from_str::<Value>(details)) {
            if let Some(n) = v
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                m.name = n.to_string();
            }
            m.context_limit = v.pointer("/limit/context").and_then(Value::as_u64);
            m.images = v
                .pointer("/capabilities/input/image")
                .and_then(Value::as_bool);
            m.pdf = v
                .pointer("/capabilities/input/pdf")
                .and_then(Value::as_bool);
            m.audio = v
                .pointer("/capabilities/input/audio")
                .and_then(Value::as_bool);
            m.video = v
                .pointer("/capabilities/input/video")
                .and_then(Value::as_bool);
            m.reasoning = v
                .pointer("/capabilities/reasoning")
                .and_then(Value::as_bool);
            m.tools = v.pointer("/capabilities/toolcall").and_then(Value::as_bool);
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

pub(super) async fn grok_status(program: &Path, agent: Agent, env: &AgentEnv) -> ProviderStatus {
    match process::output(program, &["models"], 60, env).await {
        Some(out) => grok_read(&out, agent),
        None => ProviderStatus::new(agent.id, State::Error, "`grok models` gave no answer."),
    }
}

pub(super) fn grok_read(out: &str, agent: Agent) -> ProviderStatus {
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
