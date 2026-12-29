use super::*;

#[test]
fn every_session_gets_every_tool_and_the_shell() {
    let cfg = ParziConfig::default();
    let (_mode, allowed) = Orchestrator::tool_policy(&cfg);
    for t in [
        "shell.exec",
        "shell.start",
        "shell.ask",
        "shell.logs",
        "shell.kill",
        "wait",
        "look",
        "browser.open",
        "browser.read",
        "browser.click",
        "ui.show_artifact",
        "brain.search",
        "brain.write",
        "session.spawn",
        "session.send",
        "session.read",
        "session.list",
        "session.rename",
        "project.create",
        "plan.read",
        "plan.write",
        "ui.show_file",
    ] {
        assert!(allowed.iter().any(|a| a == t), "missing {t}");
    }
    assert!(
        allowed.iter().all(|a| !a.starts_with("lane.")),
        "no lanes left"
    );
}

#[test]
fn enabled_connectors_join_the_session_and_off_ones_stay_out() {
    let mut cfg = ParziConfig::default();
    cfg.mcp.servers.insert(
        "shell".into(),
        parzi_core::config::McpServerCfg {
            command: "x".into(),
            enabled: true,
            ..Default::default()
        },
    );
    cfg.mcp.servers.insert(
        "linear".into(),
        parzi_core::config::McpServerCfg {
            url: "https://mcp.linear.app/mcp".into(),
            enabled: false,
            ..Default::default()
        },
    );
    cfg.lanes.no_shell = true;
    let (_, allowed) = Orchestrator::tool_policy(&cfg);
    let tools = ToolExecutor {
        cwd: String::new(),
        mcp: Arc::new(crate::mcp::McpManager::new(cfg.mcp.servers.clone(), 60)),
        allowed,
    };
    assert!(
        tools.connector_allowed("diagonaldiagrams"),
        "the default one"
    );
    assert!(tools.connector_allowed("shell"));
    assert!(!tools.connector_allowed("linear"), "switched off");
    assert!(
        !tools.is_allowed("shell.exec"),
        "a connector named shell does not bring the shell back"
    );
}

#[test]
fn the_shell_switch_turns_shell_off_everywhere() {
    let mut cfg = ParziConfig::default();
    let (_, on) = Orchestrator::tool_policy(&cfg);
    assert!(
        on.iter().any(|t| t == "shell.exec"),
        "shell is on by default"
    );
    cfg.lanes.no_shell = true;
    let (_, off) = Orchestrator::tool_policy(&cfg);
    assert!(off.iter().all(|t| !t.starts_with("shell.")));
    assert!(off.iter().any(|t| t == "plan.write"), "the rest stays");
}

#[test]
fn the_composer_choice_runs_and_only_lockdown_holds_over_it() {
    use crate::tools::ApprovalMode::{Ask, Auto, Deny};
    let eff = Orchestrator::effective_mode;
    assert_eq!(eff(Ask, Some("full")), (Auto, false, true));
    assert_eq!(eff(Auto, Some("full")), (Auto, false, true));
    assert_eq!(eff(Ask, Some("auto")), (Auto, false, false));
    assert_eq!(eff(Auto, Some("supervised")), (Ask, false, false));
    assert_eq!(eff(Ask, Some("edits")), (Ask, true, false));
    assert_eq!(eff(Auto, Some("deny")), (Deny, false, false));
    assert_eq!(eff(Deny, Some("full")), (Deny, false, false));
    assert_eq!(eff(Deny, Some("auto")), (Deny, false, false));
    assert_eq!(eff(Deny, Some("edits")), (Deny, false, false));
    assert_eq!(eff(Auto, None), (Auto, false, false));
    assert_eq!(eff(Ask, None), (Ask, false, false));
}
