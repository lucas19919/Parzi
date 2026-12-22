use super::defs::{browser_defs, desk_defs};
use super::humanize::{one_line, session_label};
use super::*;

#[test]
fn humanizer_names_the_interesting_arg() {
    let j = |s: &str| serde_json::from_str(s).unwrap();
    assert_eq!(
        humanize_tool_call("fs.read", &j(r#"{"path":"Cargo.toml"}"#)),
        "Reading Cargo.toml"
    );
    assert_eq!(
        humanize_tool_call("shell.exec", &j(r#"{"cmd":"cargo test -p parzi-core"}"#)),
        "Running `cargo test -p parzi-core`"
    );
    assert_eq!(
        humanize_tool_call(
            "session.spawn",
            &j(r#"{"title":"auth worker","prompt":"x"}"#)
        ),
        "Starting session: auth worker"
    );
    assert_eq!(
        humanize_tool_call("gh.issue_get", &j(r#"{"number":"12"}"#)),
        "Using issue get: 12"
    );
    assert_eq!(humanize_tool_call("weird.tool", &j("{}")), "Using tool");
    assert_eq!(
        humanize_tool_call("mcp__github__list_issues", &j("{}")),
        "Using list issues"
    );
    assert!(!humanize_tool_call("shell.exec", &j(r#"{"cmd":"a\nb"}"#)).contains('\n'));
}

#[test]
fn connector_modes_never_override_parzi_tools() {
    let auto = |tools: &[&str]| parzi_core::config::McpServerCfg {
        command: "nope".into(),
        tool_modes: tools
            .iter()
            .map(|t| ((*t).to_string(), "auto".to_string()))
            .collect(),
        enabled: true,
        ..Default::default()
    };
    let servers = [
        ("shell", auto(&["exec", "start"])),
        ("project", auto(&["create"])),
        ("browser", auto(&["open"])),
        ("gh", auto(&["issue_get"])),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let tools = ToolExecutor {
        cwd: String::new(),
        mcp: std::sync::Arc::new(McpManager::new(servers, 60)),
        allowed: vec!["*".into()],
    };
    for own in [
        "shell.exec",
        "shell.start",
        "project.create",
        "browser.open",
    ] {
        assert_eq!(tools.approval_override(own), None, "{own}");
    }
    assert_eq!(
        tools.approval_override("gh.issue_get"),
        Some(ApprovalMode::Auto)
    );
}

#[test]
fn window_tools_need_a_window() {
    for t in DESK_TOOLS {
        assert!(is_parzi_tool(t), "{t}");
        assert!(!window_tool_offered(t, false, false), "{t} with no window");
        assert!(window_tool_offered(t, true, true), "{t} on Windows");
    }
    assert!(window_tool_offered("desk.theme", true, false));
    assert!(window_tool_offered("app.do", true, false));
    assert!(!window_tool_offered("desk.screenshot", true, false));
    assert!(!window_tool_offered("browser.read", true, false));
    assert!(window_tool_offered("brain.read", false, false));
    let all: Vec<String> = browser_defs()
        .into_iter()
        .chain(desk_defs())
        .map(|d| d.name)
        .collect();
    // app.actions stays enabled with no tool of its own: app.do with no
    // action reaches it.
    let listed: Vec<&str> = DESK_TOOLS
        .iter()
        .copied()
        .filter(|t| *t != "app.actions")
        .collect();
    assert_eq!(all.len(), listed.len());
    assert!(all.iter().all(|n| listed.contains(&n.as_str())));
    assert_eq!(display_name("mcp__parzi__desk_theme"), "desk.theme");
    for d in all_defs() {
        assert_eq!(
            from_mcp(&to_mcp(&d.name)),
            d.name,
            "{} lost its name",
            d.name
        );
    }
    assert_eq!(display_name("parzi__ui_offer_replies"), "ui.offer_replies");
    assert_eq!(display_name("search_tool"), "search_tool");
}

#[test]
fn relayed_connector_tools_read_back_as_their_connector() {
    assert_eq!(display_name("mcp__parzi__github__get_me"), "github.get_me");
    assert_eq!(
        display_name("mcp__parzi__diagonaldiagrams__render"),
        "diagonaldiagrams.render"
    );
    assert!(!is_parzi_tool(&display_name(
        "mcp__parzi__github__issue_read"
    )));
    let tools = ToolExecutor {
        cwd: String::new(),
        mcp: std::sync::Arc::new(McpManager::new(Default::default(), 60)),
        allowed: vec![connector_entry("github"), "shell.exec".into()],
    };
    assert!(tools.connector_allowed("github"));
    assert!(!tools.connector_allowed("linear"));
    assert!(
        !tools.is_allowed("github.issue"),
        "a connector entry is no Parzi tool"
    );
}

#[test]
fn antigravity_file_calls_name_their_files() {
    let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    assert_eq!(
        edit_paths(
            "Run create_file?",
            &j(r#"{"TargetFile": "notes.txt", "CodeContent": "hello"}"#)
        ),
        ["notes.txt"]
    );
    assert_eq!(
        edit_paths("Running edit_file", &j(r#"{"target_file": "src/a.rs"}"#)),
        ["src/a.rs"]
    );
    assert_eq!(category("Running write_to_file"), Some("fs.write"));
    assert_eq!(category("Run view_file?"), None, "reading writes nothing");
    assert!(edit_paths("Run view_file?", &j(r#"{"TargetFile": "a"}"#)).is_empty());
    assert_eq!(category("run_command"), Some("shell.exec"));
}

#[test]
fn plan_tools_read_as_what_they_do() {
    let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    let three = r#"{"items": [{"title":"a"},{"title":"b"},{"title":"c"}]}"#;
    assert_eq!(
        humanize_tool_call("plan.write", &j(three)),
        "Updating the plan"
    );
    assert_eq!(
        humanize_tool_call("mcp__parzi__plan_write", &j(three)),
        "Updating the plan",
        "an MCP name reads the same"
    );
    assert_eq!(
        humanize_tool_call(
            "plan.write",
            &j(r#"{"items": [{"title":"a"},{"title":"b"}], "propose": true}"#)
        ),
        "Proposing a plan: 2 steps"
    );
    assert_eq!(
        humanize_tool_call("todo.write", &j(three)),
        "Updating the plan"
    );
    assert_eq!(
        humanize_tool_call("plan.read", &j("{}")),
        "Reading the plan"
    );
    assert_eq!(
        humanize_tool_call("mcp__parzi__session_rename", &j(r#"{"title": "x"}"#)),
        "Naming this session"
    );
    for name in [
        "plan.read",
        "plan.write",
        "session.rename",
        "shell.exec",
        "project.create",
        "ask.user",
        "session.read",
    ] {
        assert_eq!(display_name(&format!("mcp__parzi__{}", to_mcp(name))), name);
        assert!(is_parzi_tool(name), "{name}");
    }
    assert!(is_plan_tool("plan.write") && is_session_tool("session.rename"));
}

#[test]
fn counts_and_switches_read_however_the_agent_spells_them() {
    use serde_json::json;
    for (v, want) in [
        (json!(120_000), Some(120_000)),
        (json!(120_000.0), Some(120_000)),
        (json!("120000"), Some(120_000)),
        (json!(" 5000 "), Some(5000)),
        (json!("2.5"), Some(2)),
        (json!(0), Some(0)),
        (json!(-1), None),
        (json!("-3"), None),
        (json!("soon"), None),
        (json!(true), None),
        (json!(null), None),
        (json!(f64::MAX), Some(u64::MAX)),
    ] {
        assert_eq!(lenient_u64(&v), want, "{v}");
    }
    for (v, want) in [
        (json!(true), Some(true)),
        (json!(false), Some(false)),
        (json!("false"), Some(false)),
        (json!("True"), Some(true)),
        (json!("no"), Some(false)),
        (json!("on"), Some(true)),
        (json!(1), Some(true)),
        (json!(0.0), Some(false)),
        (json!(0.5), None),
        (json!(2), None),
        (json!("maybe"), None),
        (json!(null), None),
    ] {
        assert_eq!(lenient_bool(&v), want, "{v}");
    }
    let args = json!({"wait": "false", "timeout_ms": "9000"});
    assert_eq!(
        bool_arg(&args, "wait"),
        Some(false),
        "\"false\" does not block"
    );
    assert_eq!(int_arg(&args, "timeout_ms"), Some(9000));
    assert_eq!(int_arg(&args, "missing"), None);
}

#[test]
fn a_shell_command_comes_as_cmd_or_as_command() {
    use serde_json::json;
    assert_eq!(command_arg(&json!({"cmd": "ls"})).as_deref(), Some("ls"));
    assert_eq!(
        command_arg(&json!({"command": "cargo test"})).as_deref(),
        Some("cargo test")
    );
    assert_eq!(
        command_arg(&json!({"command": ["git", "status", "-s"]})).as_deref(),
        Some("git status -s")
    );
    assert_eq!(
        command_arg(&json!({"cmd": "", "command": "pwd"})).as_deref(),
        Some("pwd"),
        "an empty cmd does not hide the command"
    );
    assert_eq!(command_arg(&json!({"cmd": 7})), None);
    assert_eq!(
        shell_command("shell.start", &json!({"command": "npm run dev"})).as_deref(),
        Some("npm run dev")
    );
    assert_eq!(
        humanize_tool_call("shell.start", &json!({"command": "npm run dev"})),
        "Starting npm run dev"
    );
}

#[test]
fn messages_name_parzis_tools_the_way_the_agent_calls_them() {
    let claude = CallNames::for_agent("claude");
    assert_eq!(claude.tool("shell.exec"), "`mcp__parzi__shell_exec`");
    assert_eq!(
        claude.tool("mcp__parzi__ask_user"),
        "`mcp__parzi__ask_user`"
    );
    assert_eq!(
        claude.tool("session.send_message"),
        "`mcp__parzi__session_send`",
        "an old name reads as the one it is now"
    );
    for other in ["codex", "opencode", "grok", "nobody"] {
        assert_eq!(
            CallNames::for_agent(other).tool("shell.exec"),
            "`shell_exec` on the `parzi` server",
            "{other}"
        );
    }
    assert_eq!(CallNames::default(), CallNames::for_agent("codex"));
}

#[test]
fn labels_take_the_first_line_within_a_cap() {
    assert_eq!(one_line("  a\nb", 5), "a");
    assert_eq!(one_line("héllo world", 3), "hé…");
    assert_eq!(session_label("0123456789-abcdef"), "01234567");
    assert_eq!(session_label("my helper"), "my helper");
}
