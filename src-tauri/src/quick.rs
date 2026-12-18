//! Ask Parzi from anywhere: a global shortcut (Win+Alt+Space unless the
//! person picks another in Settings) brings up the composer on its own,
//! floating over whatever is on screen. What is sent there starts a
//! session, and the main window comes forward on it.

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// The quick window's label, and the page it loads.
pub const LABEL: &str = "quick";
const PAGE: &str = "quick.html";
/// Room for the composer, with space above it for its menus (they open upward).
const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 520.0;

/// The shortcut until the person picks one, written the way the hotkey
/// library reads it (and the way Settings records it from a key press).
const DEFAULT: &str = "Super+Alt+Space";
const FILE: &str = "quick.json";

/// What is saved: the shortcut, or "" for none. A missing file is the default.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    shortcut: Option<String>,
}

/// The shortcut held for Ask Parzi now, if any.
static CURRENT: Mutex<Option<Shortcut>> = Mutex::new(None);
/// Why the saved shortcut is not held (another program has it), for Settings.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn path() -> Option<PathBuf> {
    parzi_core::paths::parzi_dir().ok().map(|d| d.join(FILE))
}

fn saved() -> String {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<Saved>(&raw).ok())
        .and_then(|s| s.shortcut)
        .unwrap_or_else(|| DEFAULT.to_string())
}

fn save(shortcut: &str) -> Result<(), String> {
    let path = path().ok_or("no Parzi folder")?;
    let text = serde_json::to_vec_pretty(&Saved {
        shortcut: Some(shortcut.to_string()),
    })
    .map_err(|e| e.to_string())?;
    parzi_core::error::atomic_write(&path, &text).map_err(|e| e.to_string())
}

/// The plugin, with the shortcut's handler: a press opens the quick
/// composer, or closes it when it is already up.
pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, pressed, event| {
            if event.state() == ShortcutState::Pressed && *lock(&CURRENT) == Some(*pressed) {
                toggle(app);
            }
        })
        .build()
}

/// Holds `text` ("" for none) as Ask Parzi's shortcut instead of the one
/// held now. When another program has it, the one held now stays.
fn hold(app: &AppHandle, text: &str) -> Result<(), String> {
    let next = match text.trim() {
        "" => None,
        t => Some(Shortcut::from_str(t).map_err(|e| format!("{t} is not a shortcut: {e}"))?),
    };
    let mut current = lock(&CURRENT);
    if *current == next {
        return Ok(());
    }
    let keys = app.global_shortcut();
    if let Some(old) = *current {
        let _ = keys.unregister(old);
    }
    if let Some(key) = next {
        if let Err(e) = keys.register(key) {
            if let Some(old) = *current {
                let _ = keys.register(old);
            }
            tracing::info!("{text} is not free for Ask Parzi: {e}");
            return Err("Another program already uses these keys. Pick other ones.".into());
        }
    }
    *current = next;
    Ok(())
}

/// Claims the saved shortcut at start. When another program has it, Ask
/// Parzi has none, and Settings says so.
pub fn register(app: &AppHandle) {
    let want = saved();
    match hold(app, &want) {
        Ok(()) => tracing::info!(
            "Ask Parzi is on {}",
            if want.is_empty() {
                "no shortcut"
            } else {
                &want
            }
        ),
        Err(e) => {
            tracing::warn!("Ask Parzi has no shortcut: {want}: {e}");
            *lock(&PROBLEM) = Some(e);
        }
    }
}

/// Ask Parzi's shortcut, for Settings.
#[derive(Serialize)]
pub struct QuickShortcut {
    /// The chosen shortcut ("" when off), as the hotkey library writes it.
    shortcut: String,
    /// Whether this Parzi holds it.
    active: bool,
    /// Why it is not held.
    problem: Option<String>,
}

fn state() -> QuickShortcut {
    QuickShortcut {
        shortcut: saved(),
        active: lock(&CURRENT).is_some(),
        problem: lock(&PROBLEM).clone(),
    }
}

#[tauri::command]
pub fn quick_shortcut() -> QuickShortcut {
    state()
}

/// A new shortcut ("" turns it off): held first, saved only when it was free.
#[tauri::command]
pub fn quick_shortcut_set(app: AppHandle, shortcut: String) -> Result<QuickShortcut, String> {
    hold(&app, &shortcut)?;
    save(shortcut.trim())?;
    *lock(&PROBLEM) = None;
    Ok(state())
}

/// While Settings records a new shortcut, the old one is let go, so pressing
/// it is recorded instead of opening Ask Parzi; `on: false` takes it back.
#[tauri::command]
pub fn quick_shortcut_pause(app: AppHandle, on: bool) {
    let back = if on { String::new() } else { saved() };
    let _ = hold(&app, &back);
}

fn toggle(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        tracing::info!("Ask Parzi: shortcut closes it");
        let _ = w.close();
        return;
    }
    tracing::info!("Ask Parzi: shortcut opens it");
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PAGE.into()));
    // A see-through window on macOS needs Tauri's private-API feature, which
    // Parzi doesn't turn on; there the composer sits in a plain window.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.transparent(true);
    let built = builder
        .title("Ask Parzi")
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .center()
        .focused(true)
        .build();
    match built {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => tracing::warn!("the quick composer did not open: {e}"),
    }
}

/// The quick composer is done with (Escape, a click elsewhere).
#[tauri::command]
pub fn quick_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

/// A session started from the quick composer: it runs in the background.
/// The main window gets it as a tab without coming forward, and rings when
/// the run is done; the quick composer goes.
#[tauri::command]
pub fn quick_started(app: AppHandle, id: String) {
    quick_close(app.clone());
    let _ = app.emit(
        "parzi://desk",
        json!({ "op": "show", "what": "session", "id": id, "focus": false, "quick": true }),
    );
}
