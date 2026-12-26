//! While the window is minimized its page stops drawing and gives memory back.
//! Nothing told the webview it was out of sight, so it went on drawing. The
//! page's scripts keep running: a reply still arrives and a question still
//! chimes.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, WindowEvent};

/// Minimized for this long before it rests, so a glance at the desktop costs nothing.
const REST_AFTER: Duration = Duration::from_secs(10);

/// Counts minimizing and coming back, so an old wait does not rest a window that is up.
static TURN: AtomicU64 = AtomicU64::new(0);
static MINIMIZED: AtomicBool = AtomicBool::new(false);
static RESTING: AtomicBool = AtomicBool::new(false);

/// Called on the UI thread. Resting and waking also happen there, but are asked
/// for from another thread: made in here, the call would hold a lock of Tauri's
/// that the page's focus callback waits for, and focus is just what arrives
/// when the window comes back.
pub fn note_event(app: &AppHandle, label: &str, event: &WindowEvent) {
    if label != "main" || !matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(_)) {
        return;
    }
    let Some(window) = app.get_window(label) else {
        return;
    };
    let now = window.is_minimized().unwrap_or(false);
    if MINIMIZED.swap(now, Ordering::Relaxed) == now {
        return;
    }
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    if now {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(REST_AFTER).await;
            let Some(wv) = app.get_webview("main") else {
                return;
            };
            crate::dwm::rest_window(&wv, move || {
                let still = TURN.load(Ordering::Relaxed) == turn;
                if still {
                    RESTING.store(true, Ordering::Relaxed);
                }
                still
            });
        });
    } else if RESTING.swap(false, Ordering::Relaxed) {
        if let Some(wv) = app.get_webview("main") {
            tauri::async_runtime::spawn(async move { crate::dwm::wake_window(&wv) });
        }
    }
}
