//! A notification as Windows reads it.

use std::fmt::Write as _;

use super::{Click, Notice};

/// The answer box's name in the notification.
pub const REPLY: &str = "reply";

/// Text for an attribute or an element. Characters XML does not have would
/// make Windows refuse the whole notification.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push(' '),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// What Windows hands back when `action` is clicked.
fn arguments(n: &Notice, action: &str) -> String {
    let click = Click {
        id: n.id.clone(),
        session: n.session.clone(),
        action: action.to_string(),
        text: String::new(),
    };
    escape(&serde_json::to_string(&click).unwrap_or_default())
}

pub fn toast(n: &Notice) -> String {
    let mut x = format!(
        r#"<toast launch="{}"{}><visual><binding template="ToastGeneric"><text hint-maxLines="1">{}</text>"#,
        arguments(n, "open"),
        if n.stays { r#" duration="long""# } else { "" },
        escape(&n.title),
    );
    // Windows shows three pieces of text at most.
    for line in n.lines.iter().take(2) {
        let _ = write!(x, "<text>{}</text>", escape(line));
    }
    x.push_str("</binding></visual>");
    if n.reply.is_some() || !n.buttons.is_empty() {
        x.push_str("<actions>");
        if let Some(hint) = &n.reply {
            let _ = write!(
                x,
                r#"<input id="{REPLY}" type="text" placeHolderContent="{}"/><action content="Send" arguments="{}" hint-inputId="{REPLY}" activationType="background"/>"#,
                escape(hint),
                arguments(n, REPLY),
            );
        }
        // And five buttons.
        for b in n.buttons.iter().take(4) {
            let _ = write!(
                x,
                r#"<action content="{}" arguments="{}" activationType="{}"/>"#,
                escape(&b.label),
                arguments(n, &b.action),
                if b.action == "open" {
                    "foreground"
                } else {
                    "background"
                },
            );
        }
        x.push_str("</actions>");
    }
    if !n.sound {
        x.push_str(r#"<audio silent="true"/>"#);
    }
    x.push_str("</toast>");
    x
}

/// Windows takes a name of 64 characters at most, and ids can be longer.
pub fn tag(id: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    format!("{:016x}", h.finish())
}
