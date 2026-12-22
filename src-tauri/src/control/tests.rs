use super::*;
use parzi_runtime::desk::{check_page_url, GuiFile};
use parzi_runtime::tools::ToolCallInfo;

use super::desk_ops::takes_focus;

fn page(id: &str, url: &str, owner: &str) -> TabSnap {
    TabSnap {
        id: id.into(),
        kind: "browser".into(),
        title: format!("title {id}"),
        url: url.into(),
        session_id: owner.into(),
        cwd: String::new(),
    }
}

fn ui_rows(tabs: &[TabSnap]) -> Vec<TabSnap> {
    let rows: Vec<Value> = tabs
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "kind": t.kind, "title": t.title, "url": t.url,
                "session_id": t.session_id, "cwd": t.cwd,
            })
        })
        .collect();
    serde_json::from_value(Value::Array(rows)).unwrap()
}

#[test]
fn the_token_gate_lets_only_hello_through() {
    let desk = Desk::new();
    let Gate::Reply(v) = gate_line(&desk, "{\"op\":\"hello\"}") else {
        panic!("hello needs no token");
    };
    assert_eq!(v["instance"], json!(desk.instance));
    assert!(v.get("token").is_none(), "hello never says the token");
    for bad in [
        "{\"op\":\"tab.list\"}".to_string(),
        "{\"op\":\"tab.list\",\"token\":\"nope\"}".to_string(),
        "not json".to_string(),
        format!("{{\"op\":\"tab.list\",\"token\":\"{}x\"}}", desk.token),
    ] {
        match gate_line(&desk, &bad) {
            Gate::Reply(v) => assert_eq!(v["error"], "bad token", "{bad}"),
            Gate::Run(_) => panic!("{bad} got through"),
        }
    }
    let good = format!("{{\"op\":\"tab.list\",\"token\":\"{}\"}}", desk.token);
    assert!(matches!(gate_line(&desk, &good), Gate::Run(_)));
    let huge = "x".repeat(MAX_REQUEST as usize);
    assert!(matches!(gate_line(&desk, &huge), Gate::Reply(v) if v["error"] == "request too large"));
}

#[test]
fn a_synced_page_keeps_its_owner() {
    let desk = Desk::new();
    desk.record_open(page("t1", "https://a.example/", "s1"), false);
    desk.sync(
        ui_rows(&[
            page("t1", "https://a.example/", "s1"),
            page("t2", "https://bank.example/", ""),
        ]),
        1,
        "t2".into(),
    );
    let (tab, foreign) = desk.find_page("s1", "").unwrap();
    assert_eq!(tab.id, "t1");
    assert!(!foreign, "an agent's own tab needs no consent");
    let (tab, foreign) = desk.find_page("s1", "active").unwrap();
    assert_eq!(tab.id, "t2");
    assert!(foreign, "the person's own tab needs consent");
    assert!(
        desk.find_page("s2", "").is_err(),
        "another session has none"
    );
    let (_, foreign) = desk.find_page("s2", "t1").unwrap();
    assert!(foreign, "another agent's tab needs consent");
    let (tab, foreign) = desk.find_page("", "").unwrap();
    assert_eq!(tab.id, "t2", "the CLI gets the tab in front");
    assert!(foreign);
    let (_, foreign) = desk.find_page("", "t1").unwrap();
    assert!(!foreign, "the CLI on an agent's tab");
}

#[test]
fn an_open_survives_a_racing_sync_and_a_reload_is_heard() {
    let desk = Desk::new();
    desk.sync(vec![page("u1", "https://x.example/", "")], 0, "u1".into());
    let rev = desk.record_open(page("t1", "https://a.example/", "s1"), false);
    desk.sync(
        vec![page("u1", "https://x.example/", "")],
        rev - 1,
        "u1".into(),
    );
    assert!(desk.find_page("s1", "").is_ok(), "kept while pending");
    desk.sync(vec![page("u1", "https://x.example/", "")], rev, "u1".into());
    assert!(desk.find_page("s1", "").is_err(), "closed by the person");
    desk.sync(vec![page("u2", "https://y.example/", "")], 0, "u2".into());
    let (tab, _) = desk.find_page("", "").unwrap();
    assert_eq!(tab.id, "u2");
}

#[test]
fn agents_see_their_own_tabs_and_only_a_title_of_the_rest() {
    let desk = Desk::new();
    desk.sync(
        vec![
            page("t1", "https://mine.example/", "s1"),
            page("t2", "https://bank.example/account", ""),
            page("t3", "https://other.example/", "s2"),
        ],
        0,
        "t2".into(),
    );
    let v = desk.tab_list("s1", false);
    let text = v.to_string();
    assert!(text.contains("mine.example"));
    assert!(!text.contains("bank.example"), "{text}");
    assert!(!text.contains("other.example"), "{text}");
    assert_eq!(v["active_title"], "title t2");
    let all = desk.tab_list("s1", true).to_string();
    assert!(all.contains("bank.example") && all.contains("other.example"));
    let cli = desk.tab_list("", false).to_string();
    assert!(cli.contains("bank.example"));
}

#[test]
fn opens_focus_only_when_asked_and_tabs_close_only_for_their_owner() {
    let desk = Desk::new();
    desk.sync(vec![page("u1", "https://x.example/", "")], 0, "u1".into());
    desk.record_open(page("t1", "https://a.example/", "s1"), false);
    assert_eq!(
        desk.snapshot().1,
        "u1",
        "a background open keeps the front tab"
    );
    desk.record_open(page("t2", "https://b.example/", ""), true);
    assert_eq!(desk.snapshot().1, "t2");
    assert_eq!(
        desk.page_with_url("https://a.example/").as_deref(),
        Some("t1")
    );
    assert!(desk.close("t1", "s2").is_err(), "not s2's tab");
    assert!(desk.close("u1", "s1").is_err(), "not an agent's tab");
    assert!(desk.close("t1", "s1").is_ok());
    assert!(desk.close("t1", "s1").is_err(), "already gone");
    assert!(desk.find_page("s1", "").is_err());
    assert!(
        desk.own_tab("s1", "t2").is_err(),
        "the person's tab is not the agent's to navigate"
    );
}

#[test]
fn an_agent_can_never_take_the_focus() {
    let asked = json!({ "focus": true });
    assert!(!takes_focus("s1", &asked), "even when it asks");
    assert!(!takes_focus("s1", &json!({})));
    assert!(
        takes_focus("", &json!({})),
        "the person's own command comes forward"
    );
    assert!(
        !takes_focus("", &json!({ "focus": false })),
        "--background still works"
    );
}

#[test]
fn refused_urls_never_become_tabs() {
    let desk = Desk::new();
    for bad in [
        "file:///C:/x",
        "http://tauri.localhost/",
        "ftp://a.example/",
    ] {
        assert!(check_page_url(bad).is_err(), "{bad}");
    }
    assert!(desk.snapshot().0.is_empty());
}

#[test]
fn approvals_are_listed_until_answered_and_found_by_prefix() {
    let desk = Desk::new();
    let mut events = desk.events.subscribe();
    let call = ToolCallInfo {
        id: "c1".into(),
        name: "shell.exec".into(),
        args: json!({ "cmd": "cargo test" }),
        session: "s1".into(),
    };
    desk.approval_opened("abcd-1234", &call);
    desk.approval_opened("abcd-5678", &call);
    assert_eq!(desk.approvals().len(), 2);
    assert_eq!(desk.approvals()[0]["label"], "Running `cargo test`");
    assert!(desk.approval_key("abcd").is_err(), "ambiguous");
    assert!(desk.approval_key("ab").is_err(), "too short");
    assert_eq!(desk.approval_key("abcd-1").unwrap().0, "abcd-1234");
    desk.approval_closed("abcd-1234");
    assert_eq!(desk.approvals().len(), 1);
    assert_eq!(events.try_recv().unwrap()["kind"], "approval");
    assert_eq!(events.try_recv().unwrap()["kind"], "approval");
    assert_eq!(events.try_recv().unwrap()["kind"], "approval_done");
}

#[test]
fn consent_lasts_a_while_per_tab() {
    let desk = Desk::new();
    assert!(!desk.consented("t1"));
    desk.allow_for_a_while("t1");
    assert!(desk.consented("t1"));
    assert!(!desk.consented("t2"));
}

#[test]
fn the_gui_file_names_this_window() {
    let desk = Desk::new();
    let f = desk.file(4242);
    assert_eq!(f.port, 4242);
    assert_eq!(f.pid, std::process::id());
    assert_eq!(f.instance, desk.instance);
    let raw = serde_json::to_string(&f).unwrap();
    assert_eq!(GuiFile::parse(&raw), Some(f));
}
