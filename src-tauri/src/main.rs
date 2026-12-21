#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::sync::Arc;

use parzi_core::config::ParziConfig;
use parzi_core::store::SessionStore;
use parzi_runtime::handler::RunEvent;
use parzi_runtime::tools::{
    humanize_tool_call, Approval, Approver, AskRequest, Asker, ToolCallInfo,
};
use parzi_runtime::Orchestrator;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{broadcast, oneshot, Mutex};

#[cfg(target_os = "windows")]
mod dwm;

mod appearance;
mod artifact_frame;
mod brain;
mod browser;
mod connector_shim;
mod control;
mod files;
mod job;
mod memory;
mod onboard;
mod pagectl;
mod quick;
mod remote;
mod search;
mod sessions;
mod settings;
mod updates;
mod watchdog;
mod worktree;

/// Cap on the threads the runtime keeps for `spawn_blocking` (tokio's own default is 512).
const BLOCKING_THREADS: usize = 64;

pub(crate) type Pending = Arc<Mutex<HashMap<String, (String, oneshot::Sender<Approval>)>>>;
pub(crate) type PendingQuestions = Arc<Mutex<HashMap<String, (String, oneshot::Sender<String>)>>>;

pub(crate) struct AppState {
    pub(crate) orch: Arc<Orchestrator>,
    pub(crate) pending: Pending,
    pub(crate) questions: PendingQuestions,
    pub(crate) app: AppHandle,
    pub(crate) desk: Arc<control::Desk>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum UiEvent {
    Text {
        session: String,
        text: String,
        /// How long the unsaved reply is with this piece, in UTF-16 units,
        /// so a window that read it in `get_thread` skips what it has.
        upto: usize,
    },
    Reasoning {
        session: String,
        text: String,
    },
    ToolCall {
        session: String,
        id: String,
        name: String,
        label: String,
        args: serde_json::Value,
    },
    ToolResult {
        session: String,
        id: String,
        name: String,
        ok: bool,
        ms: u64,
        output: String,
    },
    Notice {
        session: String,
        text: String,
    },
    Artifact {
        session: String,
        id: String,
        title: String,
        artifact_kind: String,
        version: u32,
        payload: serde_json::Value,
    },
    Todo {
        session: String,
        todo: serde_json::Value,
    },
    Refreshed {
        session: String,
    },
    Context {
        session: String,
        used: u64,
        limit: u64,
    },
    Approval {
        key: String,
        session: String,
        call: ToolCallView,
    },
    Question {
        key: String,
        session: String,
        question: String,
        options: Vec<String>,
        details: Vec<String>,
        multi: bool,
    },
    Request {
        key: String,
        session: String,
        request: String,
        req_kind: String,
    },
    Expired {
        key: String,
        session: String,
    },
    Done {
        session: String,
        turns: u32,
    },
    Paused {
        session: String,
        reason: String,
    },
    Error {
        session: String,
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ToolCallView {
    id: String,
    name: String,
    label: String,
    #[serde(flatten)]
    ask: parzi_runtime::ask_text::AskText,
    args: serde_json::Value,
    session: String,
}

pub(crate) struct GuiApprover {
    pub(crate) app: AppHandle,
    pub(crate) pending: Pending,
}

#[async_trait::async_trait]
impl Approver for GuiApprover {
    async fn approve(&self, call: &ToolCallInfo) -> Approval {
        let key = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .await
            .insert(key.clone(), (call.session.clone(), tx));
        let view = ToolCallView {
            id: call.id.clone(),
            name: call.name.clone(),
            label: humanize_tool_call(&call.name, &call.args),
            ask: parzi_runtime::ask_text::ask_text(&call.name, &call.args),
            args: call.args.clone(),
            session: call.session.clone(),
        };
        let _ = self.app.emit(
            "parzi://run-event",
            UiEvent::Approval {
                key: key.clone(),
                session: call.session.clone(),
                call: view,
            },
        );
        let desk = self.app.try_state::<AppState>().map(|s| s.desk.clone());
        if let Some(desk) = &desk {
            desk.approval_opened(&key, call);
        }
        let wait = self
            .app
            .try_state::<AppState>()
            .map_or(900, |s| s.orch.config().orchestrator.approval_wait_secs)
            .max(10);
        let out = tokio::time::timeout(std::time::Duration::from_secs(wait), rx).await;
        self.pending.lock().await.remove(&key);
        if let Some(desk) = &desk {
            desk.approval_closed(&key);
        }
        match out {
            Ok(Ok(a)) => a,
            _ => {
                expired(&self.app, &key, &call.session);
                Approval::Expired
            }
        }
    }
}

pub(crate) struct GuiAsker {
    pub(crate) app: AppHandle,
    pub(crate) pending: PendingQuestions,
}

#[async_trait::async_trait]
impl Asker for GuiAsker {
    async fn ask(&self, req: &AskRequest) -> String {
        let key = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .await
            .insert(key.clone(), (req.session.clone(), tx));
        let _ = self.app.emit(
            "parzi://run-event",
            if req.kind.is_empty() {
                UiEvent::Question {
                    key: key.clone(),
                    session: req.session.clone(),
                    question: req.question.clone(),
                    options: req.options.clone(),
                    details: req.details.clone(),
                    multi: req.multi,
                }
            } else {
                UiEvent::Request {
                    key: key.clone(),
                    session: req.session.clone(),
                    request: req.question.clone(),
                    req_kind: req.kind.clone(),
                }
            },
        );
        let out = tokio::time::timeout(std::time::Duration::from_secs(300), rx).await;
        self.pending.lock().await.remove(&key);
        if out.is_err() {
            expired(&self.app, &key, &req.session);
        }
        match out {
            Ok(Ok(a)) if !a.trim().is_empty() => a,
            _ => "the user didn't answer — decide yourself and say what you assumed".into(),
        }
    }
}

fn expired(app: &AppHandle, key: &str, session: &str) {
    let _ = app.emit(
        "parzi://run-event",
        UiEvent::Expired {
            key: key.to_string(),
            session: session.to_string(),
        },
    );
}

fn boot() -> anyhow::Result<(ParziConfig, SessionStore, Option<String>)> {
    parzi_core::paths::ensure_dirs()?;
    let (cfg, note) = load_or_recover()?;
    Ok((cfg, SessionStore::open()?, note))
}

fn load_or_recover() -> anyhow::Result<(ParziConfig, Option<String>)> {
    match ParziConfig::load() {
        Ok(cfg) => Ok((cfg, None)),
        Err(e) => {
            let path = parzi_core::paths::config_path()?;
            let why = config_fault(&e, &path);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let broken = path.with_extension(format!("broken-{stamp}.toml"));
            let _ = std::fs::rename(&path, &broken);
            if path.exists() {
                let note = format!(
                    "{} was unreadable ({why}) and could not be moved aside; defaults loaded, your file left untouched.",
                    path.display()
                );
                tracing::warn!("{note}");
                return Ok((ParziConfig::default(), Some(note)));
            }
            let cfg = ParziConfig::default();
            let _ = cfg.save();
            let note = format!(
                "{} was unreadable ({why}) and was set aside as {}. Defaults loaded.",
                path.display(),
                broken
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            );
            tracing::warn!("{note}");
            Ok((cfg, Some(note)))
        }
    }
}

fn config_fault(e: &parzi_core::ParziError, path: &std::path::Path) -> String {
    match e {
        parzi_core::ParziError::TomlDe(de) => de
            .span()
            .and_then(|span| {
                let text = std::fs::read_to_string(path).ok()?;
                Some(line_col(&text, span.start))
            })
            .unwrap_or_else(|| "a syntax error".into()),
        parzi_core::ParziError::Io(io) => format!("read failed: {}", io.kind()),
        parzi_core::ParziError::Config(msg) => msg.clone(),
        _ => "an invalid value".into(),
    }
}

fn line_col(text: &str, at: usize) -> String {
    let head = text.get(..at).unwrap_or(text);
    let line = head.matches('\n').count() + 1;
    let col = head.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    format!("line {line}, column {col}")
}

#[tauri::command]
async fn app_version() -> Result<String, String> {
    Ok(env!("CARGO_PKG_VERSION").to_string())
}

#[tauri::command]
fn restart_app(app: tauri::AppHandle) {
    app.request_restart();
}

#[tauri::command]
fn ui_error(message: &str) {
    static BUDGET: std::sync::Mutex<(u64, u32)> = std::sync::Mutex::new((0, 0));
    let minute = parzi_core::now_ms() / 60_000;
    let mut b = BUDGET
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if b.0 != minute {
        *b = (minute, 0);
    }
    b.1 += 1;
    if b.1 <= 30 {
        let text: String = message.chars().take(2000).collect();
        tracing::error!("window: {text}");
    }
}

#[tauri::command]
fn window_fullscreen(window: tauri::Window, on: bool) -> Result<(), String> {
    window.set_fullscreen(on).map_err(|e| e.to_string())
}

#[tauri::command]
fn begin_window_drag(window: tauri::Window) -> Result<(), String> {
    #[cfg(windows)]
    dwm::begin_window_drag(window);
    #[cfg(not(windows))]
    window.start_dragging().map_err(|e| e.to_string())?;
    Ok(())
}

fn ui_from_run(session: String, ev: RunEvent) -> Option<UiEvent> {
    Some(match ev {
        RunEvent::Text(_)
        | RunEvent::Reasoning { .. }
        | RunEvent::Usage { .. }
        | RunEvent::ApprovalRequest { .. } => return None,
        RunEvent::ToolCall {
            id,
            name,
            label,
            args,
        } => UiEvent::ToolCall {
            session,
            id,
            name,
            label,
            args,
        },
        RunEvent::ToolResult {
            id,
            name,
            ok,
            ms,
            output,
        } => UiEvent::ToolResult {
            session,
            id,
            name,
            ok,
            ms,
            output,
        },
        RunEvent::Notice { text } => UiEvent::Notice { session, text },
        RunEvent::Todo { todo } => UiEvent::Todo { session, todo },
        RunEvent::Refreshed => UiEvent::Refreshed { session },
        RunEvent::Artifact {
            id,
            title,
            artifact_kind,
            version,
            payload,
        } => UiEvent::Artifact {
            session,
            id,
            title,
            artifact_kind,
            version,
            payload,
        },
        RunEvent::Context { used, limit } => UiEvent::Context {
            session,
            used,
            limit,
        },
        RunEvent::Done { turns } => UiEvent::Done { session, turns },
        RunEvent::Paused { reason } => UiEvent::Paused { session, reason },
        RunEvent::Error(error) => UiEvent::Error { session, error },
    })
}

/// Each running session's reply text that the store does not have yet: the
/// words since its last step. `get_thread` hands it to a window that opens
/// the session mid-reply.
static UNSAVED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// The reply `session` is writing that the store does not have yet.
pub(crate) fn unsaved_reply(session: &str) -> Option<String> {
    let all = UNSAVED.lock().ok()?;
    all.get(session).filter(|t| !t.is_empty()).cloned()
}

async fn forward_host_bus(app: AppHandle, mut rx: broadcast::Receiver<(String, RunEvent)>) {
    #[derive(Default)]
    struct Buf {
        text: String,
        reasoning: String,
    }
    let mut bufs: HashMap<String, Buf> = HashMap::new();
    let flush_interval = std::time::Duration::from_millis(30);

    fn flush_sid(app: &AppHandle, sid: &str, buf: &mut Buf) {
        if !buf.text.is_empty() {
            let text = std::mem::take(&mut buf.text);
            // Counted and sent under one lock, so `get_thread` reads a
            // length every window event agrees with.
            let mut unsaved = UNSAVED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let so_far = unsaved.entry(sid.to_string()).or_default();
            so_far.push_str(&text);
            let upto = so_far.encode_utf16().count();
            let _ = app.emit(
                "parzi://run-event",
                UiEvent::Text {
                    session: sid.to_string(),
                    text,
                    upto,
                },
            );
        }
        if !buf.reasoning.is_empty() {
            let text = std::mem::take(&mut buf.reasoning);
            let _ = app.emit(
                "parzi://run-event",
                UiEvent::Reasoning {
                    session: sid.to_string(),
                    text,
                },
            );
        }
    }

    let mut deadline: Option<tokio::time::Instant> = None;
    loop {
        let has_buf = bufs
            .values()
            .any(|b| !b.text.is_empty() || !b.reasoning.is_empty());
        if !has_buf {
            deadline = None;
        } else if deadline.is_none() {
            deadline = Some(tokio::time::Instant::now() + flush_interval);
        }
        let next = if let Some(at) = deadline {
            tokio::select! {
                rec = rx.recv() => rec,
                () = tokio::time::sleep_until(at) => {
                    for (sid, buf) in &mut bufs {
                        flush_sid(&app, sid, buf);
                    }
                    deadline = None;
                    continue;
                }
            }
        } else {
            rx.recv().await
        };
        match next {
            // Thinking and words go out in the order they came: a switch
            // from one to the other sends what was waiting first.
            Ok((sid, RunEvent::Text(text))) => {
                let buf = bufs.entry(sid.clone()).or_default();
                if !buf.reasoning.is_empty() {
                    flush_sid(&app, &sid, buf);
                }
                buf.text.push_str(&text);
                if buf.text.len() >= 1024 {
                    flush_sid(&app, &sid, buf);
                }
            }
            Ok((sid, RunEvent::Reasoning { text })) => {
                let buf = bufs.entry(sid.clone()).or_default();
                if !buf.text.is_empty() {
                    flush_sid(&app, &sid, buf);
                }
                buf.reasoning.push_str(&text);
                if buf.reasoning.len() >= 1024 {
                    flush_sid(&app, &sid, buf);
                }
            }
            Ok((sid, other)) => {
                if let Some(buf) = bufs.get_mut(&sid) {
                    flush_sid(&app, &sid, buf);
                }
                let ended = matches!(
                    other,
                    RunEvent::Done { .. } | RunEvent::Paused { .. } | RunEvent::Error(_)
                );
                // A step saves the words before it; the end of a run saves the rest.
                if ended || matches!(other, RunEvent::ToolCall { .. }) {
                    if let Ok(mut unsaved) = UNSAVED.lock() {
                        unsaved.remove(&sid);
                    }
                }
                if let Some(ui) = ui_from_run(sid, other) {
                    let _ = app.emit("parzi://run-event", ui);
                }
                if ended {
                    remote::sync_soon(&app);
                }
            }
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!("host bus lagged by {n} event(s)");
                // A lost end-of-run would leave a spinner on: read the truth again.
                let _ = app.emit("parzi://resync", ());
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

const LOG_DAYS: u64 = 7;

fn init_log() {
    let Ok(dir) = parzi_core::paths::parzi_dir().map(|d| d.join("logs")) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let week = std::time::Duration::from_secs(LOG_DAYS * 24 * 60 * 60);
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > week);
        let ours = entry.file_name().to_string_lossy().starts_with("parzi-");
        if old && ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let name = format!("parzi-{}.log", chrono::Local::now().format("%Y-%m-%d"));
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
    else {
        return;
    };
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(std::sync::Mutex::new(file))
        .init();
}

fn alert(title: &str, text: &str) {
    #[cfg(target_os = "windows")]
    dwm::alert(title, text);
    #[cfg(not(target_os = "windows"))]
    eprintln!("{title}: {text}");
}

fn fatal(text: &str) -> ! {
    tracing::error!("{text}");
    alert("Parzi could not start", text);
    std::process::exit(1);
}

fn running_marker() -> Option<std::path::PathBuf> {
    Some(
        parzi_core::paths::parzi_dir()
            .ok()?
            .join("logs")
            .join("running"),
    )
}

fn mark_running() {
    let Some(marker) = running_marker() else {
        return;
    };
    if let Ok(prev) = std::fs::read_to_string(&marker) {
        tracing::warn!("the last Parzi run ({}) ended without closing", prev.trim());
    }
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let _ = std::fs::write(&marker, format!("pid {} started {now}", std::process::id()));
    tracing::info!(
        "Parzi {} started (pid {})",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    );
}

fn queue_open_files(app: &AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    if let Some(pending) = app.try_state::<files::PendingFiles>() {
        pending.push(paths);
    }
    let _ = app.emit("parzi://open-files", ());
}

fn mark_closed() {
    tracing::info!("Parzi closed");
    if let Some(marker) = running_marker() {
        let _ = std::fs::remove_file(marker);
    }
}

/// How the main window came forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// It was there (maybe minimized or hidden).
    Existing,
    /// It had been closed and was made again: its page is still loading.
    Remade,
    Failed,
}

/// Brings the main window forward, making it again from its config when it
/// was closed (Parzi can outlive it: a second launch, the quick composer).
pub(crate) fn show_main(app: &AppHandle) -> Shown {
    if let Some(w) = app.get_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Shown::Existing;
    }
    let Some(cfg) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
    else {
        return Shown::Failed;
    };
    match tauri::WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(w) => {
            #[cfg(target_os = "windows")]
            dwm::round_window_corners(&w);
            let _ = w.show();
            let _ = w.set_focus();
            Shown::Remade
        }
        Err(e) => {
            tracing::error!("could not reopen the window: {e}");
            Shown::Failed
        }
    }
}

fn main() {
    // `parzi connector ...` from a session's shell, through the shim in
    // ~/.parzi/bin when no CLI is installed: answer it and exit, no window.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("connector") {
        connector_shim::answer(&args[1..]);
    }
    init_log();
    if parzi_runtime::osserve::serve_locked() {
        tracing::warn!("parzi serve holds the lock; the desk is not starting");
        alert(
            "Parzi is already running headless",
            "parzi serve is running. The desk and serve must never own sessions at the same time. Stop serve first, then open Parzi.",
        );
        std::process::exit(2);
    }
    parzi_providers::process::on_spawn(job::adopt);
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("panic: {info}");
        eprintln!("{msg}");
        if let Ok(dir) = parzi_core::paths::parzi_dir().map(|d| d.join("logs")) {
            let name = chrono::Local::now()
                .format("parzi-%Y-%m-%d.log")
                .to_string();
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(name))
            {
                use std::io::Write as _;
                let _ = writeln!(f, "{msg}");
            }
        }
    }));
    // Several sessions, probes and commands share these workers. A few tasks that
    // block (a slow disk write, a child process spawn) must not leave none free.
    // Blocking work (dialogs, disk, page captures, tool calls like session.rename)
    // queues once this is full, and every one behind it waits too. Keep it roomy.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .max_blocking_threads(BLOCKING_THREADS)
        .enable_all()
        .build()
        .unwrap_or_else(|e| fatal(&format!("The task runtime did not start: {e}")));
    tauri::async_runtime::set(rt.handle().clone());
    let (cfg, store, recovered) = boot().unwrap_or_else(|e| {
        let home = parzi_core::paths::parzi_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        fatal(&format!("Parzi could not open its data folder {home}: {e}"))
    });
    let orch = Arc::new(Orchestrator::new(cfg, store));
    let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
    let questions: PendingQuestions = Arc::new(Mutex::new(HashMap::new()));
    let desk = Arc::new(control::Desk::new());
    let startup_files = files::file_args(&args, std::env::current_dir().ok().as_deref());
    tauri::Builder::default()
        .manage(files::PendingFiles::new(startup_files))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            let paths = files::file_args(
                argv.get(1..).unwrap_or(&[]),
                (!cwd.is_empty()).then(|| std::path::Path::new(&cwd)),
            );
            queue_open_files(app, paths);
            if show_main(app) == Shown::Failed {
                app.exit(0);
            }
        }))
        .plugin(quick::plugin())
        .setup(move |app| {
            mark_running();
            orch.recover().ok();
            let o = orch.clone();
            parzi_runtime::remote::sweep_askpass();
            if let Err(e) = parzi_core::device::ensure() {
                tracing::warn!("device id not saved: {e}");
            }
            app.manage(remote::RemoteState::default());
            app.manage(updates::Updates::default());
            updates::clear_leftovers();
            remote::start_ticker(app.handle());
            app.manage(AppState {
                orch,
                pending,
                questions: questions.clone(),
                app: app.handle().clone(),
                desk: desk.clone(),
            });
            o.set_asker(Arc::new(GuiAsker {
                app: app.handle().clone(),
                pending: questions.clone(),
            }));
            o.set_approver(Arc::new(GuiApprover {
                app: app.handle().clone(),
                pending: app.state::<AppState>().pending.clone(),
            }));
            // Project plans became drafts (docs/plans/session-plans.md): an
            // old plan.md is moved once, then archived.
            {
                let store = o.store().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Ok(vault) = parzi_core::brain::Vault::open() {
                        let made = parzi_core::plan::to_drafts(&vault, &store);
                        if made > 0 {
                            tracing::info!("old project plans moved to {made} drafts");
                        }
                    }
                });
            }
            let ctl_app = app.handle().clone();
            let ctl_orch = o.clone();
            let ctl_pending = app.state::<AppState>().pending.clone();
            let ctl_desk = desk.clone();
            tauri::async_runtime::spawn(async move {
                control::serve(ctl_app, ctl_orch, ctl_pending, ctl_desk).await;
            });
            if let Some(note) = recovered {
                let h = app.handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
                    let _ = h
                        .dialog()
                        .message(note)
                        .title("Parzi settings recovered")
                        .buttons(MessageDialogButtons::Ok)
                        .blocking_show();
                });
            }
            #[cfg(target_os = "windows")]
            if let Some(w) = app.get_webview_window("main") {
                dwm::round_window_corners(&w);
                let h = app.handle().clone();
                if let Err(e) = dwm::watch_shell(w.as_ref(), move || h.restart()) {
                    tracing::warn!("window crash recovery not attached: {e}");
                }
            }
            quick::register(app.handle());
            watchdog::start(app.handle());
            memory::start();
            std::thread::spawn(connector_shim::install);
            browser::warm_up();
            let bus_rx = o.subscribe();
            let bus_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                forward_host_bus(bus_app, bus_rx).await;
            });
            let board = o.clone();
            let board_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // Every check starts the agents' own programs. With a saved list the
                // composer already has its models, so let queued runs launch first
                // instead of racing them.
                if board
                    .provider_statuses()
                    .iter()
                    .any(|s| !s.models.is_empty())
                {
                    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                }
                let all = settings::in_roster_order(board.refresh_providers(&[]).await);
                let _ = board_app.emit("parzi://providers", &all);
            });
            tauri::async_runtime::spawn(async move {
                match o.recover_queue().await {
                    Ok(n) if n > 0 => tracing::info!("re-enqueued {n} queued run(s) from last run"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("queued runs not recovered: {e}"),
                }
                o.kick().await;
                o.pump_loop().await;
            });
            Ok(())
        })
        .register_uri_scheme_protocol(artifact_frame::SCHEME, |_ctx, request| {
            artifact_frame::respond(request.uri().path())
        })
        // Every command the window runs is noted first, so a stuck window can be
        // traced to what it was doing (the watchdog names it).
        .invoke_handler({
            let handler: Box<dyn Fn(tauri::ipc::Invoke) -> bool + Send + Sync> =
                Box::new(tauri::generate_handler![
                    artifact_frame::artifact_frame,
                    quick::quick_close,
                    quick::quick_started,
                    quick::quick_shortcut,
                    quick::quick_shortcut_set,
                    quick::quick_shortcut_pause,
                    app_version,
                    memory::app_memory,
                    restart_app,
                    updates::update_check,
                    updates::update_download,
                    updates::update_install,
                    ui_error,
                    window_fullscreen,
                    begin_window_drag,
                    browser::browser_show,
                    browser::browser_hide,
                    browser::browser_close,
                    browser::browser_navigate,
                    browser::browser_nav,
                    browser::browser_prepare,
                    browser::browser_snapshot,
                    browser::browser_focus,
                    browser::browser_recover,
                    browser::browser_external,
                    settings::browser_prefs,
                    settings::browser_set_pref,
                    search::search_suggest,
                    settings::connector_check,
                    settings::connector_sign_in,
                    settings::connector_forget,
                    settings::connector_details,
                    settings::connectors_found,
                    settings::connectors_from_text,
                    settings::context_parts,
                    settings::shell_jobs,
                    settings::shell_hosts,
                    sessions::rewind_thread,
                    sessions::set_session_environment,
                    sessions::set_session_pinned,
                    sessions::answer_plan_proposal,
                    sessions::resend_last,
                    files::git_branches,
                    files::git_worktrees,
                    files::git_switch_branch,
                    files::git_create_worktree,
                    files::tool_image,
                    settings::shell_kill,
                    brain::brain_dir,
                    brain::brain_read,
                    brain::brain_write,
                    brain::brain_save_answer,
                    brain::brain_delete,
                    brain::brain_projects,
                    brain::brain_project_upsert,
                    brain::brain_project_folders,
                    brain::brain_project_delete,
                    brain::brain_project_look,
                    brain::brain_context,
                    brain::brain_open,
                    sessions::list_threads,
                    sessions::get_thread,
                    sessions::send_message,
                    sessions::kill_run,
                    sessions::compact_thread,
                    sessions::fork_thread,
                    sessions::delete_thread,
                    sessions::purge_sessions,
                    sessions::approve_tool,
                    sessions::answer_question,
                    files::pick_folder,
                    files::list_files,
                    files::list_dir,
                    files::git_branch,
                    files::read_image_data_url,
                    files::read_text_file,
                    files::file_stamp,
                    files::resolve_local_link,
                    files::take_pending_files,
                    files::stage_image,
                    files::save_as,
                    files::reveal_saved,
                    files::open_confirmed_url,
                    files::open_file_path,
                    settings::get_config,
                    settings::save_config,
                    settings::agent_keys,
                    settings::set_agent_key,
                    settings::acp_registry,
                    settings::provider_statuses,
                    settings::refresh_providers,
                    settings::refresh_usage,
                    settings::warm_agent,
                    appearance::get_theme_css,
                    appearance::get_theme,
                    appearance::save_theme,
                    appearance::reset_theme,
                    appearance::background_url,
                    appearance::list_pack_infos,
                    appearance::save_pack,
                    appearance::apply_pack,
                    appearance::delete_pack,
                    appearance::rename_pack,
                    appearance::list_background_urls,
                    appearance::set_background,
                    appearance::delete_background,
                    appearance::save_background_data,
                    control::desk_sync,
                    control::desk_answer,
                    onboard::onboard_scan,
                    onboard::onboard_import,
                    onboard::agent_install,
                    onboard::agent_login,
                    remote::remote_info,
                    remote::remote_setup,
                    remote::remote_connect,
                    remote::remote_providers,
                    remote::remote_projects,
                    remote::remote_project_folder,
                    remote::remote_sync,
                    remote::remote_agent,
                    remote::remote_forget,
                ]);
            move |invoke| {
                watchdog::note_call(invoke.message.command());
                handler(invoke)
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| fatal(&format!("Parzi failed to start: {e}")))
        .run(|app, event| {
            if let tauri::RunEvent::WindowEvent {
                label, event: e, ..
            } = &event
            {
                watchdog::note_event(label, e);
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            if let tauri::RunEvent::Opened { urls } = &event {
                let raw: Vec<String> = urls.iter().map(ToString::to_string).collect();
                queue_open_files(app, files::file_args(&raw, None));
            }
            if matches!(event, tauri::RunEvent::Exit) {
                control::clear_gui_file();
                mark_closed();
                if let Some(state) = app.try_state::<AppState>() {
                    let mcp = state.orch.mcp().clone();
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);
                    tauri::async_runtime::spawn(async move {
                        mcp.shutdown().await;
                        let _ = tx.send(());
                    });
                    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
