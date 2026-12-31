//! A tool call as one short line a person reads.

use super::{bool_arg, command_arg, display_name, lenient_u64};

pub fn humanize_tool_call(name: &str, args: &serde_json::Value) -> String {
    let str_arg = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let hint = [
        "path", "file", "cmd", "query", "prompt", "title", "url", "message", "note", "number", "id",
    ]
    .iter()
    .find_map(|k| str_arg(k));
    let command = || match args.get("command") {
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        Some(v) => v.as_str().unwrap_or_default().to_string(),
        None => str_arg("cmd").unwrap_or_default(),
    };
    let parzi = display_name(name);
    if parzi != name {
        return humanize_tool_call(&parzi, args);
    }
    match name {
        "Bash" | "shell" | "shell.exec" => format!("Running `{}`", one_line(&command(), 60)),
        "Read" => format!(
            "Reading {}",
            str_arg("file_path").unwrap_or_else(|| "a file".into())
        ),
        "Edit" | "MultiEdit" => format!(
            "Editing {}",
            str_arg("file_path").unwrap_or_else(|| "a file".into())
        ),
        "Write" => format!(
            "Writing {}",
            str_arg("file_path").unwrap_or_else(|| "a file".into())
        ),
        "NotebookEdit" => format!(
            "Editing {}",
            str_arg("notebook_path").unwrap_or_else(|| "a notebook".into())
        ),
        "Glob" => format!(
            "Finding {}",
            str_arg("pattern").unwrap_or_else(|| "files".into())
        ),
        "Grep" => format!(
            "Searching for {}",
            one_line(&str_arg("pattern").unwrap_or_default(), 60)
        ),
        "WebFetch" => format!(
            "Fetching {}",
            str_arg("url").unwrap_or_else(|| "a page".into())
        ),
        "WebSearch" | "web_search" => format!(
            "Searching the web: {}",
            one_line(&str_arg("query").unwrap_or_default(), 60)
        ),
        "Task" | "Agent" | "task" | "invoke_subagent" => match str_arg("description") {
            Some(d) => format!("Asking a subagent: {}", one_line(&d, 60)),
            None => "Asking a subagent".into(),
        },
        "TodoWrite" => "Updating the todo list".into(),
        "edit" => match args.get("paths").and_then(|p| p.as_array()) {
            Some(paths) if paths.len() > 1 => format!(
                "Editing {} and {} more",
                paths[0].as_str().unwrap_or("a file"),
                paths.len() - 1
            ),
            Some(paths) if !paths.is_empty() => {
                format!("Editing {}", paths[0].as_str().unwrap_or("a file"))
            }
            _ => "Editing files".into(),
        },
        "fs.read" => format!("Reading {}", str_arg("path").unwrap_or_else(|| "?".into())),
        "fs.write" => format!("Writing {}", str_arg("path").unwrap_or_else(|| "?".into())),
        "session.spawn" => format!(
            "Starting session: {}",
            one_line(&str_arg("title").unwrap_or_else(|| "untitled".into()), 60)
        ),
        "session.send" => format!(
            "Messaging {}",
            session_label(&str_arg("session_id").unwrap_or_else(|| "session".into()))
        ),
        "session.read" => "Checking on a session".into(),
        "session.list" => "Listing sessions".into(),
        "session.draft" => format!(
            "Drafting a session: {}",
            one_line(&str_arg("title").unwrap_or_else(|| "untitled".into()), 60)
        ),
        "session.rename" => "Naming this session".into(),
        "plan.read" => "Reading the plan".into(),
        "plan.write" | "todo.write" => {
            let items = args
                .get("items")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len);
            if args.get("propose").and_then(serde_json::Value::as_bool) == Some(true) {
                format!("Proposing a plan: {items} steps")
            } else {
                "Updating the plan".into()
            }
        }
        "browser.open" => format!(
            "Opening {}",
            one_line(&str_arg("url").unwrap_or_else(|| "a page".into()), 60)
        ),
        "browser.tabs" if bool_arg(args, "all") == Some(true) => "Listing every open tab".into(),
        "browser.tabs" => "Listing tabs".into(),
        "browser.read" if str_arg("tab").as_deref() == Some("active") => {
            "Reading the page you have open".into()
        }
        "browser.read" => "Reading the open page".into(),
        "browser.shot" => "Looking at the open page".into(),
        "browser.press" => format!(
            "Pressing {}",
            one_line(&str_arg("key").unwrap_or_else(|| "a key".into()), 30)
        ),
        "browser.select" => format!(
            "Choosing {}",
            one_line(&str_arg("option").unwrap_or_else(|| "an option".into()), 60)
        ),
        "browser.scroll" => format!(
            "Scrolling {}",
            str_arg("to").unwrap_or_else(|| "down".into())
        ),
        "browser.wait" => format!(
            "Waiting for {}",
            one_line(
                &str_arg("text")
                    .or_else(|| str_arg("selector"))
                    .unwrap_or_else(|| "the page".into()),
                60
            )
        ),
        "browser.close" => "Closing a tab".into(),
        "app.actions" => "Looking at what Parzi can do".into(),
        "app.screen" => "Looking at Parzi's window".into(),
        "app.do" => match str_arg("confirm") {
            Some(what) => format!("{what} in Parzi"),
            None => format!("Doing {} in Parzi", str_arg("action").unwrap_or_default()),
        },
        "app.click" => match str_arg("confirm") {
            Some(what) => format!("{what} in Parzi"),
            None => "Clicking in Parzi".into(),
        },
        "app.type" => "Typing in Parzi".into(),
        "desk.theme" => match str_arg("pack") {
            Some(p) => format!("Changing the theme to {p}"),
            None if args.as_object().is_some_and(|o| {
                o.values()
                    .any(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
            }) =>
            {
                "Changing the look".into()
            }
            None => "Reading the theme".into(),
        },
        "desk.screenshot" => "Taking a screenshot of the window".into(),
        "models.list" => "Listing models".into(),
        "look" => format!(
            "Looking at {}",
            args.get("path")
                .and_then(|v| v.as_str())
                .and_then(|p| p.rsplit(['/', '\\']).next())
                .filter(|n| !n.is_empty())
                .unwrap_or("a picture")
        ),
        "shell.start" => format!(
            "Starting {}",
            one_line(&command_arg(args).unwrap_or_else(|| "a command".into()), 60)
        ),
        "shell.ask" => format!(
            "Asking you to finish {}",
            one_line(&command_arg(args).unwrap_or_else(|| "a command".into()), 60)
        ),
        "shell.logs" => "Reading command output".into(),
        "shell.kill" => "Stopping a command".into(),
        "wait" => {
            if let Some(what) = str_arg("for") {
                return format!("Waiting for {}", one_line(&what, 60));
            }
            if args.get("pr").is_some() {
                return "Waiting for a pull request".into();
            }
            if args.get("ci").is_some() {
                return "Waiting for CI".into();
            }
            let count = ["sessions", "shells"]
                .iter()
                .filter_map(|k| args.get(k).and_then(|v| v.as_array()))
                .map(|a| a.len())
                .sum::<usize>();
            if count > 0 {
                format!("Waiting on {count}")
            } else if let Some(s) = args.get("seconds").and_then(lenient_u64) {
                format!("Waiting {s}s")
            } else {
                "Waiting".into()
            }
        }
        "ask.user" if str_arg("kind").is_some() && args.get("options").is_none() => format!(
            "Asking for {}",
            one_line(
                &str_arg("question").unwrap_or_else(|| "something".into()),
                60
            )
        ),
        "ask.user" => format!(
            "Asking {}",
            one_line(
                &str_arg("question").unwrap_or_else(|| "a question".into()),
                60
            )
        ),
        "project.create" => format!(
            "Creating project {}",
            one_line(&str_arg("title").unwrap_or_else(|| "untitled".into()), 40)
        ),
        "project.switch" => format!(
            "Moving to project {}",
            one_line(&str_arg("slug").unwrap_or_else(|| "?".into()), 40)
        ),
        "project.archive" => format!(
            "Archiving project {}",
            one_line(&str_arg("slug").unwrap_or_else(|| "?".into()), 40)
        ),
        "project.delete" => format!(
            "Deleting project {}",
            one_line(&str_arg("slug").unwrap_or_else(|| "?".into()), 40)
        ),
        "brain.delete" => format!(
            "Deleting note {}",
            one_line(&str_arg("path").unwrap_or_else(|| "?".into()), 60)
        ),
        "browser.click" => format!(
            "Clicking {}",
            one_line(
                &str_arg("text")
                    .or_else(|| str_arg("selector"))
                    .unwrap_or_else(|| "a control".into()),
                60
            )
        ),
        "browser.type" => format!(
            "Typing into {}",
            one_line(
                &str_arg("field")
                    .or_else(|| str_arg("selector"))
                    .unwrap_or_else(|| "a field".into()),
                60
            )
        ),
        "brain.search" => match (str_arg("query"), str_arg("project")) {
            (Some(q), _) => format!("Searching notes for {}", one_line(&q, 60)),
            (None, Some(p)) => format!("Listing notes for {}", one_line(&p, 60)),
            (None, None) => "Listing notes".into(),
        },
        "brain.read" => format!(
            "Reading note {}",
            one_line(&str_arg("path").unwrap_or_else(|| "?".into()), 60)
        ),
        "brain.write" => format!(
            "Writing note {}",
            one_line(&str_arg("path").unwrap_or_else(|| "?".into()), 60)
        ),
        "ui.show_file" => format!(
            "Showing {}",
            one_line(&str_arg("path").unwrap_or_else(|| "a file".into()), 60)
        ),
        "ui.show_artifact" => format!(
            "Publishing {}",
            one_line(
                &str_arg("title")
                    .or_else(|| str_arg("id"))
                    .unwrap_or_else(|| "an artifact".into()),
                60
            )
        ),
        _ => {
            let short = short_tool_name(name).replace('_', " ");
            match hint {
                Some(h) => format!("Using {short}: {}", one_line(&h, 60)),
                None => format!("Using {short}"),
            }
        }
    }
}

fn short_tool_name(name: &str) -> &str {
    name.rsplit("__")
        .next()
        .and_then(|s| s.rsplit('.').next())
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
}

pub(super) fn one_line(s: &str, n: usize) -> String {
    parzi_core::text::clip(s.lines().next().unwrap_or("").trim(), n)
}

pub(super) fn session_label(s: &str) -> String {
    if s.len() > 8 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        parzi_core::text::short_id(s).to_string()
    } else {
        one_line(s, 24)
    }
}
