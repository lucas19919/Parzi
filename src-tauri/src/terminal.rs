//! The window's side of the terminals: what the person types goes in, what
//! the programs show comes out as events. A page that draws one reads it
//! whole once and matches the events to it by their place in the output.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use parzi_runtime::terminal::{terminals, Env, Event, Info, Kind, Spec};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::error::RecvError;

/// Output is gathered this long before it is sent: a frame at most.
const GATHER: Duration = Duration::from_millis(12);

#[derive(Serialize)]
pub struct Shown {
    at: u64,
    data: String,
}

#[derive(Serialize, Clone)]
struct Out<'a> {
    id: &'a str,
    at: u64,
    data: String,
}

async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())
}

/// Opens an install or a sign-in for the person to follow and answer.
pub async fn open_setup(title: String, reason: String, script: String) -> Result<Info, String> {
    open(Kind::Setup, title, reason, Some(script), home()).await
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(std::env::temp_dir)
}

async fn open(
    kind: Kind,
    title: String,
    reason: String,
    cmd: Option<String>,
    cwd: PathBuf,
) -> Result<Info, String> {
    off_thread(move || {
        terminals().open(Spec {
            kind,
            session: None,
            title,
            reason,
            cmd,
            cwd,
            env: Env::Full,
        })
    })
    .await?
    .map_err(|e| format!("could not open a terminal: {e}"))
}

/// The person's own shell, in the session's folder.
#[tauri::command]
pub async fn terminal_open(cwd: String) -> Result<Info, String> {
    let dir = PathBuf::from(cwd.trim());
    let dir = if dir.is_dir() { dir } else { home() };
    open(Kind::Shell, "Terminal".into(), String::new(), None, dir).await
}

#[tauri::command]
pub fn terminal_list() -> Vec<Info> {
    terminals().list()
}

#[tauri::command]
pub fn terminal_read(id: String, from: u64) -> Option<Shown> {
    terminals().read(&id, from).map(|c| Shown {
        at: c.at,
        data: STANDARD.encode(c.data),
    })
}

// On the main thread, which keeps the keys in order; it only hands them on.
#[tauri::command]
pub fn terminal_write(id: String, text: String) -> bool {
    terminals().write(&id, &text)
}

#[tauri::command]
pub fn terminal_resize(id: String, rows: u16, cols: u16) {
    terminals().resize(&id, rows, cols);
}

// These wait for the system to end the program.
#[tauri::command]
pub async fn terminal_stop(id: String) -> Result<bool, String> {
    off_thread(move || terminals().stop(&id)).await
}

#[tauri::command]
pub async fn terminal_close(id: String) -> Result<(), String> {
    off_thread(move || terminals().close(&id)).await
}

/// Sends every change and all output to the window, output in order and
/// without gaps: each terminal's is read from where the last piece ended.
pub async fn forward(app: AppHandle) {
    let mut rx = terminals().subscribe();
    let mut sent: HashMap<String, u64> = HashMap::new();
    loop {
        let mut events = vec![];
        let mut all = false;
        match rx.recv().await {
            Ok(e) => events.push(e),
            Err(RecvError::Lagged(_)) => all = true,
            Err(RecvError::Closed) => return,
        }
        tokio::time::sleep(GATHER).await;
        loop {
            match rx.try_recv() {
                Ok(e) => events.push(e),
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => all = true,
                Err(_) => break,
            }
        }
        let mut fresh: Vec<String> = vec![];
        if all {
            fresh.extend(terminals().list().into_iter().map(|t| t.id));
        }
        for e in &events {
            if let Event::Output(id) = e {
                if !fresh.contains(id) {
                    fresh.push(id.clone());
                }
            }
        }
        for id in &fresh {
            let from = sent.get(id).copied().unwrap_or(0);
            let Some(c) = terminals().read(id, from) else {
                continue;
            };
            if c.data.is_empty() {
                continue;
            }
            sent.insert(id.clone(), c.at + c.data.len() as u64);
            let _ = app.emit(
                "parzi://terminal-out",
                Out {
                    id,
                    at: c.at,
                    data: STANDARD.encode(&c.data),
                },
            );
        }
        if all {
            let _ = app.emit("parzi://terminals", terminals().list());
        }
        for e in events {
            match e {
                Event::Changed(info) => {
                    let _ = app.emit("parzi://terminal", info);
                }
                Event::Closed(id) => {
                    sent.remove(&id);
                    let _ = app.emit("parzi://terminal-closed", id);
                }
                Event::Output(_) => {}
            }
        }
    }
}
