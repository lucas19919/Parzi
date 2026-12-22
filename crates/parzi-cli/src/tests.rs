use super::*;
use crate::tab::{open_body, tab_body};
use serde_json::Value;

fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
    Cli::try_parse_from(std::iter::once("parzi").chain(args.iter().copied()))
}

fn tab(args: &[&str]) -> (&'static str, Value) {
    let Cmd::Tab { action } = parse(args).unwrap().cmd else {
        panic!("not a tab command: {args:?}");
    };
    tab_body(action).unwrap()
}

#[test]
fn page_commands_build_their_requests() {
    let (op, body) = tab(&["tab", "click", "Sign in", "--tab", "tab-1"]);
    assert_eq!(op, "tab.click");
    assert_eq!(body["tab"], "tab-1");
    assert_eq!(body["args"]["text"], "Sign in");
    let (_, body) = tab(&["tab", "click", "--selector", "#go"]);
    assert_eq!(body["args"]["selector"], "#go");
    assert!(body.get("tab").is_none(), "default: the tab in front");
    let (op, body) = tab(&["tab", "type", "hello", "--field", "Search", "--submit"]);
    assert_eq!(op, "tab.type");
    assert_eq!(body["args"]["submit"], true);
    assert_eq!(body["args"]["append"], false);
    let (op, body) = tab(&["tab", "press", "ctrl+a"]);
    assert_eq!((op, &body["args"]["key"]), ("tab.press", &json!("ctrl+a")));
    let (op, body) = tab(&["tab", "select", "Blue", "--field", "Color"]);
    assert_eq!(
        (op, &body["args"]["option"]),
        ("tab.select", &json!("Blue"))
    );
    let (_, body) = tab(&["tab", "scroll"]);
    assert_eq!(body["args"]["to"], "down");
    let (op, body) = tab(&["tab", "wait", "--text", "Done", "--timeout", "500"]);
    assert_eq!(op, "tab.wait");
    assert_eq!(body["args"]["timeout_ms"], 60_000, "capped at a minute");
    let (op, body) = tab(&["tab", "open", "github.com", "--background"]);
    assert_eq!(op, "tab.open");
    assert_eq!(body["url"], "https://github.com");
    assert_eq!(body["focus"], false);
    let (_, body) = tab(&["tab", "open", "github.com"]);
    assert_eq!(body["focus"], true, "the CLI's own tab comes forward");
}

#[test]
fn page_commands_need_a_target() {
    assert!(parse(&["tab", "click"]).is_err());
    assert!(parse(&["tab", "wait"]).is_err());
    assert!(parse(&["tab", "scroll", "sideways"]).is_err());
    assert!(parse(&["tab", "read", "--offset", "4000", "--limit", "500"]).is_ok());
    assert!(parse(&["tab", "shot", "--out", "x.jpg"]).is_ok());
}

#[test]
fn open_names_what_to_show() {
    let open = |args: &[&str]| {
        let Cmd::Open {
            what,
            background,
            raise,
        } = parse(args).unwrap().cmd
        else {
            panic!("not open");
        };
        open_body(what, background, raise)
    };
    let body = open(&["open", "settings", "providers"]);
    assert_eq!(body["what"], "settings");
    assert_eq!(body["section"], "providers");
    assert_eq!(body["focus"], true);
    let body = open(&["open", "session", "abc123", "--background", "--raise"]);
    assert_eq!(body["id"], "abc123");
    assert_eq!(body["focus"], false);
    assert_eq!(body["raise"], true);
    let body = open(&["open", "url", "localhost:1420"]);
    assert_eq!(body["url"], "http://localhost:1420");
    for gone in ["plan", "work", "tasks", "brain", "history"] {
        assert!(parse(&["open", gone]).is_err(), "{gone}");
    }
    assert!(parse(&["open", "nowhere"]).is_err());
}

#[test]
fn the_rest_of_the_window_commands_parse() {
    assert!(parse(&["watch", "--session", "abc", "--json"]).is_ok());
    assert!(parse(&["state", "--json"]).is_ok());
    assert!(parse(&["screenshot"]).is_ok());
    assert!(parse(&["notify", "build", "is", "green"]).is_ok());
    assert!(parse(&["notify"]).is_err());
    assert!(parse(&["approval", "list", "--json"]).is_ok());
    assert!(parse(&["approval", "allow", "1a2b"]).is_ok());
    assert!(
        parse(&["session", "send", "new"]).is_err(),
        "needs a message"
    );
    let Cmd::Session {
        action: SessionCmd::Send { model, yes, .. },
    } = parse(&["session", "send", "new", "hi", "--yes"])
        .unwrap()
        .cmd
    else {
        panic!("not send");
    };
    assert_eq!(model, None, "no default model, never `auto`");
    assert!(yes);
}
