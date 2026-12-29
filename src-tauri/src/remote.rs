use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parzi_core::store::{Event, SessionMeta};
use parzi_providers::ProviderStatus;
use parzi_runtime::remote::{self, Link, Progress, SetupOptions, Target, Transport, REMOTE_BIN};
use parzi_runtime::terminal::Info;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

pub const PREFIX: &str = "r:";
pub const MIRROR: &str = "m:";
/// How long to leave a machine that did not answer: a minute at first, then
/// twice as long after each try, half an hour at most.
const RETRY_FIRST: Duration = Duration::from_secs(60);
const RETRY_MOST: Duration = Duration::from_secs(30 * 60);
const SYNC_EVERY: Duration = Duration::from_secs(120);
const SYNC_SETTLE: Duration = Duration::from_secs(3);

#[must_use]
pub fn remote_id(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX)
}

#[must_use]
pub fn mirror_id(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(MIRROR)?.split_once(':')
}

fn tag(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The remote did not answer: when it last failed to, and how often in a row.
#[derive(Clone, Copy)]
struct Away {
    at: Instant,
    tries: u32,
}

impl Away {
    fn again(last: Option<Self>) -> Self {
        Self {
            at: Instant::now(),
            tries: last.map_or(1, |l| l.tries.saturating_add(1)),
        }
    }

    fn wait(self) -> Duration {
        let twice = 2u32.saturating_pow(self.tries.saturating_sub(1).min(16));
        RETRY_FIRST.saturating_mul(twice).min(RETRY_MOST)
    }
}

#[derive(Default)]
pub struct RemoteState {
    link: Mutex<Option<Arc<Link>>>,
    busy: AtomicBool,
    sessions: std::sync::Mutex<Vec<SessionMeta>>,
    away: std::sync::Mutex<Option<Away>>,
    opening: AtomicBool,
    syncing: Mutex<()>,
    sync_pending: AtomicBool,
    synced_at: std::sync::Mutex<i64>,
}

#[derive(serde::Serialize)]
pub struct RemoteInfo {
    pub label: String,
    pub user: String,
    pub host: String,
    pub version: String,
    pub linked_at: i64,
    pub alive: bool,
    pub synced_at: i64,
    pub device: String,
}

impl RemoteState {
    /// Whether to leave the remote alone for now. Only what Parzi does by
    /// itself asks; a sync or a link asked for by hand always tries.
    fn resting(&self) -> bool {
        self.away
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some_and(|a| a.at.elapsed() < a.wait())
    }
}

fn info(saved: &remote::Saved, alive: bool, synced_at: i64) -> RemoteInfo {
    RemoteInfo {
        label: saved.target.label(),
        user: saved.target.user.clone(),
        host: match saved.target.port {
            Some(p) => format!("{}:{p}", saved.target.host),
            None => saved.target.host.clone(),
        },
        version: saved.version.clone(),
        linked_at: saved.linked_at,
        alive,
        synced_at,
        device: parzi_core::device::id(),
    }
}

pub(crate) async fn sync_now(app: &AppHandle) -> Result<String, String> {
    let st = app.state::<RemoteState>();
    let _one = st.syncing.lock().await;
    let link = link(app, &st).await?;
    let server = remote::load_saved()
        .map(|s| s.target.label())
        .ok_or("no remote is set up")?;
    let local = app.state::<crate::AppState>();
    let done = parzi_runtime::sync::everything(&link, local.orch.store(), &server).await;
    if let parzi_runtime::sync::SettingsOutcome::Pulled(cfg) = &done.settings {
        local.orch.apply_config((**cfg).clone()).await;
        status(app, "settings", "");
    }
    if done.brain.changed() {
        status(app, "brain", "");
    }
    *st.synced_at.lock().unwrap_or_else(|p| p.into_inner()) = parzi_core::now_ms_i64();
    let summary = done.summary();
    if done.errors.is_empty() {
        status(app, "synced", summary.clone());
        Ok(summary)
    } else {
        let why = done.errors.join("; ");
        status(app, "error", format!("Sync with {server}: {why}"));
        Err(why)
    }
}

pub(crate) fn sync_soon(app: &AppHandle) {
    if remote::load_saved().is_none() {
        return;
    }
    let st = app.state::<RemoteState>();
    // Linking again syncs by itself, so nothing is lost by waiting.
    if st.resting() {
        return;
    }
    if st.sync_pending.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SYNC_SETTLE).await;
        app.state::<RemoteState>()
            .sync_pending
            .store(false, Ordering::Release);
        if let Err(e) = sync_now(&app).await {
            tracing::info!("sync skipped: {e}");
        }
    });
}

pub(crate) fn start_ticker(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(SYNC_EVERY).await;
            let live = {
                let st = app.state::<RemoteState>();
                let slot = st.link.lock().await;
                slot.as_ref().is_some_and(|l| l.alive())
            };
            if live {
                let _ = sync_now(&app).await;
            }
        }
    });
}

fn status(app: &AppHandle, state: &str, detail: impl Into<String>) {
    let _ = app.emit(
        "parzi://remote",
        json!({ "state": state, "detail": detail.into() }),
    );
}

fn older(a: &str, b: &str) -> bool {
    let key = |v: &str| -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    key(a) < key(b)
}

pub(crate) async fn link(app: &AppHandle, state: &RemoteState) -> Result<Arc<Link>, String> {
    let mut slot = state.link.lock().await;
    if let Some(l) = slot.as_ref().filter(|l| l.alive()) {
        return Ok(l.clone());
    }
    let mut saved = remote::load_saved().ok_or("no remote is set up")?;
    let label = saved.target.label();
    let opened = Link::open(&Transport::ssh(&saved.target)).await;
    let mut link = match opened {
        Ok(l) => l,
        Err(e) => {
            let mut away = state.away.lock().unwrap_or_else(|p| p.into_inner());
            *away = Some(Away::again(*away));
            return Err(format!("{label}: {e}"));
        }
    };
    let ours = env!("CARGO_PKG_VERSION");
    if older(&link.version, ours) {
        status(
            app,
            "updating",
            format!("Updating Parzi on {label} to {ours}…"),
        );
        drop(link);
        let quiet = |_: Progress| {};
        match remote::upgrade(&saved, &quiet).await {
            Ok(next) => {
                saved = next;
                status(app, "ready", format!("Parzi on {label} is now {ours}"));
            }
            Err(e) => status(
                app,
                "error",
                format!("Could not update Parzi on {label}: {e}"),
            ),
        }
        link = Link::open(&Transport::ssh(&saved.target))
            .await
            .map_err(|e| format!("{label}: {e}"))?;
    }
    let events = link.subscribe().await?;
    let link = Arc::new(link);
    *slot = Some(link.clone());
    *state.away.lock().unwrap_or_else(|p| p.into_inner()) = None;
    tokio::spawn(forward(app.clone(), events));
    status(app, "up", label);
    sync_soon(app);
    Ok(link)
}

async fn forward(app: AppHandle, mut rx: tokio::sync::mpsc::UnboundedReceiver<Value>) {
    while let Some(mut ev) = rx.recv().await {
        match ev.get("kind").and_then(Value::as_str) {
            Some("resync" | "lagged") => {
                status(&app, "resync", "");
                continue;
            }
            None => continue,
            Some(_) => {}
        }
        let ended = matches!(
            ev.get("kind").and_then(Value::as_str),
            Some("done" | "paused" | "error")
        );
        retag(&mut ev);
        let _ = app.emit("parzi://run-event", &ev);
        if ended {
            sync_soon(&app);
        }
    }
    status(&app, "down", "");
}

fn retag(ev: &mut Value) {
    for field in ["session", "key"] {
        if let Some(s) = ev.get(field).and_then(Value::as_str).map(tag) {
            ev[field] = json!(s);
        }
    }
    if let Some(call) = ev.get_mut("call") {
        if let Some(s) = call.get("session").and_then(Value::as_str).map(tag) {
            call["session"] = json!(s);
        }
    }
}

fn wait_for(op: &str) -> Duration {
    match op {
        "providers" | "doctor" | "session.compact" => Duration::from_secs(100),
        "session.send" | "session.kill" | "session.delete" => Duration::from_secs(70),
        _ => Duration::from_secs(30),
    }
}

pub(crate) async fn call(
    app: &AppHandle,
    state: &RemoteState,
    op: &str,
    body: Value,
) -> Result<Value, String> {
    link(app, state).await?.call(op, body, wait_for(op)).await
}

fn tagged_meta(v: Value) -> Option<SessionMeta> {
    let mut meta: SessionMeta = serde_json::from_value(v).ok()?;
    meta.id = tag(&meta.id);
    meta.parent_id = meta.parent_id.as_deref().map(tag);
    Some(meta)
}

pub(crate) async fn sessions(app: &AppHandle, state: &RemoteState) -> Vec<SessionMeta> {
    if remote::load_saved().is_none() {
        return vec![];
    }
    let live = match state.link.try_lock() {
        Ok(slot) => slot.as_ref().filter(|l| l.alive()).cloned(),
        Err(_) => None,
    };
    let Some(link) = live else {
        connect_in_background(app, state);
        return state
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
    };
    // The list is read after every reply: a slow remote must not hold the
    // sidebar. Past a short wait the rows it had last time go back now, and
    // the window is told to read again once the fresh ones are in.
    let task = {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let st = app.state::<RemoteState>();
            refresh_rows(&st, link).await;
        })
    };
    let mut task = task;
    if tokio::time::timeout(Duration::from_millis(400), &mut task)
        .await
        .is_err()
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if task.await.is_ok() {
                let _ = app.emit("parzi://resync", ());
            }
        });
    }
    state
        .sessions
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Reads the remote's sessions and the devices mirrored there into the cache.
async fn refresh_rows(state: &RemoteState, link: Arc<Link>) {
    let fresh = tokio::time::timeout(
        Duration::from_secs(4),
        link.call("session.list", json!({}), Duration::from_secs(4)),
    )
    .await;
    if let Ok(Ok(v)) = fresh {
        let mut rows: Vec<SessionMeta> = v
            .get("sessions")
            .and_then(Value::as_array)
            .map(|a| a.iter().cloned().filter_map(tagged_meta).collect())
            .unwrap_or_default();
        let me = parzi_core::device::id();
        if let Ok(Ok(m)) = tokio::time::timeout(
            Duration::from_secs(4),
            link.call("mirror.list", json!({}), Duration::from_secs(4)),
        )
        .await
        {
            for card in m
                .get("sessions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let device = card.get("device").and_then(Value::as_str).unwrap_or("");
                if device.is_empty() || device == me {
                    continue;
                }
                if let Some(meta) = mirrored_meta(card) {
                    rows.push(meta);
                }
            }
        }
        *state.sessions.lock().unwrap_or_else(|p| p.into_inner()) = rows;
    }
}

fn connect_in_background(app: &AppHandle, state: &RemoteState) {
    if state.resting() || state.opening.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app.state::<RemoteState>();
        if let Err(e) = link(&app, &st).await {
            tracing::info!("remote not linked: {e}");
        }
        st.opening.store(false, Ordering::Release);
    });
}

fn mirrored_meta(card: &Value) -> Option<SessionMeta> {
    let device = card.get("device").and_then(Value::as_str)?;
    let name = card.get("name").and_then(Value::as_str).unwrap_or(device);
    let mut meta: SessionMeta = serde_json::from_value(card.get("session")?.clone()).ok()?;
    meta.id = format!("{MIRROR}{device}:{}", meta.id);
    meta.parent_id = meta.parent_id.map(|p| format!("{MIRROR}{device}:{p}"));
    meta.title = format!("{} · {name}", meta.title);
    if matches!(
        meta.status,
        parzi_core::store::SessionStatus::Active | parzi_core::store::SessionStatus::Queued
    ) {
        meta.status = parzi_core::store::SessionStatus::Idle;
    }
    Some(meta)
}

fn events_of(v: &Value) -> Vec<Event> {
    v.get("events")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| serde_json::from_value(e.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) async fn mirror_thread(
    app: &AppHandle,
    state: &RemoteState,
    device: &str,
    id: &str,
) -> Result<(SessionMeta, Vec<Event>), String> {
    let v = call(
        app,
        state,
        "mirror.events",
        json!({ "device": device, "id": id }),
    )
    .await?;
    let card = json!({ "device": device, "name": v.get("name"), "session": v.get("session") });
    let meta = mirrored_meta(&card).ok_or("the server sent no session")?;
    Ok((meta, events_of(&v)))
}

pub(crate) async fn adopt(
    app: &AppHandle,
    state: &RemoteState,
    device: &str,
    id: &str,
) -> Result<String, String> {
    let v = call(
        app,
        state,
        "mirror.adopt",
        json!({ "device": device, "id": id }),
    )
    .await?;
    v.get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "the server could not take the session over".into())
}

pub(crate) async fn thread(
    app: &AppHandle,
    state: &RemoteState,
    id: &str,
) -> Result<(SessionMeta, Vec<Event>), String> {
    let v = call(app, state, "session.events", json!({ "id": id, "from": 0 })).await?;
    let meta = v
        .get("session")
        .cloned()
        .and_then(tagged_meta)
        .ok_or("the server sent no session")?;
    let events = v
        .get("events")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| serde_json::from_value(e.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    Ok((meta, events))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn send(
    app: &AppHandle,
    state: &RemoteState,
    target: Option<&str>,
    model: &str,
    prompt: &str,
    cwd: &str,
    effort: &str,
    attachments: Vec<parzi_core::context::AttachedFile>,
    mode: Option<String>,
) -> Result<String, String> {
    let body = json!({
        "target": target.unwrap_or("new"),
        "message": prompt,
        "model": model,
        "effort": effort,
        "mode": mode.unwrap_or_default(),
        "attachments": attachments,
        "cwd": if cwd.starts_with('/') || cwd.starts_with('~') { cwd } else { "" },
    });
    let v = call(app, state, "session.send", body).await?;
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .ok_or("the server sent no id")?;
    Ok(tag(id))
}

pub(crate) async fn fork(
    app: &AppHandle,
    state: &RemoteState,
    id: &str,
) -> Result<SessionMeta, String> {
    let v = call(app, state, "session.fork", json!({ "id": id })).await?;
    v.get("session")
        .cloned()
        .and_then(tagged_meta)
        .ok_or_else(|| "update Parzi on the server to fork there".into())
}

#[tauri::command]
pub async fn remote_info(state: State<'_, RemoteState>) -> Result<Option<RemoteInfo>, String> {
    let alive = state
        .link
        .try_lock()
        .ok()
        .and_then(|l| l.as_ref().map(|l| l.alive()))
        .unwrap_or(false);
    let synced = *state.synced_at.lock().unwrap_or_else(|p| p.into_inner());
    Ok(remote::load_saved().map(|s| info(&s, alive, synced)))
}

#[tauri::command]
pub async fn remote_connect(
    app: AppHandle,
    state: State<'_, RemoteState>,
) -> Result<RemoteInfo, String> {
    link(&app, &state).await?;
    let saved = remote::load_saved().ok_or("no remote is set up")?;
    let synced = *state.synced_at.lock().unwrap_or_else(|p| p.into_inner());
    Ok(info(&saved, true, synced))
}

#[tauri::command]
pub async fn remote_projects(
    app: AppHandle,
    state: State<'_, RemoteState>,
) -> Result<Vec<parzi_core::brain::Project>, String> {
    let v = call(&app, &state, "project.list", json!({})).await?;
    serde_json::from_value(v.get("projects").cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("the server's project list is unreadable: {e}"))
}

#[tauri::command]
pub async fn remote_project_folder(
    app: AppHandle,
    state: State<'_, RemoteState>,
    slug: Option<String>,
    title: String,
    folder: String,
) -> Result<parzi_core::brain::Project, String> {
    let v = call(
        &app,
        &state,
        "project.folder",
        json!({ "slug": slug, "title": title, "folder": folder }),
    )
    .await?;
    sync_soon(&app);
    serde_json::from_value(v.get("project").cloned().unwrap_or(Value::Null))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remote_sync(app: AppHandle) -> Result<String, String> {
    sync_now(&app).await
}

#[tauri::command]
pub async fn remote_providers(
    app: AppHandle,
    state: State<'_, RemoteState>,
    refresh: Option<bool>,
) -> Result<Vec<ProviderStatus>, String> {
    let v = call(
        &app,
        &state,
        "providers",
        json!({ "refresh": refresh.unwrap_or(false) }),
    )
    .await?;
    serde_json::from_value(v.get("providers").cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("the server's agent list is unreadable: {e}"))
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub async fn remote_setup(
    app: AppHandle,
    state: State<'_, RemoteState>,
    user: String,
    host: String,
    password: Option<String>,
    notes: bool,
) -> Result<RemoteInfo, String> {
    if state.busy.swap(true, Ordering::AcqRel) {
        return Err("a setup is already running".into());
    }
    let _busy = Busy(&state.busy);
    let target = Target::parse(&user, &host)?;
    let opts = SetupOptions {
        password: password.filter(|p| !p.is_empty()),
        notes,
        ..Default::default()
    };
    let emit = |p: Progress| {
        let _ = app.emit("parzi://remote-setup", &p);
    };
    let (saved, setup_link) = remote::setup(target, opts, &emit).await?;
    drop(setup_link);
    *state.link.lock().await = None;
    state
        .sessions
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    link(&app, &state).await?;
    let synced = *state.synced_at.lock().unwrap_or_else(|p| p.into_inner());
    Ok(info(&saved, true, synced))
}

#[tauri::command]
pub async fn remote_agent(provider: String, action: String) -> Result<Info, String> {
    let id = parzi_providers::canonical_id(&provider)
        .ok_or_else(|| format!("unknown agent {provider}"))?;
    let verb = match action.as_str() {
        "install" => "install",
        "login" => "login",
        other => return Err(format!("unknown action {other}")),
    };
    let saved = remote::load_saved().ok_or("no remote is set up")?;
    let args = Transport::ssh(&saved.target)
        .terminal_args(&format!("{REMOTE_BIN} agent {verb} {id}"))
        .ok_or("this remote has no terminal")?;
    let line = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    let script = if cfg!(windows) {
        format!("& {line}")
    } else {
        line
    };
    let name = parzi_providers::display_name(id);
    let title = if verb == "install" {
        format!("Install {name} on {}", saved.target.label())
    } else {
        format!("Sign in to {name} on {}", saved.target.label())
    };
    crate::terminal::open_setup(
        title,
        "Answer here if it asks you something.".into(),
        script,
    )
    .await
}

fn quote(arg: &str) -> String {
    if cfg!(windows) {
        parzi_providers::process::ps_quote(arg)
    } else {
        parzi_providers::process::sh_quote(arg)
    }
}

#[tauri::command]
pub async fn remote_forget(state: State<'_, RemoteState>) -> Result<(), String> {
    *state.link.lock().await = None;
    state
        .sessions
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    remote::forget()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_that_stays_away_is_asked_less_and_less() {
        let mut away = None;
        let mut waits = vec![];
        for _ in 0..8 {
            let next = Away::again(away);
            waits.push(next.wait().as_secs() / 60);
            away = Some(next);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn terminal_arguments_are_quoted_for_the_local_shell() {
        if cfg!(windows) {
            assert_eq!(quote("it's"), "'it''s'");
            assert_eq!(quote("D\u{2019}Angelo"), "'D\u{2019}\u{2019}Angelo'");
            assert_eq!(
                quote("~/.local/bin/parzi agent login claude"),
                "'~/.local/bin/parzi agent login claude'"
            );
        } else {
            assert_eq!(quote("it's"), r"'it'\''s'");
        }
    }

    #[test]
    fn remote_ids_carry_their_prefix_both_ways() {
        assert_eq!(remote_id("r:abc"), Some("abc"));
        assert_eq!(remote_id("abc"), None);
        let mut ev = json!({
            "kind": "approval", "key": "k1", "session": "s1",
            "call": { "session": "s1", "name": "shell.exec" },
        });
        retag(&mut ev);
        assert_eq!(ev["key"], "r:k1");
        assert_eq!(ev["session"], "r:s1");
        assert_eq!(ev["call"]["session"], "r:s1");
        let mut text = json!({ "kind": "text", "session": "s2", "text": "hi" });
        retag(&mut text);
        assert_eq!(text["session"], "r:s2");
        assert_eq!(text["text"], "hi");
    }

    #[test]
    fn only_an_older_server_is_upgraded() {
        assert!(older("0.1.9", "0.1.23"));
        assert!(older("0.1.23", "0.1.24"));
        assert!(!older("0.1.24", "0.1.24"));
        assert!(!older("0.2.0", "0.1.24"));
    }
}
