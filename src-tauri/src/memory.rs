//! How much memory Parzi takes: the app itself, its window (the webview's
//! processes) and the agents it is running, so "it got slow" comes with a
//! number (Settings, General) and the log shows how it grows over a day.

use std::time::Duration;

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Bytes in memory, by what holds them.
#[derive(Serialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub app: u64,
    pub window: u64,
    pub agents: u64,
}

const EVERY: Duration = Duration::from_mins(10);

fn is_window(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("msedgewebview2") || name.contains("webkit")
}

/// Sorts the processes started from `me`, however deep, by what they are.
fn sort(me: Pid, sys: &System) -> Memory {
    let mut m = Memory::default();
    for (pid, p) in sys.processes() {
        let mut ours = *pid == me;
        let mut up = p.parent();
        for _ in 0..16 {
            if ours {
                break;
            }
            let Some(parent) = up else { break };
            ours = parent == me;
            up = sys.process(parent).and_then(sysinfo::Process::parent);
        }
        if !ours {
            continue;
        }
        let bytes = p.memory();
        if *pid == me {
            m.app += bytes;
        } else if is_window(&p.name().to_string_lossy()) {
            m.window += bytes;
        } else {
            m.agents += bytes;
        }
    }
    m
}

pub fn measure() -> Memory {
    let Ok(mut sys) = System::new() else {
        return Memory::default();
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    sort(Pid::from_u32(std::process::id()), &sys)
}

fn mb(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

/// Notes the memory in the log every ten minutes.
pub fn start() {
    let _ = std::thread::Builder::new()
        .name("parzi-memory".into())
        .spawn(|| loop {
            std::thread::sleep(EVERY);
            let m = measure();
            tracing::info!(
                app_mb = mb(m.app),
                window_mb = mb(m.window),
                agents_mb = mb(m.agents),
                "memory"
            );
        });
}

#[tauri::command]
pub async fn app_memory() -> Memory {
    tauri::async_runtime::spawn_blocking(measure)
        .await
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_counts_itself() {
        let m = measure();
        assert!(m.app > 0, "{m:?}");
    }

    #[test]
    fn webview_processes_are_the_window() {
        assert!(is_window("msedgewebview2.exe"));
        assert!(is_window("WebKitWebProcess"));
        assert!(!is_window("claude.exe"));
    }
}
