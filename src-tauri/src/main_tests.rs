use super::*;
use parzi_runtime::handler::RunEvent;

use crate::run_events::ui_from_run;

#[test]
fn a_budget_pause_reaches_the_window_as_paused() {
    let ui = ui_from_run(
        "s1".into(),
        RunEvent::Paused {
            reason: "token budget reached".into(),
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(ui).unwrap(),
        serde_json::json!({"kind": "paused", "session": "s1", "reason": "token budget reached"})
    );
    let served = parzi_runtime::handler::ui_event(
        "s1",
        &RunEvent::Paused {
            reason: "token budget reached".into(),
        },
    );
    assert_eq!(
        served.unwrap()["kind"],
        "paused",
        "the server streams it too"
    );
}

#[test]
fn config_faults_name_the_place_not_the_line() {
    let text = "version = 2\n[mcp.servers.s]\nenv = { KEY = \"sk-secret\" \n";
    let at = text.find("sk-secret").unwrap();
    assert_eq!(line_col(text, at), "line 3, column 16");
    assert_eq!(line_col(text, 0), "line 1, column 1");
    assert_eq!(line_col("ab", 99), "line 1, column 3");
}
