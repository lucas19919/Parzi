//! The built-in ACP agents, a user's own command run as one, and the
//! environment each starts with.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::billing;
use crate::process;
use crate::setup;

use super::{Agent, Probe};

fn no_env() -> Vec<(String, String)> {
    vec![]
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

pub(super) fn nowhere() -> Option<PathBuf> {
    None
}

fn nothing() -> std::io::Result<()> {
    Ok(())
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
            args: &["acp", "--port", "0", "--hostname", "127.0.0.1"],
            env: opencode_env,
            locate: nowhere,
            error_log: opencode_log,
            gated: true,
            slow_start: false,
            unpacks: false,
            prepare: nothing,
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
            unpacks: false,
            prepare: nothing,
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
            unpacks: true,
            prepare: nothing,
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
            unpacks: false,
            prepare: nothing,
            compacts: false,
            sign_in: None,
            probe: Probe::CursorStatus,
        },
        _ => return None,
    })
}

/// The Antigravity app serves ACP itself: it starts at once and takes a session's own folders,
/// which the older server refused. That one stays for whoever has only it.
fn antigravity_app() -> Agent {
    Agent {
        id: "antigravity",
        name: "Antigravity",
        program: "agy",
        args: &["acp", "--app-data-dir", setup::AGY_HOME],
        env: no_env,
        locate: nowhere,
        error_log: nowhere,
        gated: false,
        slow_start: true,
        unpacks: false,
        prepare: setup::write_agy_settings,
        compacts: false,
        sign_in: Some("oauth-personal"),
        probe: Probe::GeminiSettings,
    }
}

/// Antigravity's app in place of its older server, when `binary` (or the one installed) is it.
pub(super) fn newest(agent: Agent, binary: &str) -> Agent {
    let named = if binary.trim().is_empty() {
        "agy"
    } else {
        binary
    };
    if agent.id == "antigravity" && process::resolve(named).is_some_and(|p| setup::serves_acp(&p)) {
        return antigravity_app();
    }
    agent
}

pub(super) fn custom_agent(label: &str, args: &[String]) -> Agent {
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
        unpacks: false,
        prepare: nothing,
        compacts: false,
        sign_in: None,
        probe: Probe::ListedBySession,
    };
    cache.insert(key, agent);
    agent
}
