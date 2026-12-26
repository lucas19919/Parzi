//! Says in the log when the app stops answering. Two beats, so a freeze can be
//! told apart afterwards: the async runtime (agent runs, timers, most commands)
//! and the window's UI thread (buttons, dialogs, page tabs, the wallpaper).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::AppHandle;

const RUNTIME_TICK: Duration = Duration::from_secs(1);
const UI_TICK: Duration = Duration::from_secs(2);
/// Later than this counts as a stall worth a line.
const LATE: Duration = Duration::from_millis(1500);
const UI_GIVE_UP: Duration = Duration::from_secs(5);
const UI_REPEAT: Duration = Duration::from_secs(10);
const BLOCKING_TICK: Duration = Duration::from_secs(3);

/// The last command the window ran and the last thing that happened to a
/// window, with when: a stuck UI thread is most likely still in one of them.
static LAST_CALL: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static LAST_EVENT: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn note(slot: &Mutex<Option<(String, Instant)>>, what: String) {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((what, Instant::now()));
}

pub fn note_call(command: &str) {
    note(&LAST_CALL, command.to_string());
}

pub fn note_event(label: &str, event: &tauri::WindowEvent) {
    let kind = format!("{event:?}");
    let kind = kind.split(['(', ' ', '{']).next().unwrap_or_default();
    note(&LAST_EVENT, format!("{kind} on {label}"));
}

/// `last command quick_close 3 s ago, last window event Resized on main 0 s ago`.
fn last_seen() -> String {
    let said = |slot: &Mutex<Option<(String, Instant)>>, what: &str| {
        slot.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(name, at)| format!("last {what} {name} {} s ago", at.elapsed().as_secs()))
    };
    [
        said(&LAST_CALL, "command"),
        said(&LAST_EVENT, "window event"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Called on the UI thread, as the app starts.
pub fn start(app: &AppHandle) {
    #[cfg(all(windows, target_arch = "x86_64"))]
    crate::stuck::this_is_the_ui_thread();
    pulse();
    runtime_beat();
    blocking_beat();
    ui_beat(app.clone());
}

/// How long this whole process has been paused, in ms: a PC that slept, not
/// work that got stuck.
static PAUSED_MS: AtomicU64 = AtomicU64::new(0);

/// A thread that only sleeps, a second at a time. Nothing in Parzi can hold it
/// up, so when it wakes late everything was paused.
fn pulse() {
    let spawned = std::thread::Builder::new()
        .name("parzi-pulse".into())
        .spawn(|| loop {
            let asked = Instant::now();
            std::thread::sleep(RUNTIME_TICK);
            let late = asked.elapsed().saturating_sub(RUNTIME_TICK);
            if late >= LATE / 2 {
                PAUSED_MS.fetch_add(ms(late), Ordering::Relaxed);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("pulse did not start: {e}");
    }
}

/// Whether a wait of `late` was the PC sleeping: most of it passed while the
/// whole process was paused.
fn slept(late: Duration, paused_before: u64, paused_now: u64) -> bool {
    paused_now.saturating_sub(paused_before) >= ms(late) / 2
}

/// A task that wakes every second. If it wakes late, the runtime's worker
/// threads were all busy or blocked, so every session and command waited too.
fn runtime_beat() {
    tauri::async_runtime::spawn(async {
        loop {
            let paused = PAUSED_MS.load(Ordering::Relaxed);
            let asked = Instant::now();
            tokio::time::sleep(RUNTIME_TICK).await;
            let late = asked.elapsed().saturating_sub(RUNTIME_TICK);
            if late >= LATE {
                // The pulse may wake a moment after this task does.
                tokio::time::sleep(RUNTIME_TICK * 2).await;
                if slept(late, paused, PAUSED_MS.load(Ordering::Relaxed)) {
                    continue;
                }
                tracing::warn!(
                    late_ms = ms(late),
                    "async runtime stalled: its worker threads were blocked, so sessions and commands waited"
                );
            }
        }
    });
}

/// Hands the blocking pool a no-op every few seconds and times how long it takes
/// to start. Tool calls, dialogs, wallpaper and project commands all run there,
/// so when this waits, they wait too: the pool is full of jobs that do not finish.
fn blocking_beat() {
    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(BLOCKING_TICK).await;
            let asked = Instant::now();
            let mut probe = tokio::task::spawn_blocking(|| ());
            if tokio::time::timeout(LATE, &mut probe).await.is_err() {
                tracing::warn!(
                    "blocking pool is full: a no-op has waited {} ms to start, so tool calls and commands that use it are waiting",
                    ms(asked.elapsed())
                );
                let _ = probe.await;
                tracing::warn!(
                    "blocking pool is free again after {} s",
                    asked.elapsed().as_secs()
                );
            }
        }
    });
}

/// Logs the calls the UI thread is stuck in, unless they are the ones in `last`:
/// a thread that waits says so once, one that spins shows where it goes.
fn stuck_in(last: Option<String>) -> Option<String> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    let calls = Some(crate::stuck::ui_calls().join(" < "));
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let calls: Option<String> = None;
    if let Some(calls) = calls.as_ref().filter(|c| last.as_ref() != Some(*c)) {
        tracing::warn!("UI thread is stuck in: {calls}");
    }
    calls
}

/// Posts a no-op to the UI thread and times the answer. One request is in flight
/// at a time, so a frozen window does not pile up work.
fn ui_beat(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("parzi-watchdog".into())
        .spawn(move || loop {
            std::thread::sleep(UI_TICK);
            let (tx, rx) = channel();
            let paused = PAUSED_MS.load(Ordering::Relaxed);
            let asked = Instant::now();
            if app
                .run_on_main_thread(move || {
                    let _ = tx.send(());
                })
                .is_err()
            {
                return;
            }
            match rx.recv_timeout(UI_GIVE_UP) {
                Ok(()) => {
                    let took = asked.elapsed();
                    if took >= LATE && !slept(took, paused, PAUSED_MS.load(Ordering::Relaxed)) {
                        tracing::warn!(
                            took_ms = ms(took),
                            "UI thread was slow to answer"
                        );
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    tracing::warn!(
                        "UI thread has not answered for {} s: buttons, dialogs and page tabs are stuck ({})",
                        UI_GIVE_UP.as_secs(),
                        last_seen()
                    );
                    let mut was_in = stuck_in(None);
                    loop {
                        match rx.recv_timeout(UI_REPEAT) {
                            Ok(()) => {
                                tracing::warn!(
                                    "UI thread answered again after {} s",
                                    asked.elapsed().as_secs()
                                );
                                break;
                            }
                            Err(RecvTimeoutError::Timeout) => {
                                tracing::warn!(
                                    "UI thread still not answering after {} s",
                                    asked.elapsed().as_secs()
                                );
                                was_in = stuck_in(was_in);
                            }
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("watchdog did not start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pc_that_slept_is_no_stall() {
        let late = Duration::from_secs(600);
        assert!(slept(late, 5_000, 5_000 + 598_000));
        assert!(!slept(late, 5_000, 5_000));
        // Slept earlier, stuck now.
        assert!(!slept(late, 700_000, 700_000));
    }

    #[test]
    fn a_stuck_window_says_what_it_last_did() {
        note_call("window_fullscreen");
        note_event("main", &tauri::WindowEvent::Focused(true));
        let seen = last_seen();
        assert!(
            seen.contains("last command window_fullscreen 0 s ago"),
            "{seen}"
        );
        assert!(
            seen.contains("last window event Focused on main 0 s ago"),
            "{seen}"
        );
    }
}
