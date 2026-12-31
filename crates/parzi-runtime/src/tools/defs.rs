//! The definitions of Parzi's own tools, as agents are offered them.

use super::ToolDef;

pub fn all_defs() -> Vec<ToolDef> {
    let mut d = ui_defs();
    d.extend(browser_defs());
    d.extend(desk_defs());
    d.extend(brain_defs());
    d.extend(session_defs());
    d.extend(team_defs());
    d.extend(question_defs());
    d.extend(plan_defs());
    d.extend(project_defs());
    d.extend(shell_defs());
    d.extend(wait_defs());
    d.push(look_def());
    d
}

fn ui_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "ui.show_artifact".into(),
            description: "A versioned card with copy and save, for what the person keeps: code longer than a screen, a diff, or a document. Not for a picture that belongs to what you are saying: write that into your reply as ![caption](full path) on its own line, right where it is talked about. FIRST say in one or two sentences what it is, THEN one call with the complete content; never paste it into chat too. Reuse an id for a new version. Kinds: code (set language), diff, markdown (a document), json, csv, text, image (content is the picture's full path; only for a picture on its own, with no text around it), preview. Not for charts (a viz block in your reply), diagrams (the diagonaldiagrams connector), or tables of numbers (markdown); hand built html and svg are refused. preview shows a real Parzi component, for showing or redesigning Parzi itself: content is a JSON string such as {\"component\":\"omnibar\",\"variant\":1} (1 is the agent composer, 2 is web), with optional tokens (bg, text, accent, panel as #hex; radius and space as Npx) and props (input, permission, folder, branch, model, hero). Never send the person to a tab or window to see it.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "slug [a-z0-9-], reused across versions"},
                    "title": {"type": "string"},
                    "kind": {"type": "string", "enum": ["code","markdown","json","csv","diff","text","preview","image"]},
                    "language": {"type": "string"},
                    "content": {"type": "string"},
                },
                "required": ["content"],
            }),
        },
        ToolDef {
            name: "ui.show_file".into(),
            description: "Put a file in front of the person: it opens in a tab under this session, markdown rendered. For something they should read now, such as a plan, a doc you wrote, or a file you are pointing at. path: an absolute path, a path relative to this session's folder, or a note in the brain (projects/parzi.md). Say in a sentence what it is; do not paste it into chat too. A file to keep that is not on disk yet is ui_show_artifact.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
            }),
        },
        ToolDef {
            name: "ui.offer_replies".into(),
            description: "End a turn that leaves the person a decision with one to three reply buttons under your reply: a go-ahead, a choice between two ways, approve or not. Call it last, after your final text. Labels are one to four words (\"Release 0.1.36\", \"Not yet\"); your recommendation goes first. A click sends its message (or the label) as the person's reply. Optional question: the decision in one short line. Skip it when nothing waits on them, and never for questions you need answered mid-turn (that is ask.user).".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "question": {"type": "string", "description": "the decision, one short line"},
                    "replies": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 3,
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": {"type": "string", "description": "1-4 words, max 30 characters"},
                                "message": {"type": "string", "description": "what the click sends, when the label alone is too short"},
                            },
                            "required": ["label"],
                        },
                    },
                },
                "required": ["replies"],
            }),
        },
    ]
}

fn tab_arg() -> serde_json::Value {
    serde_json::json!({"type": "string", "description": "a tab id from browser.open; default: the tab you used last"})
}

pub(super) fn browser_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "browser.open".into(),
            description: "Open a URL in one of your page tabs and return its tab id. Without tab or new, your last tab navigates (a first call opens one). new=true opens another tab; tab=<id> navigates that one. Tabs always open in the background, so they never pull the human away from what they are doing. A bare host is https, a phrase is a search.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string"},
                    "new": {"type": "boolean"},
                    "tab": tab_arg(),
                },
                "required": ["url"],
            }),
        },
        ToolDef {
            name: "browser.tabs".into(),
            description: "List your page tabs (id, title, URL) and the title of the tab the human is looking at. all=true asks the human first and lists every tab with its URL.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"all": {"type": "boolean"}},
            }),
        },
        ToolDef {
            name: "browser.read".into(),
            description: "Read a page tab: title, URL, text (same-origin frames included) and the controls you can click or type into. Text comes in pages: offset and limit (default 4000, max 20000 chars); the reply says where the next page starts. tab=active reads the human's own current page, which they must allow.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "tab": tab_arg(),
                    "offset": {"type": "number"},
                    "limit": {"type": "number"},
                },
            }),
        },
        ToolDef {
            name: "browser.click".into(),
            description: "Click a control on a page tab, picked by its visible text or a CSS selector.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "selector": {"type": "string"},
                    "tab": tab_arg(),
                },
            }),
        },
        ToolDef {
            name: "browser.type".into(),
            description: "Type into a field on a page tab (inputs, text areas and rich editors), picked by its label or a CSS selector; default: the focused field. Replaces the text unless append=true. submit=true then presses Enter once.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "field": {"type": "string"},
                    "selector": {"type": "string"},
                    "append": {"type": "boolean"},
                    "submit": {"type": "boolean"},
                    "tab": tab_arg(),
                },
                "required": ["text"],
            }),
        },
        ToolDef {
            name: "browser.press".into(),
            description: "Press a key on a page tab: Enter, Tab, Escape, Backspace, Delete, Space, ArrowUp/Down/Left/Right, Home, End, PageUp, PageDown, a single character, or a chord like ctrl+a. Goes to the element a selector picks, else the focused one.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "key": {"type": "string"},
                    "selector": {"type": "string"},
                    "tab": tab_arg(),
                },
                "required": ["key"],
            }),
        },
        ToolDef {
            name: "browser.select".into(),
            description: "Choose an option in a dropdown (a select element) on a page tab, by the option's text or value. Pick the dropdown by its label or a CSS selector.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "option": {"type": "string"},
                    "field": {"type": "string"},
                    "selector": {"type": "string"},
                    "tab": tab_arg(),
                },
                "required": ["option"],
            }),
        },
        ToolDef {
            name: "browser.scroll".into(),
            description: "Scroll a page tab: to is down (default), up, top or bottom; or bring the element a CSS selector picks into view.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "to": {"type": "string", "enum": ["down", "up", "top", "bottom"]},
                    "selector": {"type": "string"},
                    "tab": tab_arg(),
                },
            }),
        },
        ToolDef {
            name: "browser.wait".into(),
            description: "Wait until a CSS selector matches a visible element, or a text appears on the page (gone=true: until it disappears). timeout_ms defaults to 10000, at most 60000.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "selector": {"type": "string"},
                    "text": {"type": "string"},
                    "gone": {"type": "boolean"},
                    "timeout_ms": {"type": "number"},
                    "tab": tab_arg(),
                },
            }),
        },
        ToolDef {
            name: "browser.shot".into(),
            description: "Screenshot a page tab and see it, to verify layouts, diagrams and rendered pages. Also saved as a JPEG; you get its path.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"tab": tab_arg()},
            }),
        },
        ToolDef {
            name: "browser.close".into(),
            description: "Close one of your page tabs.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"tab": tab_arg()},
                "required": ["tab"],
            }),
        },
    ]
}

pub(super) fn desk_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "app.do".into(),
            description: "Do something in Parzi's own window the way the person's click would: tabs, sessions, the composer (model, effort, permission), the side bar and its files, settings, the theme and more. Call it with no action to list the actions and their arguments (query narrows the list). For anything not listed, use app_screen and app_click.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "description": "an action id, such as tabs.new; leave out to list them"},
                    "args": {"type": "object"},
                    "query": {"type": "string", "description": "with no action: only actions matching this"},
                },
            }),
        },
        ToolDef {
            name: "app.screen".into(),
            description: "Everything the person can press or fill in Parzi's window right now: buttons, tabs, switches, menu items, fields and their values, each with a ref and the card or page it sits in. Use the ref with app_click or app_type. Open a page first (app_do settings.open) to see its controls.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"query": {"type": "string", "description": "only items whose label or place contains this"}},
            }),
        },
        ToolDef {
            name: "app.click".into(),
            description: "Click a control in Parzi's window by its ref from app_screen. A control that deletes, removes, resets or signs out waits for the person's yes. Look again with app_screen after a click that opens a menu or a page.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"ref": {"type": "integer"}},
                "required": ["ref"],
            }),
        },
        ToolDef {
            name: "app.type".into(),
            description: "Fill a field in Parzi's window by its ref from app_screen, replacing what is there. enter: true presses Enter after.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "ref": {"type": "integer"},
                    "text": {"type": "string"},
                    "enter": {"type": "boolean"},
                },
                "required": ["ref", "text"],
            }),
        },
        ToolDef {
            name: "desk.theme".into(),
            description: "Change how Parzi looks, right away: a theme by name (pack: journal, tokyo and midnight, which are dark, newspaper, which is light, or one the person saved), single colours as #hex (background; card, the main surface; raised, what sits on a card such as buttons and menus; outline, hairlines only; text; accent. card, raised and outline take \"auto\" to work them out from text and background), how the Home wallpaper shows (wallpaper: band or full), how far it fades into the background colour (vignette: 0 to 100 percent, or off) and the dither over it (dither: strength 0 to 100 percent, or off; dither_size: dot size 1 to 6 pixels). Leave out what should stay. With nothing given it lists the themes and the current look. Do this yourself when the person asks; do not send them to Settings.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "pack": {"type": "string", "description": "theme name"},
                    "accent": {"type": "string"},
                    "background": {"type": "string"},
                    "text": {"type": "string"},
                    "card": {"type": "string"},
                    "raised": {"type": "string"},
                    "outline": {"type": "string"},
                    "wallpaper": {"type": "string", "enum": ["band", "full"]},
                    "vignette": {"type": ["string", "number"], "description": "how far the wallpaper fades into the background colour, 0 to 100 percent, or off"},
                    "dither": {"type": ["string", "number"], "description": "strength, 0 to 100 percent, or off"},
                    "dither_size": {"type": ["string", "number"], "description": "dot size, 1 to 6 pixels"},
                },
            }),
        },
        ToolDef {
            name: "desk.screenshot".into(),
            description: "Screenshot the Parzi window itself (its tabs, threads and panels; page tabs show as blank) and see it. Also saved as a JPEG; you get its path.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {},
            }),
        },
    ]
}

pub fn brain_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "brain.search".into(),
            description: "Search the user's notes vault (the brain) by title and text: a note matches when it holds every word of the query, title matches first, up to 20 with a snippet each. With no query it lists the vault instead: projects with their folders, and each note's path, title, summary and whether it is pinned (attached to sessions in full); pass project (a slug, or all) to list only those.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"query": {"type": "string"}, "project": {"type": "string"}},
            }),
        },
        ToolDef {
            name: "brain.read".into(),
            description: "Read one note from the user's notes vault (the brain) by its path relative to the vault, e.g. projects/parzi.md, as given by brain.search or the on-demand notes listed in your instructions. Returns the raw markdown, frontmatter included.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
            }),
        },
        ToolDef {
            name: "brain.write".into(),
            description: "Create or replace a vault note (path relative to the vault, ends .md; content is the whole file). To attach it to a project: frontmatter `projects: [slug]` or a [[slug]] link; `[all]` attaches it everywhere. Start the body with a one-line summary. Read a note before replacing it and keep its frontmatter.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"},
                },
                "required": ["path", "content"],
            }),
        },
        ToolDef {
            name: "brain.delete".into(),
            description: "Delete a note from the user's notes vault (path relative to the vault, as given by brain.search). Use it for notes that are wrong or obsolete; a project goes with project.delete.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
            }),
        },
    ]
}

fn shell_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "shell.exec".into(),
            description: "Run a shell command and wait for it. Still going after 120s, it moves to the background and you get its id; with timeout_ms (up to 600000) it waits that long instead, then stops it. tail gives only the last lines. Long output is cut to its end; the path of the full log comes back. Pass workdir instead of cd. Stdin is closed: non-interactive flags only; what the person has to answer goes in shell.ask.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "cmd": {"type": "string"},
                    "description": {"type": "string", "description": "A few words on what this is for, shown to the person: \"Run the UI tests\"."},
                    "workdir": {"type": "string"},
                    "timeout_ms": {"type": "number", "description": "Milliseconds to wait before stopping it, up to 600000. Give a slow test suite its own."},
                    "tail": {"type": "number", "description": "Only the last this many lines of output."},
                },
                "required": ["cmd"],
            }),
        },
        ToolDef {
            name: "shell.start".into(),
            description: "Start a long-running command (dev server, watcher, build) in the background. Returns a shell id immediately; wait for it with wait, peek with shell.logs, stop with shell.kill.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "cmd": {"type": "string"},
                    "description": {"type": "string", "description": "A few words on what this is for, shown to the person: \"Run the UI tests\"."},
                    "workdir": {"type": "string"},
                },
                "required": ["cmd"],
            }),
        },
        ToolDef {
            name: "shell.ask".into(),
            description: "Run a command only the person can finish: a sign-in, a password or passphrase, sudo, a yes/no, a menu. It opens in a terminal beside the chat, they answer it there, and you get its exit code and what it showed when it ends. Returns after timeout_ms (default and max 600000) if it is still open; it keeps running, and wait, shell.logs and shell.kill take its id. Do not use it for commands that need nobody, and never ask for a password in the chat.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "cmd": {"type": "string"},
                    "reason": {"type": "string", "description": "What the person has to do, in one short sentence shown above the terminal: \"Sign in to GitHub so I can open the pull request.\""},
                    "workdir": {"type": "string"},
                    "timeout_ms": {"type": "number"},
                },
                "required": ["cmd", "reason"],
            }),
        },
        ToolDef {
            name: "shell.logs".into(),
            description: "Read new output from a background shell. Pass back next_offset to walk forward. For a terminal from shell.ask: what it shows, and whether it waits for the person.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "offset": {"type": "number"},
                    "tail": {"type": "number"},
                },
                "required": ["id"],
            }),
        },
        ToolDef {
            name: "shell.kill".into(),
            description: "Kill a background shell or a shell.ask terminal, with its whole process tree.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"id": {"type": "string"}},
                "required": ["id"],
            }),
        },
    ]
}

fn wait_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "wait".into(),
            description: "Wait for anything: a pull request to merge, CI to finish, a command to succeed, background shells, other sessions, or a delay. Parzi does the watching: what is over within 45 seconds comes back at once, and for the rest you end your turn and are woken with the outcome, even hours later or after a restart. Never poll with sleep, `gh run watch` or repeated calls; use this. The person sees what you wait for and can stop it.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "pr": {"type": "string", "description": "A pull request: its number, branch or address. Waits until it merges or closes, or its checks fail."},
                    "until": {"type": "string", "enum": ["merged", "checks"], "description": "With pr: checks waits only until its checks are over."},
                    "ci": {"type": "string", "description": "CI: a run's number or address, or a pushed commit or branch (HEAD for yours) to wait for all its runs. Says which jobs failed."},
                    "cmd": {"type": "string", "description": "Anything else: a command run again and again until it exits 0, like a site that has to answer."},
                    "every": {"type": "number", "description": "Seconds between two tries of cmd (default 30)."},
                    "shells": {"type": "array", "items": {"type": "string"}, "description": "Ids from shell.start or shell.ask."},
                    "sessions": {"type": "array", "items": {"type": "string"}, "description": "Session ids from session.spawn or session.list."},
                    "seconds": {"type": "number", "description": "A plain delay."},
                    "for": {"type": "string", "description": "What it is in a few words, as the person reads it after \"Waiting for\": the deploy to go live. Leave it out for a pr or ci."},
                    "any": {"type": "boolean", "description": "Wake on the first of several instead of all of them."},
                    "timeout_ms": {"type": "number", "description": "Give up after this long; leave it out unless you need it (default a day, at most a week)."},
                },
            }),
        },
    ]
}

fn look_def() -> ToolDef {
    ToolDef {
        name: "look".into(),
        description: "See a picture file (PNG, JPEG, GIF, WebP) or the pages of a PDF with your own eyes. Use it for scans, handwriting, formulas, figures and layouts, and whenever a file viewer gives you bytes, no text or an error; no need to convert or OCR anything first. For a PDF, pages says which (up to 8 a call); without it you get the first ones and how many there are.".into(),
        schema: serde_json::json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "The file; relative to your folder, or a full path."},
                "pages": {"type": "string", "description": "PDF pages, like 3, 2-5 or 1,4,6-8."},
            },
            "required": ["path"],
        }),
    }
}

fn question_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "ask.user".into(),
            description: "Ask the user mid-turn and wait for the answer. At a real fork (which approach, which scope, proceed or stop) give up to six options, each a short label, with a description when the choice needs a line of why or what follows; put your recommendation first and say so; multi: true when several may be picked. They may also answer in their own words, or skip (then decide yourself and say what you assumed). When you need them to give you something instead (a picture, a file, text only they have), leave out options and set kind to image, file or text; reserve that for real needs.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "question": {"type": "string"},
                    "options": {
                        "type": "array",
                        "maxItems": 6,
                        "items": {
                            "anyOf": [
                                {"type": "string"},
                                {
                                    "type": "object",
                                    "properties": {
                                        "label": {"type": "string"},
                                        "description": {"type": "string"},
                                    },
                                    "required": ["label"],
                                },
                            ],
                        },
                    },
                    "multi": {"type": "boolean"},
                    "kind": {"type": "string", "enum": ["text", "file", "image"]},
                },
                "required": ["question"],
            }),
        },
    ]
}

fn plan_defs() -> Vec<ToolDef> {
    let items = serde_json::json!({
        "type": "array",
        "maxItems": 20,
        "items": {
            "type": "object",
            "properties": {
                "title": {"type": "string", "description": "a short imperative"},
                "state": {"type": "string", "enum": ["pending", "active", "done"]},
                "detail": {"type": "string", "description": "what the step involves and why, a line or two (shown when proposing)"},
            },
            "required": ["title"],
        },
    });
    vec![
        ToolDef {
            name: "plan.read".into(),
            description: "Read a session's plan: its steps marked done, active or pending. Leave session out for this session's own plan; pass another session's id to read one in this project. Read-only.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"session": {"type": "string"}},
            }),
        },
        ToolDef {
            name: "plan.write".into(),
            description: "Set this session's plan: its checklist for work of three steps or more, kept on the session (it survives restarts and a switch to another agent) and shown in the thread. Send the whole list each time; it replaces the last one. Each step a short imperative and a state: pending, active or done. Keep one step active while you work and mark each done as it is; an empty list clears it. propose: true asks the person first and saves only when they accept; use it once, for the plan of a larger piece of work before you start, and make it worth reading: a summary (what you will do and why, two to four sentences), a detail on each step, and doc, the path of the full plan you wrote as a markdown file in your scratch folder (approach, files, risks, how you will check it). If they answer with changes instead, revise and propose again. Progress updates never propose. Work for later, outside this session, is session.draft.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "items": items,
                    "propose": {"type": "boolean"},
                    "summary": {"type": "string", "description": "when proposing: what the plan does and why, two to four sentences"},
                    "doc": {"type": "string", "description": "when proposing: path of the full plan, a markdown file you wrote"},
                },
                "required": ["items"],
            }),
        },
    ]
}

fn project_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "project.create".into(),
            description: "Create a real project: makes the folder, registers it in the brain, and moves this session into it. Use it when the work deserves a home instead of scratch, then build inside it. `folder` as a bare name (\"strohmann\") goes beside the person's other projects; a full path elsewhere asks them first.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {"type": "string"},
                    "folder": {"type": "string"},
                },
                "required": ["title", "folder"],
            }),
        },
        ToolDef {
            name: "project.switch".into(),
            description: "Move this session into another existing project when the work turns out to belong there, such as being asked about project y from project x. The human approves it unless they gave you full access. slug comes from brain.search with no query. Shell commands run in the new folder right away.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "slug": {"type": "string"},
                },
                "required": ["slug"],
            }),
        },
        ToolDef {
            name: "project.archive".into(),
            description: "Archive or unarchive a project by slug (archived defaults true). Archived projects stay on disk but leave every list, routing match, and catalog. Pass archived false to bring one back.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "slug": {"type": "string"},
                    "archived": {"type": "boolean"},
                },
                "required": ["slug"],
            }),
        },
        ToolDef {
            name: "project.plan".into(),
            description: "The project's plan: a short goal and an ordered list of targets, shown to the person above the composer. With no goal or targets it reads the plan, with each target's state (todo, working, done). Pass goal and/or the full ordered targets list to change it: add, reorder, finish ({\"title\", \"done\": true}) or drop targets. Link work to a target with `target` on session_draft or session_spawn.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "goal": {"type": "string"},
                    "targets": {
                        "type": "array",
                        "items": {"type": "object", "properties": {"title": {"type": "string"}, "done": {"type": "boolean"}}, "required": ["title"]},
                        "description": "the whole list, in order",
                    },
                    "project": {"type": "string", "description": "a project slug; leave out for this session's project"},
                },
            }),
        },
        ToolDef {
            name: "project.delete".into(),
            description: "Delete a project by slug: removes its project note. Mapped notes keep their frontmatter; mappings to a missing slug are ignored. The folder on disk is left alone.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"slug": {"type": "string"}},
                "required": ["slug"],
            }),
        },
    ]
}

fn team_defs() -> Vec<ToolDef> {
    vec![ToolDef {
        name: "models.list".into(),
            description: "List the models you can staff a subsession with: the real model ids of every agent that can run now, and which agents can't and why. Check this before passing `model` to session.spawn.".into(),
        schema: serde_json::json!({
            "type": "object",
            "properties": {},
        }),
    }]
}

fn session_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "session.spawn".into(),
            description: "Start a subsession: a background agent working its own prompt with the same tools you have. It inherits your project, folder and model; to use another model, pass an id from models.list. Anything else is refused and nothing starts. wait=true (default) blocks until it finishes and returns its result; wait=false returns its session id at once, and Parzi messages you when it ends (waking you if you are idle), so never poll.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {"type": "string"},
                    "prompt": {"type": "string"},
                    "is_subsession": {"type": "boolean"},
                    "model": {"type": "string", "description": "An id from models.list, such as claude/opus. Leave it out to use your own model."},
                    "effort": {"type": "string"},
                    "wait": {"type": "boolean"},
                    "plan": {
                        "type": "array",
                        "maxItems": 20,
                        "description": "The steps the subsession works through: it starts with them as its own plan and ticks them off; read its progress with plan.read.",
                        "items": {"type": "object", "properties": {"title": {"type": "string"}, "detail": {"type": "string"}}, "required": ["title"]},
                    },
                },
                "required": ["prompt"],
            }),
        },
        ToolDef {
            name: "session.send".into(),
            description: "Send a follow-up message to another session (for example a background subsession) and optionally wait for its reply.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "session_id": {"type": "string"},
                    "message": {"type": "string"},
                    "kind": {"type": "string"},
                    "effort": {"type": "string"},
                    "wait": {"type": "boolean"},
                },
                "required": ["session_id", "message"],
            }),
        },
        ToolDef {
            name: "session.read".into(),
            description: "Read what another session (for example a background subsession) has produced. tail_events caps how many recent events come back.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "session_id": {"type": "string"},
                    "tail_events": {"type": "number"},
                },
                "required": ["session_id"],
            }),
        },
        ToolDef {
            name: "session.rename".into(),
            description: "Rename this session (only your own): 2 to 5 words in sentence case that say what it is about, at most 60 chars. A session starts out named after the first words of its first message.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"title": {"type": "string"}},
                "required": ["title"],
            }),
        },
        ToolDef {
            name: "session.draft".into(),
            description: "Write down work for later as a draft session in this project: a short title, a brief (what to do and why, written as the first message to the agent that will do it, with any ordering such as \"after the login fix lands\") and optionally a rough plan. Nothing runs: the person sees it under Drafts and starts it or deletes it. Use it for follow-ups you notice but should not do now, instead of describing them in prose.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {"type": "string", "description": "A few words, like a session title."},
                    "brief": {"type": "string"},
                    "plan": {
                        "type": "array",
                        "maxItems": 20,
                        "items": {"type": "object", "properties": {"title": {"type": "string"}}, "required": ["title"]},
                    },
                },
                "required": ["title", "brief"],
            }),
        },
        ToolDef {
            name: "session.list".into(),
            description: "List this project's sessions with their status (running, queued, idle, done, stopped or draft) and plan progress; check what is running or drafted before staffing, so work is not done twice. only_subsessions=true shows only the subsessions of the calling session.".into(),
            schema: serde_json::json!({
                "type": "object",
                "properties": {"only_subsessions": {"type": "boolean"}},
            }),
        },
    ]
}
