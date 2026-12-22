//! Hosts: long-running commands (dev servers) saved per session, listed,
//! restarted and removed.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use parzi_providers::process;

use super::{reap, HostJob, Registry, SavedHost, ShellRegistry};

fn hosts_path(sid: &str) -> Option<PathBuf> {
    if sid.is_empty() {
        return None;
    }
    parzi_core::paths::sessions_dir()
        .ok()
        .map(|d| d.join(sid).join("shell").join("hosts.json"))
}

pub(super) fn load_saved_hosts(sid: &str) -> Vec<SavedHost> {
    let Some(path) = hosts_path(sid) else {
        return Vec::new();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(mut list) = serde_json::from_str::<Vec<SavedHost>>(&raw) else {
        return Vec::new();
    };
    list.retain(|h| !h.id.is_empty() && !h.cmd.trim().is_empty() && !h.urls.is_empty());
    list
}

pub(super) fn save_hosts_file(sid: &str, hosts: &[SavedHost]) {
    let Some(path) = hosts_path(sid) else {
        return;
    };
    if hosts.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(hosts) {
        let _ = std::fs::write(&path, json);
    }
}

pub(super) fn next_host_seq(hosts: &[SavedHost]) -> u64 {
    hosts
        .iter()
        .filter_map(|h| h.id.strip_prefix("host-")?.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
}

impl ShellRegistry {
    /// Reads persisted hosts for a session without creating a registry or
    /// touching the filesystem when no hosts file exists.
    pub fn hosts_saved(sid: &str) -> Vec<HostJob> {
        load_saved_hosts(sid)
            .into_iter()
            .map(|h| HostJob {
                id: h.id,
                job_id: None,
                cmd: h.cmd,
                workdir: h.workdir,
                urls: h.urls,
                running: false,
                exit: None,
                started: h.updated,
                ms: 0,
            })
            .collect()
    }

    pub fn hosts(&self) -> Vec<HostJob> {
        let mut reg = self.reg();
        let mut expired = vec![];
        let Registry { hosts, shells, .. } = &mut *reg;
        let out: Vec<HostJob> = hosts
            .iter()
            .map(|h| {
                if let Some(sh) = h.job_id.as_deref().and_then(|jid| shells.get_mut(jid)) {
                    let (running, gone) = sh.enforce();
                    expired.extend(gone);
                    let ms = sh.exited_at.unwrap_or_else(Instant::now) - sh.started;
                    let urls = if sh.urls.is_empty() {
                        h.urls.clone()
                    } else {
                        sh.urls.clone()
                    };
                    HostJob {
                        id: h.id.clone(),
                        job_id: h.job_id.clone(),
                        cmd: h.cmd.clone(),
                        workdir: h.workdir.clone(),
                        urls,
                        running,
                        exit: sh.exit,
                        started: sh.started_at,
                        ms: u64::try_from(ms.as_millis()).unwrap_or(u64::MAX),
                    }
                } else {
                    HostJob {
                        id: h.id.clone(),
                        job_id: None,
                        cmd: h.cmd.clone(),
                        workdir: h.workdir.clone(),
                        urls: h.urls.clone(),
                        running: false,
                        exit: None,
                        started: h.updated,
                        ms: 0,
                    }
                }
            })
            .collect();
        drop(reg);
        for child in expired {
            reap(child);
        }
        out
    }

    /// Starts a stopped host or cleanly restarts a running one in its saved
    /// working directory. Waits briefly for an existing process tree to exit
    /// so the port is freed before relaunching.
    pub async fn restart_host(&self, host_id: &str) -> std::io::Result<HostJob> {
        let (cmd, workdir, old_child) = {
            let mut reg = self.reg();
            let Registry { hosts, shells, .. } = &mut *reg;
            let Some(h) = hosts.iter().find(|h| h.id == host_id) else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "host not found",
                ));
            };
            let cmd = h.cmd.clone();
            let workdir = h.workdir.clone();
            let old_child = h
                .job_id
                .as_deref()
                .and_then(|jid| shells.get_mut(jid))
                .and_then(|sh| {
                    let (running, expired) = sh.enforce();
                    if let Some(child) = expired {
                        Some(child)
                    } else if running {
                        sh.kill()
                    } else {
                        None
                    }
                });
            (cmd, workdir, old_child)
        };
        let wd = PathBuf::from(&workdir);
        if !wd.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("folder no longer exists: {workdir}"),
            ));
        }
        if let Some(mut child) = old_child {
            if let Some(pid) = child.id() {
                let _ = tokio::task::spawn_blocking(move || process::kill_tree(pid)).await;
            }
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
        }
        self.start_linked(&cmd, &wd, Some(host_id.to_string()))?;
        self.hosts()
            .into_iter()
            .find(|h| h.id == host_id)
            .ok_or_else(|| std::io::Error::other("host disappeared while starting"))
    }

    pub fn remove_host(&self, host_id: &str) -> bool {
        let (removed, killed, snapshot) = {
            let mut reg = self.reg();
            let Registry { hosts, shells, .. } = &mut *reg;
            let Some(idx) = hosts.iter().position(|h| h.id == host_id) else {
                return false;
            };
            let removed_host = hosts.remove(idx);
            let killed = removed_host
                .job_id
                .as_deref()
                .and_then(|jid| shells.get_mut(jid))
                .and_then(|sh| sh.exit.is_none().then(|| sh.kill()).flatten());
            for sh in shells.values_mut() {
                if sh.host_id.as_deref() == Some(host_id) {
                    sh.host_id = None;
                }
            }
            (true, killed, hosts.clone())
        };
        if let Some(child) = killed {
            reap(child);
        }
        save_hosts_file(&self.sid, &snapshot);
        removed
    }
}
