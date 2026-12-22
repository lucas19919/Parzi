//! Updates on two channels. Stable follows the newest full release; dev
//! follows a rolling `updater-dev` release that the release workflow points
//! at every build, pre-releases included. Dev is opt-in, in Settings, General.
//! The plugin's JavaScript check cannot pick an endpoint, so the check, the
//! download and the install run here.
//!
//! On Windows the install runs in Parzi's own update window (setup/, built
//! into this program by build.rs): Parzi writes the verified installer and
//! that window to a temp folder, starts the window and closes; the window
//! runs the installer silently and opens the new Parzi. A build without the
//! window uses the plugin's installer window instead.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const STABLE: &str = "https://github.com/lucas19919/Parzi/releases/latest/download/latest.json";
const DEV: &str = "https://github.com/lucas19919/Parzi/releases/download/updater-dev/latest.json";

#[derive(Default)]
pub struct Updates {
    pending: Mutex<Option<Update>>,
    bytes: Mutex<Option<Vec<u8>>>,
}

#[derive(Serialize)]
pub struct Found {
    version: String,
    body: Option<String>,
}

fn endpoint(dev: bool) -> &'static str {
    if dev {
        DEV
    } else {
        STABLE
    }
}

/// Looks for a newer build on the chosen channel and remembers it.
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    state: State<'_, Updates>,
    dev: bool,
) -> Result<Option<Found>, String> {
    let url = endpoint(dev).parse().map_err(|e| format!("{e}"))?;
    let found = app
        .updater_builder()
        .endpoints(vec![url])
        .and_then(|b| b.build())
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let info = found.as_ref().map(|u| Found {
        version: u.version.clone(),
        body: u.body.clone(),
    });
    let mut pending = state.pending.lock().map_err(|e| e.to_string())?;
    // A later look that finds the same build keeps the download it has, so
    // regular checks never undo a ready update.
    let same = pending.as_ref().map(|u| &u.version) == found.as_ref().map(|u| &u.version);
    if !same {
        *state.bytes.lock().map_err(|e| e.to_string())? = None;
    }
    *pending = found;
    Ok(info)
}

/// Downloads the update found last, telling the window how far it got.
#[tauri::command]
pub async fn update_download(app: AppHandle, state: State<'_, Updates>) -> Result<(), String> {
    let update = state
        .pending
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("no update to download")?;
    // The download hands over every network chunk (thousands): the window
    // hears the sum about ten times a second, and the rest at the end.
    let mut held = 0usize;
    let mut told = std::time::Instant::now();
    let tail = app.clone();
    let left = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rest = left.clone();
    let bytes = update
        .download(
            move |chunk, total| {
                held += chunk;
                if told.elapsed() >= std::time::Duration::from_millis(100) {
                    let _ = app.emit(
                        "parzi://update-progress",
                        serde_json::json!({ "chunk": held, "total": total }),
                    );
                    held = 0;
                    told = std::time::Instant::now();
                }
                rest.store(held, std::sync::atomic::Ordering::Relaxed);
            },
            move || {
                let held = left.load(std::sync::atomic::Ordering::Relaxed);
                if held > 0 {
                    let _ = tail.emit(
                        "parzi://update-progress",
                        serde_json::json!({ "chunk": held, "total": null }),
                    );
                }
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    *state.bytes.lock().map_err(|e| e.to_string())? = Some(bytes);
    Ok(())
}

#[cfg(windows)]
const UPDATE_WINDOW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/update-window.exe"));

/// Where an update's installer and window wait. Cleared before each update,
/// and a while after launch, once the window has let go of it.
#[cfg(windows)]
fn update_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("parzi-update")
}

#[cfg(windows)]
pub fn clear_leftovers() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        let _ = std::fs::remove_dir_all(update_dir());
    });
}

#[cfg(not(windows))]
pub fn clear_leftovers() {}

/// Starts the update window on the installer, if this build has the window
/// and the download is an installer program (an `MZ` executable). Returns
/// whether it did; the caller then closes Parzi.
#[cfg(windows)]
fn hand_off(app: &AppHandle, to: &str, installer: &[u8]) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    if UPDATE_WINDOW.is_empty() || !installer.starts_with(b"MZ") {
        return Ok(false);
    }
    let dir = update_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("update folder: {e}"))?;
    let setup = dir.join("parzi-install.exe");
    let window = dir.join("parzi-update.exe");
    std::fs::write(&setup, installer).map_err(|e| format!("update installer: {e}"))?;
    std::fs::write(&window, UPDATE_WINDOW).map_err(|e| format!("update window: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Its own process group, so it outlives Parzi closing.
    const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;
    std::process::Command::new(&window)
        .arg("--update")
        .arg(&setup)
        .arg("--app")
        .arg(&exe)
        .args([
            "--from",
            &app.package_info().version.to_string(),
            "--to",
            to,
        ])
        .creation_flags(DETACHED)
        .spawn()
        .map_err(|e| format!("update window: {e}"))?;
    Ok(true)
}

/// Installs the downloaded update. Returns true when Parzi is closing for it
/// (the update window opens the new version); false when the caller restarts.
#[tauri::command]
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn update_install(app: AppHandle, state: State<'_, Updates>) -> Result<bool, String> {
    let update = state
        .pending
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("no update to install")?;
    let bytes = state
        .bytes
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or("the update is not downloaded yet")?;
    #[cfg(windows)]
    if hand_off(&app, &update.version, &bytes)? {
        app.exit(0);
        return Ok(true);
    }
    update.install(bytes).map_err(|e| e.to_string())?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stable_channel_never_follows_pre_releases() {
        assert!(endpoint(false).contains("/releases/latest/"));
        assert!(endpoint(true).contains("/updater-dev/"));
    }
}
