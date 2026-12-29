//! Tells the person about their agents while they are in another app: a
//! Windows notification they can answer in place, and a count on Parzi's
//! taskbar icon. The page decides what is worth telling (ui/src/lib/
//! notices.ts) and does what a click asks for; here is only the way out to
//! the system and the way back.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
mod toast;
#[cfg(any(windows, test))]
mod xml;

/// The page draws the count on a square this many pixels wide.
const BADGE: u32 = 32;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Notice {
    /// One notification per id: the next one replaces it.
    id: String,
    session: String,
    title: String,
    lines: Vec<String>,
    buttons: Vec<Button>,
    /// Offers a box to answer in, with this as its hint.
    reply: Option<String>,
    /// Stays up longer, for something that waits on the person.
    stays: bool,
    sound: bool,
    /// Shown although Parzi is in front (the test in Settings).
    anyway: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Button {
    action: String,
    label: String,
}

/// What the person did with a notification.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Click {
    id: String,
    session: String,
    /// "open", or the action of the button.
    action: String,
    /// What they typed.
    text: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// Parzi is in front, so nothing was sent.
    Front,
    Sent,
    /// The system does not show Parzi's notifications.
    Off,
}

pub fn start(app: &AppHandle) {
    #[cfg(windows)]
    {
        let clicks = app.clone();
        toast::start(
            app.config().identifier.clone(),
            app.package_info().name.clone(),
            std::sync::Arc::new(move |click: Click| {
                if click.action == "open" {
                    crate::show_main(&clicks);
                }
                let _ = clicks.emit("parzi://notice", click);
            }),
        );
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Takes back what is still up: a click could no longer be answered.
pub fn stop() {
    #[cfg(windows)]
    toast::clear_all();
}

fn in_front(app: &AppHandle) -> bool {
    let Some(w) = app.get_window("main") else {
        return false;
    };
    // The window itself, not the page: a web page in it has the focus too.
    #[cfg(windows)]
    {
        w.hwnd().is_ok_and(|h| toast::is_foreground(h.0 as isize))
    }
    #[cfg(not(windows))]
    {
        w.is_focused().unwrap_or(false)
    }
}

#[tauri::command]
pub async fn notice_show(app: AppHandle, notice: Notice) -> Told {
    if !notice.anyway && in_front(&app) {
        return Told::Front;
    }
    #[cfg(windows)]
    if toast::show(notice).await {
        return Told::Sent;
    }
    #[cfg(not(windows))]
    drop(notice);
    Told::Off
}

#[tauri::command]
pub async fn notice_clear(id: String) {
    #[cfg(windows)]
    toast::clear(id);
    #[cfg(not(windows))]
    drop(id);
}

/// Whether the system shows Parzi's notifications; none where Parzi cannot
/// send any.
#[tauri::command]
pub async fn notice_allowed() -> Option<bool> {
    #[cfg(windows)]
    {
        Some(toast::allowed().await)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[tauri::command]
pub async fn notice_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:notifications")
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("open your system's settings".into())
    }
}

/// How many sessions wait for the person, on the taskbar icon; it also
/// flashes when there is one more while they are elsewhere. `badge` is the
/// drawn count (RGBA, base64).
#[tauri::command]
pub async fn notice_waiting(app: AppHandle, count: usize, badge: String) {
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    let before = BEFORE.swap(count, Ordering::Relaxed);
    let Some(w) = app.get_window("main") else {
        return;
    };
    #[cfg(windows)]
    let _ = w.set_overlay_icon(badge_image(&badge).filter(|_| count > 0));
    #[cfg(not(windows))]
    let _ = {
        let _ = badge;
        w.set_badge_count(i64::try_from(count).ok().filter(|n| *n > 0))
    };
    if count > before && !in_front(&app) {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows draws it itself")
)]
fn badge_image(base64: &str) -> Option<tauri::image::Image<'static>> {
    let rgba = STANDARD.decode(base64).ok()?;
    (rgba.len() == (BADGE * BADGE * 4) as usize)
        .then(|| tauri::image::Image::new_owned(rgba, BADGE, BADGE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_badge_has_to_be_the_whole_square() {
        let good = STANDARD.encode(vec![7u8; 32 * 32 * 4]);
        assert_eq!(badge_image(&good).unwrap().width(), 32);
        assert!(badge_image(&STANDARD.encode([1, 2, 3])).is_none());
        assert!(badge_image("not base64").is_none());
        assert!(badge_image("").is_none());
    }
}
