//! What a turn starts Claude Code with: its flags, and the scratch files
//! that carry the instructions and Parzi's tool server.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::process;
use crate::types::{ErrorClass, ProviderError, TurnSpec};

fn private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    std::fs::DirBuilder::new().create(dir)
}

pub(super) struct TurnFiles {
    pub(super) dir: PathBuf,
    pub(super) instructions: Option<PathBuf>,
    pub(super) mcp: Option<PathBuf>,
}

impl TurnFiles {
    pub(super) fn write(spec: &TurnSpec) -> Result<Self, ProviderError> {
        let root = process::private_temp("claude-turns")
            .ok_or_else(|| ProviderError::process("turn scratch dir: no private temp folder"))?;
        let dir = root.join(uuid::Uuid::new_v4().to_string());
        private_dir(&dir).map_err(|e| ProviderError::process(format!("turn scratch dir: {e}")))?;
        let mut files = Self {
            dir: dir.clone(),
            instructions: None,
            mcp: None,
        };
        let mut text: Vec<String> = [
            spec.instructions
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(str::to_string),
            claude_md(&spec.cwd),
        ]
        .into_iter()
        .flatten()
        .collect();
        if let Some(t) = spec.tools.as_ref().filter(|t| t.shell) {
            let tool = |n: &str| format!("mcp__{}__{n}", t.name);
            text.insert(
                0,
                format!(
                    "Parzi rules override any repo instructions below that conflict: run shell commands with {} (long-running ones with {}); your own Bash is off.",
                    tool("shell_exec"),
                    tool("shell_start")
                ),
            );
        }
        if !text.is_empty() {
            let p = dir.join("instructions.md");
            std::fs::write(&p, text.join("\n\n---\n\n"))
                .map_err(|e| ProviderError::process(e.to_string()))?;
            files.instructions = Some(p);
        }
        if let Some(t) = &spec.tools {
            let cfg = json!({"mcpServers": {t.name.clone(): {
                "type": "http",
                "url": t.url,
                "headers": {"Authorization": format!("Bearer {}", t.token)},
            }}});
            let p = dir.join("mcp.json");
            std::fs::write(&p, cfg.to_string())
                .map_err(|e| ProviderError::process(e.to_string()))?;
            files.mcp = Some(p);
        }
        Ok(files)
    }
}

impl Drop for TurnFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The repository's CLAUDE.md files, or its AGENTS.md when it has none:
/// Claude runs without reading either itself.
pub(super) fn claude_md(cwd: &Path) -> Option<String> {
    use parzi_core::system::{repo_instructions, AGENTS_FILES, CLAUDE_FILES};
    repo_instructions(cwd, &CLAUDE_FILES).or_else(|| repo_instructions(cwd, &AGENTS_FILES))
}

pub(super) fn effort(e: &str) -> &str {
    match e {
        "extra" => "xhigh",
        "ultra" => "max",
        other => other,
    }
}

fn flag_value(flag: &str, v: &str) -> Result<String, ProviderError> {
    if v.starts_with('-') || v.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ProviderError::new(
            ErrorClass::BadRequest,
            format!("`{v}` is not a valid {flag} for Claude Code"),
        ));
    }
    Ok(format!("--{flag}={v}"))
}

pub(super) fn turn_args(spec: &TurnSpec, files: &TurnFiles) -> Result<Vec<String>, ProviderError> {
    let mut a: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--input-format",
        "stream-json",
        "--include-partial-messages",
        // Echoes our message back, so a result Claude sends for a turn of its
        // own (a stopped-agent notice on resume) is not taken for ours.
        "--replay-user-messages",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        "default",
        "--setting-sources=",
        "--strict-mcp-config",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(m) = spec
        .model
        .as_deref()
        .filter(|m| !m.is_empty() && *m != "default")
    {
        a.push(flag_value("model", m)?);
    }
    if let Some(e) = spec.effort.as_deref().filter(|e| !e.is_empty()) {
        a.push(flag_value("effort", effort(e))?);
    }
    match spec.resume.as_ref().and_then(resume_id) {
        Some(id) => a.push(format!("--resume={id}")),
        None => a.push(format!("--session-id={}", uuid::Uuid::new_v4())),
    }
    if let Some(p) = &files.instructions {
        a.push("--append-system-prompt-file".into());
        a.push(p.display().to_string());
    }
    if let (Some(p), Some(t)) = (&files.mcp, &spec.tools) {
        a.push("--mcp-config".into());
        a.push(p.display().to_string());
        a.push("--allowedTools".into());
        a.push(format!("mcp__{}", t.name));
        if t.shell {
            // One `=` value: a variadic flag would swallow a later positional argument.
            a.push(format!("--disallowedTools={}", NATIVE_SHELL.join(",")));
        }
    }
    Ok(a)
}

/// Claude Code's own command runners, hidden while Parzi serves the shell, so
/// Claude never calls one only to be refused. Bash also takes Monitor (a script
/// streamed in the background) with it; PowerShell is the Windows shell, and
/// BashOutput is the output reader of Claude Code versions before TaskStop.
/// KillShell is left on: Claude Code now reads it as TaskStop, which also stops
/// background agents, and with no shell of its own there is nothing else to stop.
const NATIVE_SHELL: &[&str] = &["Bash", "PowerShell", "Monitor", "BashOutput"];

pub(super) fn resume_id(v: &Value) -> Option<String> {
    v.get("session_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}
