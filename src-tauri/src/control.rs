use std::sync::Arc;
use std::time::Duration;

use parzi_runtime::rpc::{bool_arg, fail, str_arg, tokens_equal};
use parzi_runtime::Orchestrator;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{MessageDialogButtons, MessageDialogResult};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::{AppState, Pending};

mod desk;
mod desk_ops;
mod run_ops;
#[cfg(test)]
mod tests;

use desk::locked;
pub use desk::{Desk, TabSnap};
use desk_ops::{
    app_call, desk_notify, desk_open, desk_screenshot, desk_state, desk_theme, page_op, tab_close,
    tab_focus, tab_open,
};
use run_ops::{approval_answer, providers, session_delete, session_send, subscribe};

const MAX_REQUEST: u64 = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CLIENTS: usize = 64;
const MAX_STREAMS: usize = 16;
const PENDING_FOR: Duration = Duration::from_secs(15);
const CONSENT_FOR: Duration = Duration::from_secs(10 * 60);
const KEEPALIVE: Duration = Duration::from_secs(30);
const SETTINGS: &[&str] = &[
    "general",
    "projects",
    "providers",
    "connections",
    "appearance",
];
const NO_TAB: &str = "this session has no page tab yet: open one with browser.open";
const ALLOW_A_WHILE: &str = "Allow for 10 minutes";
const ALLOW_ONCE: &str = "Allow once";

/// The window's answer to a question `ui_call` sent it.
#[tauri::command]
pub fn desk_answer(state: State<'_, AppState>, id: String, result: Value) {
    if let Some(tx) = locked(&state.desk.calls).remove(&id) {
        let _ = tx.send(result);
    }
}

#[tauri::command]
pub async fn desk_sync(
    state: State<'_, AppState>,
    tabs: Vec<TabSnap>,
    rev: u64,
    active: String,
) -> Result<(), String> {
    state.desk.sync(tabs, rev, active);
    Ok(())
}

static WRITTEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn clear_gui_file() {
    let Some(path) = parzi_runtime::desk::gui_path() else {
        return;
    };
    match WRITTEN.get() {
        Some(mine) if std::fs::read_to_string(&path).ok().as_ref() != Some(mine) => {}
        _ => {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Ctx {
    app: AppHandle,
    orch: Arc<Orchestrator>,
    pending: Pending,
    desk: Arc<Desk>,
}

pub async fn serve(app: AppHandle, orch: Arc<Orchestrator>, pending: Pending, desk: Arc<Desk>) {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::warn!("desk control did not bind: {e}");
            return;
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    if let Some(path) = parzi_runtime::desk::gui_path() {
        let body = serde_json::to_string(&desk.file(port)).unwrap_or_default();
        let _ = WRITTEN.set(body.clone());
        let written =
            tauri::async_runtime::spawn_blocking(move || write_private(&path, &body)).await;
        if let Ok(Err(e)) = written {
            tracing::warn!("desk control file not written: {e}");
        }
    }
    parzi_runtime::desk::attach();
    let ctx = Arc::new(Ctx {
        app,
        orch,
        pending,
        desk,
    });
    let slots = Arc::new(Semaphore::new(MAX_CLIENTS));
    let streams = Arc::new(Semaphore::new(MAX_STREAMS));
    loop {
        let (sock, peer) = match listener.accept().await {
            Ok(pair) => pair,
            Err(e) => {
                tracing::debug!("desk control accept: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let (ctx, streams) = (ctx.clone(), streams.clone());
        let slot = slots.clone().try_acquire_owned();
        tokio::spawn(async move {
            let _ = match slot {
                Ok(slot) => answer(sock, &ctx, slot, &streams).await,
                Err(_) => busy(sock).await,
            };
        });
    }
}

async fn busy(sock: TcpStream) -> Result<(), String> {
    let (read, mut write) = sock.into_split();
    let mut sink = String::new();
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        BufReader::new(read.take(MAX_REQUEST)).read_line(&mut sink),
    )
    .await;
    let line = "{\"ok\":false,\"error\":\"Parzi is busy with other requests; try again\"}\n";
    tokio::time::timeout(IO_TIMEOUT, write.write_all(line.as_bytes()))
        .await
        .map_err(|_| "reply timed out".to_string())?
        .map_err(|e| e.to_string())
}

fn write_private(path: &std::path::Path, body: &str) -> Result<(), String> {
    let tmp = path.with_file_name(format!(".gui.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        file.write_all(body.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        restrict_to_owner(&tmp, body);
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn restrict_to_owner(path: &std::path::Path, body: &str) {
    use std::os::windows::process::CommandExt as _;
    const NO_WINDOW: u32 = 0x0800_0000;
    let sid = std::process::Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(NO_WINDOW)
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .find(|s| s.starts_with("S-1-"))
        });
    let Some(sid) = sid else {
        return;
    };
    let done = std::process::Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant:r", &format!("*{sid}:F")])
        .creation_flags(NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !done || std::fs::read_to_string(path).ok().as_deref() != Some(body) {
        tracing::warn!("gui.json keeps its folder's permissions");
        let _ = std::fs::remove_file(path);
        let _ = std::fs::write(path, body);
    }
}

enum Gate {
    Reply(Value),
    Run(Value),
}

fn gate_line(desk: &Desk, line: &str) -> Gate {
    if line.len() as u64 >= MAX_REQUEST {
        return Gate::Reply(fail("request too large"));
    }
    let req: Value = serde_json::from_str(line.trim()).unwrap_or_else(|_| json!({}));
    if req.get("op").and_then(Value::as_str) == Some("hello") {
        return Gate::Reply(desk.hello());
    }
    let token = req.get("token").and_then(Value::as_str).unwrap_or("");
    if tokens_equal(token, &desk.token) {
        Gate::Run(req)
    } else {
        Gate::Reply(fail("bad token"))
    }
}

struct Out {
    write: tokio::sync::Mutex<OwnedWriteHalf>,
    progress: bool,
}

impl Out {
    async fn line(&self, v: &Value) -> Result<(), String> {
        let mut text = serde_json::to_string(v)
            .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"encode\"}".into());
        text.push('\n');
        let mut write = self.write.lock().await;
        tokio::time::timeout(IO_TIMEOUT, write.write_all(text.as_bytes()))
            .await
            .map_err(|_| "reply timed out".to_string())?
            .map_err(|e| e.to_string())
    }

    async fn note(&self, v: Value) {
        if self.progress {
            let _ = self.line(&v).await;
        }
    }
}

async fn answer(
    sock: TcpStream,
    ctx: &Ctx,
    slot: OwnedSemaphorePermit,
    streams: &Arc<Semaphore>,
) -> Result<(), String> {
    let (read, write) = sock.into_split();
    let mut line = String::new();
    tokio::time::timeout(
        IO_TIMEOUT,
        BufReader::new(read.take(MAX_REQUEST)).read_line(&mut line),
    )
    .await
    .map_err(|_| "request timed out".to_string())?
    .map_err(|e| e.to_string())?;
    let req = match gate_line(&ctx.desk, &line) {
        Gate::Reply(v) => {
            let out = Out {
                write: tokio::sync::Mutex::new(write),
                progress: false,
            };
            return out.line(&v).await;
        }
        Gate::Run(req) => req,
    };
    let out = Out {
        write: tokio::sync::Mutex::new(write),
        progress: bool_arg(&req, "progress", false),
    };
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    if op == "subscribe" || op == "session.send" {
        let Ok(stream) = streams.clone().try_acquire_owned() else {
            return out
                .line(&fail("Parzi is busy with other streams; try again"))
                .await;
        };
        drop(slot);
        let done = if op == "subscribe" {
            subscribe(ctx, &out, &req).await
        } else {
            let v = session_send(ctx, &out, &req).await;
            out.line(&v).await
        };
        drop(stream);
        return done;
    }
    let reply = dispatch(ctx, &out, &req).await;
    drop(slot);
    out.line(&reply).await
}

async fn dispatch(ctx: &Ctx, out: &Out, req: &Value) -> Value {
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "ping" => json!({ "ok": true, "instance": ctx.desk.instance }),
        "desk.state" => desk_state(ctx, req).await,
        "desk.open" => desk_open(ctx, req).await,
        "desk.notify" => desk_notify(ctx, req),
        "desk.theme" => desk_theme(ctx, req).await,
        "app.actions" | "app.do" | "app.screen" | "app.click" | "app.type" | "app.show_file" => {
            app_call(ctx, op, req).await
        }
        "desk.screenshot" => desk_screenshot(ctx).await,
        "tab.list" => ctx
            .desk
            .tab_list(&str_arg(req, "session"), bool_arg(req, "all", false)),
        "tab.open" => tab_open(ctx, req).await,
        "tab.focus" => tab_focus(ctx, req),
        "tab.close" => tab_close(ctx, req),
        "tab.read" | "tab.click" | "tab.type" | "tab.press" | "tab.select" | "tab.scroll"
        | "tab.wait" | "tab.shot" => page_op(ctx, out, req, op).await,
        "approval.list" => json!({ "ok": true, "approvals": ctx.desk.approvals() }),
        "approval.answer" => approval_answer(ctx, req).await,
        "providers" => providers(ctx, req).await,
        "session.list" => parzi_runtime::rpc::session_list(&ctx.orch),
        "session.show" | "session.export" => {
            parzi_runtime::rpc::session_show(&ctx.orch, req, op == "session.export")
        }
        "session.kill" => parzi_runtime::rpc::session_kill(&ctx.orch, req).await,
        "session.fork" => parzi_runtime::rpc::session_fork(&ctx.orch, req),
        "session.rename" => parzi_runtime::rpc::session_rename(&ctx.orch, req),
        "session.delete" => session_delete(ctx, out, req).await,
        _ => fail(format!("unknown op `{op}`")),
    }
}

fn raise(app: &AppHandle) {
    if let Some(w) = app.get_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn host_of(url: &str) -> String {
    let bare = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    bare.split(['/', '?', '#']).next().unwrap_or("").to_string()
}

fn short_title(url: &str) -> String {
    host_of(url).chars().take(24).collect()
}

/// How long the window has to answer. Long enough for a slow action, short
/// enough that a stuck window does not hold a turn.
const UI_CALL_WAIT: Duration = Duration::from_secs(20);

impl Ctx {
    fn tell(&self, payload: Value) {
        let _ = self.app.emit("parzi://desk", payload);
    }

    /// Asks the window something and waits for its answer: what it can
    /// do, what it shows, or to do it.
    async fn ui_call(&self, call: Value) -> Result<Value, String> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        locked(&self.desk.calls).insert(id.clone(), tx);
        self.tell(json!({ "op": "call", "id": id, "call": call }));
        let answer = tokio::time::timeout(UI_CALL_WAIT, rx).await;
        locked(&self.desk.calls).remove(&id);
        match answer {
            Ok(Ok(v)) => Ok(v),
            _ => Err(
                "the Parzi window did not answer; it may be busy or minimised, try again".into(),
            ),
        }
    }

    async fn ask_person(
        &self,
        title: &str,
        text: String,
        buttons: MessageDialogButtons,
    ) -> MessageDialogResult {
        let _one = self.desk.dialogs.lock().await;
        let (app, title) = (self.app.clone(), title.to_string());
        tauri::async_runtime::spawn_blocking(move || {
            use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
            let mut dialog = app
                .dialog()
                .message(text)
                .title(title)
                .kind(MessageDialogKind::Warning)
                .buttons(buttons);
            if let Some(w) = app.get_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
                dialog = dialog.parent(&w);
            }
            dialog.blocking_show_with_result()
        })
        .await
        .unwrap_or(MessageDialogResult::Cancel)
    }

    async fn confirm(&self, out: &Out, title: &str, text: String, ok: &str) -> bool {
        out.note(json!({
            "kind": "confirm",
            "text": format!("waiting for you to answer in the Parzi window: {title}"),
        }))
        .await;
        let answer = self
            .ask_person(
                title,
                text,
                MessageDialogButtons::OkCancelCustom(ok.into(), "Cancel".into()),
            )
            .await;
        matches!(answer, MessageDialogResult::Custom(ref s) if s == ok)
            || answer == MessageDialogResult::Ok
    }

    async fn consent_page(&self, out: &Out, tab: &TabSnap, verb: &str) -> bool {
        if self.desk.consented(&tab.id) {
            return true;
        }
        let title: String = tab.title.chars().take(80).collect();
        out.note(json!({
            "kind": "confirm",
            "text": format!("waiting for you to allow this in the Parzi window: {verb} \"{title}\""),
        }))
        .await;
        let text = format!(
            "A command asks to {verb} your page \"{title}\" ({}).\n\nIt sees what the page shows, including anything you are signed in to there. Allow it only if you started this yourself.",
            host_of(&tab.url)
        );
        let answer = self
            .ask_person(
                "Allow access to your page?",
                text,
                MessageDialogButtons::YesNoCancelCustom(
                    ALLOW_A_WHILE.into(),
                    ALLOW_ONCE.into(),
                    "Deny".into(),
                ),
            )
            .await;
        match answer {
            MessageDialogResult::Custom(s) if s == ALLOW_A_WHILE => {
                self.desk.allow_for_a_while(&tab.id);
                true
            }
            MessageDialogResult::Custom(s) => s == ALLOW_ONCE,
            MessageDialogResult::Yes => {
                self.desk.allow_for_a_while(&tab.id);
                true
            }
            MessageDialogResult::No => true,
            _ => false,
        }
    }
}
