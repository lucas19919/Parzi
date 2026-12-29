use crate::mcp::McpManager;

mod defs;
mod humanize;

pub use defs::{all_defs, brain_defs};
pub use humanize::humanize_tool_call;

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub schema: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMode {
    Auto,
    Ask,
    Deny,
}

impl ApprovalMode {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "auto" | "full" => Self::Auto,
            "deny" => Self::Deny,
            _ => Self::Ask,
        }
    }

    pub fn is_full_override(s: Option<&str>) -> bool {
        matches!(s, Some(o) if o.trim() == "full")
    }
}

#[derive(Debug, Clone)]
pub struct ToolCallInfo {
    pub id: String,
    pub name: String,
    pub args: serde_json::Value,
    pub session: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Allow,
    Deny,
    /// Nobody answered before the card's wait ran out.
    Expired,
}

#[async_trait::async_trait]
pub trait Approver: Send + Sync {
    async fn approve(&self, call: &ToolCallInfo) -> Approval;

    /// Whether a person sees the cards. One that refuses unseen says so, so
    /// its refusals never read as the person's own.
    fn asks_a_person(&self) -> bool {
        true
    }
}

#[derive(Debug, Clone)]
pub struct AskRequest {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
    pub details: Vec<String>,
    pub multi: bool,
    pub kind: String,
    pub session: String,
}

#[async_trait::async_trait]
pub trait Asker: Send + Sync {
    async fn ask(&self, req: &AskRequest) -> String;
}

pub struct AutoApprover;
pub(crate) struct DenyApprover;

#[async_trait::async_trait]
impl Approver for AutoApprover {
    async fn approve(&self, _call: &ToolCallInfo) -> Approval {
        Approval::Allow
    }
}

#[async_trait::async_trait]
impl Approver for DenyApprover {
    async fn approve(&self, _call: &ToolCallInfo) -> Approval {
        Approval::Deny
    }

    fn asks_a_person(&self) -> bool {
        false
    }
}

pub struct ToolExecutor {
    pub cwd: String,
    pub mcp: std::sync::Arc<McpManager>,
    pub allowed: Vec<String>,
}

impl ToolExecutor {
    pub fn is_allowed(&self, name: &str) -> bool {
        self.allowed.iter().any(|p| {
            p == "*" || p == name || (p.ends_with(".*") && name.starts_with(&p[..p.len() - 1]))
        })
    }

    pub(crate) fn approval_override(&self, name: &str) -> Option<ApprovalMode> {
        if is_vendor_category(name) || is_parzi_tool(name) {
            return None;
        }
        let (server, tool) = name.split_once('.')?;
        self.connector_mode(server, tool)
    }

    /// Whether this session may use the connector `server` at all.
    pub fn connector_allowed(&self, server: &str) -> bool {
        self.allowed
            .iter()
            .any(|p| p == "*" || p.strip_prefix(CONNECTOR_ENTRY) == Some(server))
    }

    /// The person's choice for one connector tool (Settings › Connections);
    /// `None` leaves it to the session's approval mode.
    pub(crate) fn connector_mode(&self, server: &str, tool: &str) -> Option<ApprovalMode> {
        match self.mcp.tool_mode(server, tool).as_deref() {
            Some("auto") => Some(ApprovalMode::Auto),
            Some("deny") => Some(ApprovalMode::Deny),
            Some(_) => Some(ApprovalMode::Ask),
            None => None,
        }
    }

    pub fn defs(&self) -> Vec<ToolDef> {
        let mut d = all_defs();
        d.retain(|t| self.is_allowed(&t.name));
        d
    }

    pub async fn execute(&self, name: &str, args: &serde_json::Value) -> (bool, String) {
        let off = || {
            (
                false,
                format!("`{name}` is not enabled for agents in Settings; do it another way, or ask the person to turn it on"),
            )
        };
        if !self.is_allowed(name) {
            return off();
        }
        if let Some((server, tool)) = name.split_once('.') {
            if is_vendor_category(name) {
                return off();
            }
            if is_ui_tool(name)
                || is_brain_tool(name)
                || is_session_tool(name)
                || is_plan_tool(name)
            {
                return (false, format!("tool `{name}` is handled by the agent loop"));
            }
            if !self.mcp.is_tool_exposed(server, tool) {
                return (
                    false,
                    format!("`{tool}` is turned off for the {server} connector in Settings; ask the person to turn it on"),
                );
            }
            if self.mcp.tool_mode(server, tool).as_deref() == Some("deny") {
                return (
                    false,
                    format!("`{tool}` is set to Deny for the {server} connector in Settings; ask the person to allow it there"),
                );
            }
            return self.mcp.call_tool(server, tool, args.clone()).await;
        }
        (false, format!("unknown tool `{name}`"))
    }
}

/// An allowlist entry for a whole connector. It has its own prefix, so a
/// connector called `shell` or `github` never lets Parzi's tools of that
/// name through.
pub const CONNECTOR_ENTRY: &str = "connector:";

#[must_use]
pub fn connector_entry(server: &str) -> String {
    format!("{CONNECTOR_ENTRY}{server}")
}

pub(crate) fn is_vendor_category(name: &str) -> bool {
    matches!(name, "fs.read" | "fs.write" | "fs.list" | "shell.exec")
}

pub(crate) fn category(tool: &str) -> Option<&'static str> {
    match tool {
        "Bash" | "BashOutput" | "KillShell" | "PowerShell" | "Monitor" | "shell" | "execute" => {
            Some("shell.exec")
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" | "edit" | "delete" | "move" => {
            Some("fs.write")
        }
        "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" | "read" | "search" => Some("fs.read"),
        _ => {
            let l = tool.to_lowercase();
            if FILE_WRITES.iter().any(|w| l.contains(w)) {
                return Some("fs.write");
            }
            if l.contains("shell")
                || l.contains("bash")
                || l.contains("terminal")
                || l.contains("powershell")
                || matches!(
                    l.as_str(),
                    "cmd" | "exec" | "execute" | "command" | "run_command"
                )
            {
                Some("shell.exec")
            } else {
                None
            }
        }
    }
}

const FILE_WRITES: &[&str] = &[
    "create_file",
    "edit_file",
    "write_file",
    "write_to_file",
    "replace_file",
    "multi_replace_file",
];

#[must_use]
pub fn edit_paths(tool: &str, args: &serde_json::Value) -> Vec<String> {
    if category(tool) != Some("fs.write") {
        return vec![];
    }
    let mut out: Vec<String> = vec![];
    for key in [
        "file_path",
        "notebook_path",
        "path",
        "filePath",
        "file",
        "TargetFile",
        "target_file",
        "targetFile",
    ] {
        if let Some(p) = args.get(key).and_then(serde_json::Value::as_str) {
            out.push(p.to_string());
        }
    }
    for key in ["paths", "files"] {
        if let Some(list) = args.get(key).and_then(serde_json::Value::as_array) {
            out.extend(
                list.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string),
            );
        }
    }
    out.retain(|p| !p.trim().is_empty());
    out.dedup();
    out
}

#[must_use]
pub fn shell_command(tool: &str, args: &serde_json::Value) -> Option<String> {
    if !matches!(tool, "shell.exec" | "shell.start" | "shell.ask")
        && category(tool) != Some("shell.exec")
    {
        return None;
    }
    command_arg(args)
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
}

/// The command a shell call runs: `cmd`, or `command` as Bash and most agents
/// name it, as one string or a list of words joined with spaces.
#[must_use]
pub fn command_arg(args: &serde_json::Value) -> Option<String> {
    let words = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(parts) => Some(
            parts
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    };
    ["cmd", "command"]
        .iter()
        .filter_map(|k| args.get(*k).and_then(words))
        .find(|c| !c.trim().is_empty())
}

/// A count or a duration however an agent sends it: 120000, 120000.0 or
/// "120000". A fraction is dropped; a negative number or a word is no count.
#[must_use]
pub fn lenient_u64(v: &serde_json::Value) -> Option<u64> {
    // Finite and not negative, so the cast only saturates past u64::MAX.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = |f: f64| (f.is_finite() && f >= 0.0).then(|| f.trunc() as u64);
    match v {
        serde_json::Value::Number(n) => n.as_u64().or_else(|| n.as_f64().and_then(whole)),
        serde_json::Value::String(s) => {
            let s = s.trim();
            s.parse::<u64>()
                .ok()
                .or_else(|| s.parse::<f64>().ok().and_then(whole))
        }
        _ => None,
    }
}

/// A switch however an agent sends it: true, "true", "yes", "on" or 1, and
/// their opposites. Anything else is no answer, so the tool's default holds.
#[must_use]
pub fn lenient_bool(v: &serde_json::Value) -> Option<bool> {
    match v {
        serde_json::Value::Bool(b) => Some(*b),
        serde_json::Value::Number(n) if n.as_f64().is_some_and(|f| f.fract() == 0.0) => {
            match lenient_u64(v) {
                Some(1) => Some(true),
                Some(0) => Some(false),
                _ => None,
            }
        }
        serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Some(true),
            "false" | "no" | "off" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `args[key]` read with [`lenient_u64`].
#[must_use]
pub fn int_arg(args: &serde_json::Value, key: &str) -> Option<u64> {
    args.get(key).and_then(lenient_u64)
}

/// `args[key]` read with [`lenient_bool`].
#[must_use]
pub fn bool_arg(args: &serde_json::Value, key: &str) -> Option<bool> {
    args.get(key).and_then(lenient_bool)
}

pub(crate) fn is_wait_tool(name: &str) -> bool {
    name == "wait"
}

/// Seeing a picture or a PDF's pages.
pub(crate) fn is_look_tool(name: &str) -> bool {
    name == "look"
}

/// Reaching the tools of connectors too big to list with every turn.
pub(crate) fn is_connector_tool(name: &str) -> bool {
    matches!(name, "connector.tools" | "connector.call")
}

/// `connector.tools` and `connector.call`, offered when some connectors are
/// listed by name only. The description names them, so the agent knows what
/// it can ask for.
#[must_use]
pub(crate) fn connector_defs(deferred: &[(String, usize)]) -> Vec<ToolDef> {
    let names: Vec<String> = deferred
        .iter()
        .map(|(server, n)| format!("{server} ({n} tools)"))
        .collect();
    let names = names.join(", ");
    vec![
        ToolDef {
            name: "connector.tools".into(),
            description: format!(
                "Lists one connector's tools with their inputs. These connectors are on but their tools are not listed, to save room: {names}. Ask for one when the task needs it, then run a tool with connector.call."
            ),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"connector": {"type": "string", "description": "a connector named above; leave out to list every connector"}},
            }),
        },
        ToolDef {
            name: "connector.call".into(),
            description: "Runs a tool that connector.tools listed, with the same approvals as any connector tool.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "tool": {"type": "string", "description": "the tool's name exactly as connector.tools listed it"},
                    "arguments": {"type": "object", "description": "its inputs"},
                },
                "required": ["tool"],
            }),
        },
    ]
}

pub(crate) fn is_parzi_tool(name: &str) -> bool {
    is_connector_tool(name)
        || is_ui_tool(name)
        || is_browser_tool(name)
        || is_desk_tool(name)
        || is_session_tool(name)
        || is_models_tool(name)
        || is_question_tool(name)
        || is_project_tool(name)
        || is_shell_tool(name)
        || is_wait_tool(name)
        || is_look_tool(name)
        || is_brain_tool(name)
        || is_plan_tool(name)
}

pub(crate) fn is_ui_tool(name: &str) -> bool {
    matches!(
        name,
        "ui.show_artifact" | "ui.show_file" | "ui.offer_replies"
    )
}

pub(crate) fn is_browser_tool(name: &str) -> bool {
    matches!(
        name,
        "browser.open"
            | "browser.tabs"
            | "browser.read"
            | "browser.click"
            | "browser.type"
            | "browser.press"
            | "browser.select"
            | "browser.scroll"
            | "browser.wait"
            | "browser.shot"
            | "browser.close"
    )
}

pub(crate) fn is_desk_tool(name: &str) -> bool {
    matches!(name, "desk.screenshot" | "desk.theme") || is_app_tool(name)
}

/// Agents using Parzi's own window: its named actions and its controls.
pub(crate) fn is_app_tool(name: &str) -> bool {
    matches!(
        name,
        "app.actions" | "app.do" | "app.screen" | "app.click" | "app.type"
    )
}

pub const DESK_TOOLS: &[&str] = &[
    "browser.open",
    "browser.tabs",
    "browser.read",
    "browser.click",
    "browser.type",
    "browser.press",
    "browser.select",
    "browser.scroll",
    "browser.wait",
    "browser.shot",
    "browser.close",
    "desk.screenshot",
    "desk.theme",
    "app.actions",
    "app.do",
    "app.screen",
    "app.click",
    "app.type",
];

#[must_use]
pub fn window_tool_offered(name: &str, attached: bool, pages: bool) -> bool {
    if is_browser_tool(name) {
        pages
    } else if is_desk_tool(name) {
        attached && (name != "desk.screenshot" || pages)
    } else if name == "shell.ask" {
        attached
    } else {
        true
    }
}

pub fn is_brain_tool(name: &str) -> bool {
    matches!(
        name,
        "brain.search" | "brain.read" | "brain.write" | "brain.delete"
    )
}

pub(crate) fn is_models_tool(name: &str) -> bool {
    matches!(name, "models.list")
}

pub(crate) fn is_shell_tool(name: &str) -> bool {
    matches!(
        name,
        "shell.exec" | "shell.start" | "shell.ask" | "shell.logs" | "shell.kill"
    )
}

pub(crate) fn is_question_tool(name: &str) -> bool {
    name == "ask.user"
}

pub(crate) fn is_project_tool(name: &str) -> bool {
    matches!(
        name,
        "project.create" | "project.switch" | "project.archive" | "project.delete"
    )
}

pub fn is_plan_tool(name: &str) -> bool {
    matches!(name, "plan.read" | "plan.write")
}

pub fn is_session_tool(name: &str) -> bool {
    matches!(
        name,
        "session.spawn"
            | "session.send"
            | "session.read"
            | "session.list"
            | "session.rename"
            | "session.draft"
    )
}

const NAMESPACES: &[&str] = &[
    "ui",
    "browser",
    "desk",
    "brain",
    "session",
    "plan",
    "shell",
    "project",
    "image",
    "models",
    "ask",
    "todo",
    "app",
    "connector",
];

/// The MCP server agents reach Parzi's own tools on.
pub const PARZI_SERVER: &str = "parzi";

/// A name Parzi would serve, such as `shell.run`, whether or not a tool has it.
pub(crate) fn in_parzi_namespace(name: &str) -> bool {
    name.split_once('.')
        .is_some_and(|(ns, _)| NAMESPACES.contains(&ns))
}

pub fn to_mcp(name: &str) -> String {
    name.replace('.', "_")
}

/// How the agent on the other end names Parzi's tools, so a message names one
/// it can call as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallNames {
    prefix: Option<String>,
}

impl CallNames {
    /// Claude Code calls them `mcp__parzi__<tool>`. Other agents name them in
    /// ways Parzi never sees, so for them a message names the MCP tool and its server.
    #[must_use]
    pub fn for_agent(provider: &str) -> Self {
        let prefix = match parzi_providers::canonical_id(provider) {
            Some("claude") => Some(format!("mcp__{PARZI_SERVER}__")),
            _ => None,
        };
        Self { prefix }
    }

    /// `shell.exec` reads `mcp__parzi__shell_exec` to Claude and
    /// `shell_exec` on the `parzi` server to everyone else.
    #[must_use]
    pub fn tool(&self, name: &str) -> String {
        match &self.prefix {
            Some(_) => self.short(name),
            None => format!("{} on the `{PARZI_SERVER}` server", self.short(name)),
        }
    }

    /// The name alone, for a list after the server was named once.
    #[must_use]
    pub fn short(&self, name: &str) -> String {
        let mcp = to_mcp(current_name(&display_name(name)));
        format!("`{}{mcp}`", self.prefix.as_deref().unwrap_or(""))
    }
}

pub(crate) fn from_mcp(tool: &str) -> String {
    // A connector tool relayed by Parzi reads `<server>__<tool>`; Parzi's own
    // names never hold `__`, so a connector called `github` stays itself.
    if let Some((server, rest)) = tool.split_once("__") {
        if !server.is_empty() && !rest.is_empty() {
            return format!("{server}.{rest}");
        }
    }
    for ns in NAMESPACES {
        if let Some(rest) = tool.strip_prefix(ns).and_then(|r| r.strip_prefix('_')) {
            return format!("{ns}.{rest}");
        }
    }
    tool.to_string()
}

#[must_use]
pub fn current_name(name: &str) -> &str {
    match name {
        "session.send_message" => "session.send",
        "session.read_session" => "session.read",
        "session.list_sessions" => "session.list",
        "brain.list" => "brain.search",
        "request.user" => "ask.user",
        // The plan tool's old name, still in some agents' habits.
        "todo.write" => "plan.write",
        other => other,
    }
}

pub fn display_name(name: &str) -> String {
    name.strip_prefix("mcp__parzi__")
        .or_else(|| name.strip_prefix("parzi__"))
        .or_else(|| name.strip_prefix("parzi."))
        .or_else(|| name.strip_prefix("parzi_"))
        .map_or_else(|| name.to_string(), from_mcp)
}

#[cfg(test)]
mod tests;
