//! Tabs and pages in the window, and what `parzi open` shows.

use anyhow::Result;
use parzi_runtime::desk::normalize_url;
use serde_json::{json, Value};

use crate::window::{self, page, page_body};
use crate::{OpenCmd, TabCmd};

pub(crate) fn tab_body(cmd: TabCmd) -> Option<(&'static str, Value)> {
    let opt = |v: Option<String>| v.map_or(Value::Null, Value::String);
    Some(match cmd {
        TabCmd::Open {
            url,
            background,
            raise,
        } => (
            "tab.open",
            json!({ "url": normalize_url(&url), "focus": !background, "raise": raise }),
        ),
        TabCmd::Focus { id, raise } => ("tab.focus", json!({ "id": id, "raise": raise })),
        TabCmd::Close { id } => ("tab.close", json!({ "id": id })),
        TabCmd::Click {
            text,
            selector,
            tab,
        } => (
            "tab.click",
            page_body(tab, json!({ "text": opt(text), "selector": opt(selector) })),
        ),
        TabCmd::Type {
            text,
            field,
            selector,
            append,
            submit,
            tab,
        } => (
            "tab.type",
            page_body(
                tab,
                json!({
                    "text": text,
                    "field": opt(field),
                    "selector": opt(selector),
                    "append": append,
                    "submit": submit,
                }),
            ),
        ),
        TabCmd::Press { key, selector, tab } => (
            "tab.press",
            page_body(tab, json!({ "key": key, "selector": opt(selector) })),
        ),
        TabCmd::Select {
            option,
            field,
            selector,
            tab,
        } => (
            "tab.select",
            page_body(
                tab,
                json!({ "option": option, "field": opt(field), "selector": opt(selector) }),
            ),
        ),
        TabCmd::Scroll { to, selector, tab } => (
            "tab.scroll",
            page_body(tab, json!({ "to": to, "selector": opt(selector) })),
        ),
        TabCmd::Wait {
            selector,
            text,
            gone,
            timeout,
            tab,
        } => (
            "tab.wait",
            page_body(
                tab,
                json!({
                    "selector": opt(selector),
                    "text": opt(text),
                    "gone": gone,
                    "timeout_ms": timeout.min(60) * 1000,
                }),
            ),
        ),
        TabCmd::List { .. } | TabCmd::Read { .. } | TabCmd::Shot { .. } => return None,
    })
}

pub(crate) async fn cmd_tab(action: TabCmd) -> Result<()> {
    match action {
        TabCmd::List { json } => window::tab_list(json).await,
        TabCmd::Read {
            tab,
            offset,
            limit,
            json,
        } => window::tab_read(tab, offset, limit, json).await,
        TabCmd::Shot { tab, out } => window::tab_shot(tab, out).await,
        other => match tab_body(other) {
            Some((op @ ("tab.open" | "tab.focus" | "tab.close"), body)) => {
                window::simple(op, body).await
            }
            Some((op, body)) => page(op, body).await,
            None => Ok(()),
        },
    }
}

pub(crate) fn open_body(what: OpenCmd, background: bool, raise: bool) -> Value {
    let (kind, extra) = match what {
        OpenCmd::Session { id } => ("session", json!({ "id": id })),
        OpenCmd::Settings { section } => ("settings", json!({ "section": section })),
        OpenCmd::Home => ("home", json!({})),
        OpenCmd::Url { url } => ("url", json!({ "url": normalize_url(&url) })),
    };
    let mut body = json!({ "what": kind, "focus": !background, "raise": raise });
    if let (Value::Object(b), Value::Object(e)) = (&mut body, extra) {
        b.extend(e.into_iter().filter(|(_, v)| !v.is_null()));
    }
    body
}

pub(crate) async fn cmd_open(what: OpenCmd, background: bool, raise: bool) -> Result<()> {
    window::simple("desk.open", open_body(what, background, raise)).await
}
