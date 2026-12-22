use parzi_runtime::desk::check_page_url;
use parzi_runtime::rpc::{bool_arg, fail, str_arg};
use serde_json::{json, Value};
use tauri::Manager;

use super::{raise, short_title, Ctx, Out, TabSnap, SETTINGS};

pub(super) async fn page_op(ctx: &Ctx, out: &Out, req: &Value, op: &str) -> Value {
    let session = str_arg(req, "session");
    let (tab, foreign) = match ctx.desk.find_page(&session, &str_arg(req, "tab")) {
        Ok(found) => found,
        Err(e) => return fail(e),
    };
    let verb = match op {
        "tab.read" | "tab.wait" => "read",
        "tab.shot" => "take a screenshot of",
        _ => "click and type in",
    };
    if foreign && !ctx.consent_page(out, &tab, verb).await {
        return fail("not allowed: the person declined in the Parzi window");
    }
    if !foreign {
        ctx.desk.used(&session, &tab.id);
    }
    let args = req.get("args").cloned().unwrap_or_else(|| json!({}));
    let app = &ctx.app;
    let done = match op {
        "tab.read" => {
            let mut window = json!({});
            for k in ["offset", "limit"] {
                if let Some(n) = req.get(k).and_then(Value::as_u64) {
                    window[k] = json!(n);
                }
            }
            crate::pagectl::read(app, &tab.id, &window).await
        }
        "tab.wait" => crate::pagectl::wait(app, &tab.id, &args).await,
        "tab.shot" => crate::pagectl::shot(app, &tab.id)
            .await
            .map(|jpeg| json!({ "jpeg": jpeg })),
        _ => crate::pagectl::act(app, &tab.id, op.trim_start_matches("tab."), &args).await,
    };
    match done {
        Ok(mut v) => {
            if let Value::Object(map) = &mut v {
                map.insert("ok".into(), json!(true));
                map.insert("id".into(), json!(tab.id));
            }
            v
        }
        Err(e) => fail(e),
    }
}

/// An agent never pulls the person to a tab, whatever it asks for. Only the
/// person's own commands (the command line, which sends no session) come forward.
pub(super) fn takes_focus(session: &str, req: &Value) -> bool {
    session.is_empty() && bool_arg(req, "focus", true)
}

pub(super) async fn tab_open(ctx: &Ctx, req: &Value) -> Value {
    let url = match check_page_url(&str_arg(req, "url")) {
        Ok(u) => u,
        Err(e) => return fail(e),
    };
    let session = str_arg(req, "session");
    let focus = takes_focus(&session, req);
    if bool_arg(req, "raise", false) {
        raise(&ctx.app);
    }
    if !session.is_empty() {
        return open_for_agent(ctx, &session, &url, req, focus);
    }
    if let Some(id) = ctx.desk.page_with_url(&url) {
        if focus && ctx.desk.set_active(&id) {
            ctx.tell(json!({ "op": "focus", "id": id }));
        }
        return json!({ "ok": true, "id": id, "url": url, "reused": true });
    }
    let id = format!("tab-{}", uuid::Uuid::new_v4().simple());
    let rev = ctx.desk.record_open(
        TabSnap {
            id: id.clone(),
            kind: "browser".into(),
            title: short_title(&url),
            url: url.clone(),
            ..TabSnap::default()
        },
        focus,
    );
    ctx.tell(json!({ "op": "open", "id": id, "url": url, "rev": rev, "focus": focus }));
    json!({ "ok": true, "id": id, "url": url, "rev": rev })
}

fn open_for_agent(ctx: &Ctx, session: &str, url: &str, req: &Value, focus: bool) -> Value {
    let reuse = if bool_arg(req, "new", false) {
        None
    } else {
        match ctx.desk.own_tab(session, &str_arg(req, "tab")) {
            Ok(t) => t,
            Err(e) => return fail(e),
        }
    };
    if let Some(tab) = reuse {
        if let Err(e) = crate::browser::browser_navigate(ctx.app.clone(), &tab.id, url) {
            return fail(e);
        }
        ctx.desk.navigated(&tab.id, url, session);
        ctx.tell(json!({ "op": "navigate", "id": tab.id, "url": url }));
        if focus && ctx.desk.set_active(&tab.id) {
            ctx.tell(json!({ "op": "focus", "id": tab.id }));
        }
        return json!({ "ok": true, "id": tab.id, "url": url });
    }
    let id = format!("tab-{}", uuid::Uuid::new_v4().simple());
    if let Err(e) = crate::browser::prepare_for_agent(ctx.app.clone(), id.clone(), url) {
        return fail(e);
    }
    let rev = ctx.desk.record_open(
        TabSnap {
            id: id.clone(),
            kind: "browser".into(),
            title: short_title(url),
            url: url.to_string(),
            session_id: session.to_string(),
            cwd: String::new(),
        },
        focus,
    );
    ctx.tell(json!({
        "op": "open", "id": id, "url": url, "rev": rev, "owner": session, "focus": focus,
    }));
    json!({ "ok": true, "id": id, "url": url, "rev": rev })
}

pub(super) fn tab_focus(ctx: &Ctx, req: &Value) -> Value {
    let id = str_arg(req, "id");
    if !ctx.desk.set_active(&id) {
        return fail(format!("no tab `{id}`"));
    }
    if bool_arg(req, "raise", false) {
        raise(&ctx.app);
    }
    ctx.tell(json!({ "op": "focus", "id": id }));
    json!({ "ok": true, "id": id })
}

pub(super) fn tab_close(ctx: &Ctx, req: &Value) -> Value {
    let id = str_arg(req, "id");
    if let Err(e) = ctx.desk.close(&id, &str_arg(req, "session")) {
        return fail(e);
    }
    ctx.tell(json!({ "op": "close", "id": id }));
    json!({ "ok": true, "id": id })
}

async fn front_folder(ctx: &Ctx, tab: Option<&TabSnap>) -> (String, Value) {
    let Some(tab) = tab else {
        return (String::new(), Value::Null);
    };
    let folder = if tab.kind == "session" && !tab.session_id.is_empty() {
        ctx.orch
            .store()
            .get(&tab.session_id)
            .map(|m| m.cwd)
            .unwrap_or_default()
    } else {
        tab.cwd.clone()
    };
    if folder.trim().is_empty() || crate::files::remote_or_device(&folder) {
        return (folder, Value::Null);
    }
    let dir = folder.clone();
    let project =
        tauri::async_runtime::spawn_blocking(move || parzi_core::brain::project_for_folder(&dir))
            .await
            .ok()
            .flatten();
    (
        folder,
        project.map_or(Value::Null, |slug| json!({ "slug": slug })),
    )
}

pub(super) async fn desk_state(ctx: &Ctx, req: &Value) -> Value {
    let session = str_arg(req, "session");
    let (tabs, active) = ctx.desk.snapshot();
    let front = tabs.iter().find(|t| t.id == active);
    let (folder, project) = front_folder(ctx, front).await;
    let focused = ctx
        .app
        .get_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    let running: Vec<Value> = ctx
        .orch
        .store()
        .list()
        .unwrap_or_default()
        .into_iter()
        .filter(|m| {
            matches!(
                m.status,
                parzi_core::store::SessionStatus::Active | parzi_core::store::SessionStatus::Queued
            )
        })
        .map(|m| json!({ "id": m.id, "title": m.title, "status": m.status }))
        .collect();
    if !session.is_empty() {
        let own: Vec<&TabSnap> = tabs
            .iter()
            .filter(|t| t.page() && t.session_id == session)
            .collect();
        let active = front.map(|t| {
            json!({
                "kind": if t.page() { "page" } else { t.kind.as_str() },
                "title": t.title,
            })
        });
        return json!({
            "ok": true,
            "focused": focused,
            "active": active,
            "tabs": own,
            "running": running,
            "folder": folder,
            "project": project,
        });
    }
    json!({
        "ok": true,
        "focused": focused,
        "active": active,
        "tabs": tabs,
        "running": running,
        "folder": folder,
        "project": project,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
        "started": ctx.desk.started,
    })
}

pub(super) async fn desk_open(ctx: &Ctx, req: &Value) -> Value {
    let session = str_arg(req, "session");
    let focus = takes_focus(&session, req);
    let what = str_arg(req, "what");
    let (payload, done) = match what.as_str() {
        "url" | "page" => return tab_open(ctx, req).await,
        "session" => {
            let id = match ctx.orch.store().resolve_id(&str_arg(req, "id")) {
                Ok(id) => id,
                Err(e) => return fail(e.to_string()),
            };
            let title = ctx
                .orch
                .store()
                .get(&id)
                .map(|m| m.title)
                .unwrap_or_default();
            (
                json!({ "op": "show", "what": "session", "id": id, "title": title, "focus": focus }),
                format!("opened session {}", &id[..8.min(id.len())]),
            )
        }
        "settings" => {
            let section = Some(str_arg(req, "section"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "general".into());
            if !SETTINGS.contains(&section.as_str()) {
                return fail(format!(
                    "no settings section `{section}`; one of {}",
                    SETTINGS.join(", ")
                ));
            }
            (
                json!({ "op": "show", "what": "settings", "section": section, "focus": true }),
                format!("opened settings, {section}"),
            )
        }
        "plan" | "work" | "tasks" => (
            json!({ "op": "show", "what": "plan", "focus": true }),
            "opened the plan".to_string(),
        ),
        "home" => (
            json!({ "op": "show", "what": "home", "focus": true }),
            "opened home".to_string(),
        ),
        _ => {
            return fail("what must be session, settings, plan, home or url");
        }
    };
    if bool_arg(req, "raise", false) {
        raise(&ctx.app);
    }
    ctx.tell(payload);
    json!({ "ok": true, "done": done })
}

/// Changes the look and has the window load it. With nothing asked, says
/// how the look is now and which themes there are.
pub(super) async fn desk_theme(ctx: &Ctx, req: &Value) -> Value {
    let ask: parzi_core::theme::ThemeChange = match serde_json::from_value({
        let mut v = req.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("session");
            // Agents send dither as 40 as often as "40".
            for x in o.values_mut() {
                if x.is_number() {
                    *x = Value::String(x.to_string());
                }
            }
        }
        v
    }) {
        Ok(a) => a,
        Err(e) => return fail(format!("desk.theme: {e}")),
    };
    let asked = req
        .as_object()
        .is_some_and(|o| o.keys().any(|k| k != "session"));
    match tauri::async_runtime::spawn_blocking(move || parzi_core::theme::change(&ask)).await {
        Ok(Ok(done)) => {
            if asked {
                ctx.tell(json!({ "op": "theme" }));
            }
            json!({ "ok": true, "done": done })
        }
        Ok(Err(e)) => fail(e.to_string()),
        Err(e) => fail(e.to_string()),
    }
}
/// Agents use Parzi's own interface: list and run its named actions, see
/// what is on screen, click and type there. The window does the work, the
/// same way a person's click does.
pub(super) async fn app_call(ctx: &Ctx, op: &str, req: &Value) -> Value {
    let mut call = req.clone();
    if let Some(o) = call.as_object_mut() {
        o.insert("kind".into(), json!(op.trim_start_matches("app.")));
    }
    match ctx.ui_call(call).await {
        Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(false) => v,
        Ok(v) => json!({ "ok": true, "result": v }),
        Err(e) => fail(e),
    }
}

pub(super) fn desk_notify(ctx: &Ctx, req: &Value) -> Value {
    let text: String = str_arg(req, "text").chars().take(300).collect();
    if text.is_empty() {
        return fail("a notification needs text");
    }
    let session = str_arg(req, "session");
    ctx.tell(json!({ "op": "notify", "text": text, "session": session }));
    let _ = ctx
        .desk
        .events
        .send(json!({ "kind": "notify", "text": text, "session": session }));
    if let Some(w) = ctx.app.get_window("main") {
        if !w.is_focused().unwrap_or(false) {
            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
    }
    json!({ "ok": true })
}

pub(super) async fn desk_screenshot(ctx: &Ctx) -> Value {
    let Some(wv) = ctx.app.get_webview("main") else {
        return fail("the window is not up");
    };
    #[cfg(windows)]
    {
        use base64::Engine as _;
        match tauri::async_runtime::spawn_blocking(move || crate::dwm::capture_page(&wv)).await {
            Ok(Ok(jpeg)) => json!({
                "ok": true,
                "jpeg": base64::engine::general_purpose::STANDARD.encode(jpeg),
            }),
            Ok(Err(e)) => fail(e),
            Err(e) => fail(e.to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = wv;
        fail("window screenshots need Windows")
    }
}
