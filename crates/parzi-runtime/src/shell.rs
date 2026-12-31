use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, ChildStdout, Command};

use parzi_providers::process;
#[cfg(windows)]
use parzi_providers::process::CREATE_NO_WINDOW;

mod hosts;
mod urls;

use hosts::{load_saved_hosts, next_host_seq, save_hosts_file};
use urls::extract_loopback_urls;

pub const FOREGROUND_DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
pub const FOREGROUND_MAX_TIMEOUT: Duration = Duration::from_secs(600);
/// One try of a command that a wait runs again and again.
const PROBE_TIMEOUT: Duration = Duration::from_secs(120);
/// Antigravity puts a tool's answer past 10,000 characters in a file it then has to open.
const OUTPUT_CAP: usize = 8 * 1024;
const RING_KEEP: usize = 64 * 1024;
const SPILL_CAP: u64 = 8 * 1024 * 1024;
const STDERR_KEEP: usize = 16 * 1024;
const DRAIN_FOR: Duration = Duration::from_secs(2);
pub const MAX_BACKGROUND_PER_SESSION: usize = 8;
const BACKGROUND_MAX_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_JOB_URLS: usize = 4;

fn ingest_output(
    ring: &mut Vec<u8>,
    spill: &mut Option<std::fs::File>,
    spilled: &mut u64,
    chunk: &[u8],
) {
    use std::io::Write as _;
    let room = usize::try_from(SPILL_CAP.saturating_sub(*spilled))
        .unwrap_or(usize::MAX)
        .min(chunk.len());
    if let Some(f) = spill.as_mut() {
        if room > 0 && f.write_all(&chunk[..room]).is_ok() {
            *spilled += room as u64;
        } else {
            *spill = None;
        }
    }
    ring.extend_from_slice(chunk);
    if ring.len() > RING_KEEP {
        let cut = ring.len() - RING_KEEP;
        ring.drain(..cut);
    }
}

fn keep_tail(text: &mut String, keep: usize) -> bool {
    if text.len() <= keep {
        return false;
    }
    let mut cut = text.len() - keep;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    text.drain(..cut);
    true
}

async fn drain_stdout(
    stdout: &mut ChildStdout,
    ring: &mut Vec<u8>,
    spill: &mut Option<std::fs::File>,
    spilled: &mut u64,
) {
    let until = tokio::time::Instant::now() + DRAIN_FOR;
    let mut buf = [0u8; 8192];
    while let Ok(Ok(n)) = tokio::time::timeout_at(until, stdout.read(&mut buf)).await {
        if n == 0 {
            break;
        }
        ingest_output(ring, spill, spilled, &buf[..n]);
    }
}

fn drain_stderr<F>(mut stderr: ChildStderr, mut sink: F) -> tokio::task::JoinHandle<()>
where
    F: FnMut(&[u8]) + Send + 'static,
{
    tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        loop {
            match stderr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => sink(&buf[..n]),
            }
        }
    })
}

fn reap(mut child: Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let mut job = move || {
        if let Some(pid) = child.id() {
            process::kill_tree(pid);
        }
        let _ = child.start_kill();
    };
    match tokio::runtime::Handle::try_current() {
        Ok(rt) => drop(rt.spawn_blocking(job)),
        Err(_) => job(),
    }
}

/// What a waited-for command writes to stderr, until it moves to the background.
#[derive(Default)]
struct ErrSink {
    kept: Vec<u8>,
    moved: Option<String>,
}

struct Fg(Option<Child>);

impl Drop for Fg {
    fn drop(&mut self) {
        if let Some(child) = self.0.take() {
            reap(child);
        }
    }
}

pub struct ExecResult {
    pub exit: Option<i32>,
    pub timed_out: bool,
    /// Past its time and still going: the background shell it is now.
    pub moved: Option<String>,
    pub text: String,
    pub truncated: bool,
    pub spill: Option<PathBuf>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ShellJob {
    pub id: String,
    pub cmd: String,
    pub background: bool,
    pub running: bool,
    pub exit: Option<i32>,
    pub started: i64,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct HostJob {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    pub cmd: String,
    pub workdir: String,
    pub urls: Vec<String>,
    pub running: bool,
    pub exit: Option<i32>,
    pub started: i64,
    pub ms: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SavedHost {
    id: String,
    cmd: String,
    workdir: String,
    urls: Vec<String>,
    updated: i64,
    #[serde(skip)]
    job_id: Option<String>,
}

const FG_KEEP: usize = 30;
const MAX_SAVED_HOSTS: usize = 16;

#[derive(Debug, Clone, serde::Serialize)]
pub struct LogTail {
    pub text: String,
    pub next_offset: u64,
    pub running: bool,
    pub exit: Option<i32>,
}

struct LiveShell {
    cmd: String,
    workdir: PathBuf,
    host_id: Option<String>,
    started_at: i64,
    child: Option<Child>,
    buf: Vec<u8>,
    total: u64,
    spill: Option<std::fs::File>,
    spilled: u64,
    started: Instant,
    exit: Option<i32>,
    exited_at: Option<Instant>,
    drained: bool,
    urls: Vec<String>,
}

impl LiveShell {
    fn reserved(cmd: &str, workdir: PathBuf, host_id: Option<String>) -> Self {
        Self {
            cmd: cmd.to_string(),
            workdir,
            host_id,
            started_at: parzi_core::now_ms_i64(),
            child: None,
            buf: Vec::new(),
            total: 0,
            spill: None,
            spilled: 0,
            started: Instant::now(),
            exit: None,
            exited_at: None,
            drained: false,
            urls: Vec::new(),
        }
    }

    fn mark_exit(&mut self, code: i32) {
        self.exit = Some(code);
        self.exited_at.get_or_insert_with(Instant::now);
    }

    fn settled(&self) -> Option<i32> {
        let late = self.exited_at.is_some_and(|t| t.elapsed() > DRAIN_FOR * 2);
        self.exit.filter(|_| self.drained || late)
    }

    fn kill(&mut self) -> Option<Child> {
        self.mark_exit(-1);
        self.child.take()
    }

    fn enforce(&mut self) -> (bool, Option<Child>) {
        if self.exit.is_some() {
            return (false, None);
        }
        if self.started.elapsed() > BACKGROUND_MAX_LIFETIME {
            return (false, self.kill());
        }
        let Some(child) = self.child.as_mut() else {
            return (true, None);
        };
        let code = match child.try_wait() {
            Ok(None) => return (true, None),
            Ok(Some(status)) => status.code().unwrap_or(-1),
            Err(_) => -1,
        };
        self.mark_exit(code);
        (false, None)
    }

    fn ingest(&mut self, chunk: &[u8]) -> bool {
        ingest_output(&mut self.buf, &mut self.spill, &mut self.spilled, chunk);
        self.total += chunk.len() as u64;
        let mut changed = false;
        if self.urls.len() < MAX_JOB_URLS {
            let text = String::from_utf8_lossy(chunk);
            for url in extract_loopback_urls(&text) {
                if !self.urls.contains(&url) {
                    self.urls.push(url);
                    changed = true;
                    if self.urls.len() >= MAX_JOB_URLS {
                        break;
                    }
                }
            }
        }
        changed
    }
}

#[derive(Default)]
struct Registry {
    shells: HashMap<String, LiveShell>,
    seq: u64,
    host_seq: u64,
    hosts: Vec<SavedHost>,
    foreground: Vec<ShellJob>,
    /// The session's tool server, for `parzi connector` in its commands.
    link: Option<String>,
}

struct FgMark {
    inner: Arc<Mutex<Registry>>,
    id: String,
    begun: Instant,
    started: i64,
    exit: Option<i32>,
}

impl Drop for FgMark {
    fn drop(&mut self) {
        let mut reg = lock(&self.inner);
        if let Some(j) = reg.foreground.iter_mut().find(|j| j.id == self.id) {
            j.running = false;
            j.exit = Some(self.exit.unwrap_or(-1));
            j.ms = u64::try_from(self.begun.elapsed().as_millis()).unwrap_or(u64::MAX);
        }
        let extra = reg.foreground.len().saturating_sub(FG_KEEP);
        reg.foreground.drain(..extra);
    }
}

fn lock(inner: &Mutex<Registry>) -> MutexGuard<'_, Registry> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

fn normalize_workdir_key(path: &str) -> String {
    let trimmed = path.trim().replace('\\', "/");
    let trimmed = trimmed.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn append(inner: &Mutex<Registry>, sid: &str, id: &str, chunk: &[u8]) {
    let snapshot = {
        let mut reg = lock(inner);
        let meta = {
            let Some(sh) = reg.shells.get_mut(id) else {
                return;
            };
            if !sh.ingest(chunk) || sh.urls.is_empty() {
                None
            } else {
                Some((
                    sh.cmd.clone(),
                    sh.workdir.to_string_lossy().into_owned(),
                    sh.urls.clone(),
                    sh.host_id.clone(),
                ))
            }
        };
        let Some((cmd, workdir, urls, existing_hid)) = meta else {
            return;
        };
        let now = parzi_core::now_ms_i64();
        let cmd_trim = cmd.trim();
        let wd_key = normalize_workdir_key(&workdir);
        let found_idx = existing_hid
            .as_deref()
            .and_then(|hid| reg.hosts.iter().position(|h| h.id == hid))
            .or_else(|| {
                reg.hosts.iter().position(|h| {
                    h.cmd.trim() == cmd_trim && normalize_workdir_key(&h.workdir) == wd_key
                })
            });
        let hid = if let Some(idx) = found_idx {
            let h = &mut reg.hosts[idx];
            h.urls = urls;
            h.updated = now;
            h.job_id = Some(id.to_string());
            h.id.clone()
        } else {
            reg.host_seq += 1;
            let hid = format!("host-{}", reg.host_seq);
            reg.hosts.push(SavedHost {
                id: hid.clone(),
                cmd,
                workdir,
                urls,
                updated: now,
                job_id: Some(id.to_string()),
            });
            hid
        };
        if let Some(sh) = reg.shells.get_mut(id) {
            sh.host_id = Some(hid);
        }
        while reg.hosts.len() > MAX_SAVED_HOSTS {
            let drop_idx = reg
                .hosts
                .iter()
                .position(|h| {
                    h.job_id
                        .as_deref()
                        .and_then(|jid| reg.shells.get(jid))
                        .is_none_or(|sh| sh.exit.is_some())
                })
                .unwrap_or(0);
            reg.hosts.remove(drop_idx);
        }
        Some(reg.hosts.clone())
    };
    if let Some(hosts) = snapshot {
        save_hosts_file(sid, &hosts);
    }
}

#[derive(Clone, Default)]
pub struct ShellRegistry {
    inner: Arc<Mutex<Registry>>,
    sid: String,
}

impl ShellRegistry {
    pub fn new(sid: &str) -> Self {
        let hosts = load_saved_hosts(sid);
        let host_seq = next_host_seq(&hosts);
        Self {
            inner: Arc::new(Mutex::new(Registry {
                hosts,
                host_seq,
                ..Registry::default()
            })),
            sid: sid.to_string(),
        }
    }

    fn reg(&self) -> MutexGuard<'_, Registry> {
        lock(&self.inner)
    }

    fn dir(&self) -> std::io::Result<PathBuf> {
        let dir = parzi_core::paths::sessions_dir()
            .map_err(|e| std::io::Error::other(e.to_string()))?
            .join(&self.sid)
            .join("shell");
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Points this session's commands at its tool server, so `parzi
    /// connector` in them reaches the session's connectors.
    pub fn set_link(&self, url: Option<String>) {
        self.reg().link = url;
    }

    /// What a command's environment gets: the session's tool server, and Parzi's `bin` folder on
    /// its PATH.
    pub(crate) fn session_env(&self) -> HashMap<String, String> {
        let mut env = crate::mcp::child_env(&HashMap::new());
        if let Some(url) = self.reg().link.clone() {
            env.insert(crate::connector_cli::URL_VAR.into(), url);
        }
        if let Some(bin) = parzi_core::paths::parzi_dir()
            .ok()
            .map(|d| d.join("bin"))
            .filter(|d| d.is_dir())
        {
            let key = env
                .keys()
                .find(|k| k.eq_ignore_ascii_case("PATH"))
                .cloned()
                .unwrap_or_else(|| "PATH".into());
            let sep = if cfg!(windows) { ";" } else { ":" };
            let rest = env.get(&key).cloned().unwrap_or_default();
            env.insert(key, format!("{}{sep}{rest}", bin.display()));
        }
        env
    }

    fn spawn_shell(
        &self,
        cmd: &str,
        workdir: &std::path::Path,
    ) -> std::io::Result<(Child, ChildStdout, ChildStderr)> {
        let (program, mut args) = process::shell_program();
        args.push(cmd.to_string());
        let mut c = Command::new(program);
        c.args(&args)
            .env_clear()
            .envs(self.session_env())
            .current_dir(workdir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        c.creation_flags(CREATE_NO_WINDOW);
        let mut child = c.spawn()?;
        process::adopt(&child);
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("shell did not offer stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| std::io::Error::other("shell did not offer stderr"))?;
        Ok((child, stdout, stderr))
    }

    /// Runs a command a wait asks again and again, apart from the session's own list of commands.
    pub(crate) async fn probe(
        &self,
        cmd: &str,
        workdir: &std::path::Path,
    ) -> std::io::Result<(Option<i32>, String)> {
        use tokio::io::AsyncReadExt as _;
        let (mut child, mut stdout, mut stderr) = self.spawn_shell(cmd, workdir)?;
        let pid = child.id();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let work = async {
            let _ = tokio::join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err));
            child.wait().await
        };
        let ended = tokio::time::timeout(PROBE_TIMEOUT, work).await;
        let Ok(status) = ended else {
            if let Some(pid) = pid {
                let _ = tokio::task::spawn_blocking(move || process::kill_tree(pid)).await;
            }
            return Ok((None, "it did not answer in time".into()));
        };
        out.extend(err);
        Ok((status?.code(), String::from_utf8_lossy(&out).into_owned()))
    }

    /// Runs `cmd` and waits. Past `timeout` it is stopped, or with `go_on` left running as a
    /// background shell.
    pub async fn exec(
        &self,
        cmd: &str,
        workdir: &std::path::Path,
        timeout: Duration,
        go_on: bool,
    ) -> std::io::Result<ExecResult> {
        let timeout = timeout.clamp(Duration::from_secs(1), FOREGROUND_MAX_TIMEOUT);
        let deadline = tokio::time::Instant::now() + timeout;
        let spill_path = self
            .dir()?
            .join(format!("fg-{}.log", uuid::Uuid::new_v4().simple()));
        let (child, mut stdout, stderr) = self.spawn_shell(cmd, workdir)?;
        let fg_id = {
            let mut reg = self.reg();
            reg.seq += 1;
            let id = format!("fg-{}", reg.seq);
            reg.foreground.push(ShellJob {
                id: id.clone(),
                cmd: cmd.to_string(),
                background: false,
                running: true,
                exit: None,
                started: parzi_core::now_ms_i64(),
                ms: 0,
                urls: Vec::new(),
                host_id: None,
            });
            id
        };
        let mut mark = FgMark {
            inner: self.inner.clone(),
            id: fg_id,
            begun: Instant::now(),
            started: parzi_core::now_ms_i64(),
            exit: None,
        };
        let mut fg = Fg(Some(child));
        let Some(child) = fg.0.as_mut() else {
            return Err(std::io::Error::other("the shell vanished"));
        };
        let mut spill = std::fs::File::create(&spill_path).ok();
        let mut ring: Vec<u8> = Vec::new();
        let mut spilled: u64 = 0;
        let err_keep = Arc::new(Mutex::new(ErrSink::default()));
        let (err_sink, err_inner, err_sid) =
            (err_keep.clone(), self.inner.clone(), self.sid.clone());
        let mut err_task = drain_stderr(stderr, move |chunk| {
            let mut s = err_sink.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(id) = s.moved.as_deref() {
                return append(&err_inner, &err_sid, id, chunk);
            }
            s.kept.extend_from_slice(chunk);
            if s.kept.len() > STDERR_KEEP {
                let cut = s.kept.len() - STDERR_KEEP;
                s.kept.drain(..cut);
            }
        });
        let mut timed_out = false;
        let mut go_on_as = None;
        let mut out_open = true;
        let exit = loop {
            let mut buf = [0u8; 8192];
            tokio::select! {
                biased;
                status = child.wait() => break status.ok().and_then(|s| s.code()),
                n = stdout.read(&mut buf), if out_open => match n {
                    Ok(0) | Err(_) => out_open = false,
                    Ok(n) => ingest_output(&mut ring, &mut spill, &mut spilled, &buf[..n]),
                },
                () = tokio::time::sleep_until(deadline) => {
                    timed_out = true;
                    if go_on && self.has_room() {
                        go_on_as = Some(self.next_shell_id());
                        break None;
                    }
                    if let Some(pid) = child.id() {
                        let _ = tokio::task::spawn_blocking(move || process::kill_tree(pid)).await;
                    }
                    let _ = child.start_kill();
                    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                    break None;
                }
            }
        };
        if let Some((id, child)) = go_on_as.and_then(|id| Some((id, fg.0.take()?))) {
            let _ = std::fs::rename(&spill_path, spill_path.with_file_name(format!("{id}.log")));
            let mut text = {
                let mut err = err_keep.lock().unwrap_or_else(PoisonError::into_inner);
                if !err.kept.is_empty() {
                    ring.extend_from_slice(b"\n[stderr]\n");
                    ring.extend_from_slice(&err.kept);
                }
                let mut sh = LiveShell::reserved(cmd, workdir.to_path_buf(), None);
                sh.child = Some(child);
                sh.total = ring.len() as u64;
                sh.buf.clone_from(&ring);
                (sh.spill, sh.spilled) = (spill, spilled);
                (sh.started, sh.started_at) = (mark.begun, mark.started);
                let mut reg = self.reg();
                reg.foreground.retain(|j| j.id != mark.id);
                reg.shells.insert(id.clone(), sh);
                err.moved = Some(id.clone());
                String::from_utf8_lossy(&ring).into_owned()
            };
            keep_tail(&mut text, OUTPUT_CAP);
            tokio::spawn(pump(
                self.inner.clone(),
                self.sid.clone(),
                id.clone(),
                stdout,
                err_task,
            ));
            return Ok(ExecResult {
                exit: None,
                timed_out,
                moved: Some(id),
                text,
                truncated: false,
                spill: None,
            });
        }
        mark.exit = exit;
        drop(mark);
        if out_open {
            drain_stdout(&mut stdout, &mut ring, &mut spill, &mut spilled).await;
        }
        drop(spill);
        let _ = tokio::time::timeout(DRAIN_FOR, &mut err_task).await;
        err_task.abort();
        let mut text = String::from_utf8_lossy(&ring).into_owned();
        {
            let err = err_keep.lock().unwrap_or_else(PoisonError::into_inner);
            if !err.kept.is_empty() {
                text.push_str("\n[stderr]\n");
                text.push_str(&String::from_utf8_lossy(&err.kept));
            }
        }
        if !keep_tail(&mut text, OUTPUT_CAP) {
            let _ = std::fs::remove_file(&spill_path);
            return Ok(ExecResult {
                exit,
                timed_out,
                moved: None,
                text,
                truncated: false,
                spill: None,
            });
        }
        text = format!(
            "…[earlier output cut; full log: {}]\n{text}",
            spill_path.display()
        );
        Ok(ExecResult {
            exit,
            timed_out,
            moved: None,
            text,
            truncated: true,
            spill: Some(spill_path),
        })
    }

    fn has_room(&self) -> bool {
        let reg = self.reg();
        reg.shells.values().filter(|s| s.exit.is_none()).count() < MAX_BACKGROUND_PER_SESSION
    }

    fn next_shell_id(&self) -> String {
        let mut reg = self.reg();
        reg.seq += 1;
        format!("sh-{}", reg.seq)
    }

    /// The last output of a background shell from before Parzi was closed, which ended it.
    pub fn left_behind(&self, id: &str, tail: usize) -> Option<String> {
        let n = id.strip_prefix("sh-")?;
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let bytes = std::fs::read(self.dir().ok()?.join(format!("{id}.log"))).ok()?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        keep_tail(&mut text, tail);
        Some(text)
    }

    pub fn start(&self, cmd: &str, workdir: &std::path::Path) -> std::io::Result<String> {
        self.start_linked(cmd, workdir, None)
    }

    fn start_linked(
        &self,
        cmd: &str,
        workdir: &std::path::Path,
        explicit_host_id: Option<String>,
    ) -> std::io::Result<String> {
        let dir = self.dir()?;
        let wd_str = workdir.to_string_lossy().into_owned();
        let wd_key = normalize_workdir_key(&wd_str);
        let cmd_trim = cmd.trim();
        let (id, linked_host, prev_job) = {
            let mut reg = self.reg();
            let running = reg.shells.values().filter(|s| s.exit.is_none()).count();
            if running >= MAX_BACKGROUND_PER_SESSION {
                return Err(std::io::Error::other(format!(
                    "already running {running} background shells; kill one first"
                )));
            }
            let linked = explicit_host_id.or_else(|| {
                reg.hosts
                    .iter()
                    .find(|h| {
                        h.cmd.trim() == cmd_trim
                            && normalize_workdir_key(&h.workdir) == wd_key
                            && h.job_id
                                .as_deref()
                                .and_then(|jid| reg.shells.get(jid))
                                .is_none_or(|sh| sh.exit.is_some())
                    })
                    .map(|h| h.id.clone())
            });
            reg.seq += 1;
            let id = format!("sh-{}", reg.seq);
            reg.shells.insert(
                id.clone(),
                LiveShell::reserved(cmd, workdir.to_path_buf(), linked.clone()),
            );
            let prev_job = linked.as_deref().and_then(|hid| {
                reg.hosts.iter_mut().find(|h| h.id == hid).map(|h| {
                    h.updated = parzi_core::now_ms_i64();
                    h.job_id.replace(id.clone())
                })
            });
            (id, linked, prev_job.flatten())
        };
        let spill = std::fs::File::create(dir.join(format!("{id}.log"))).ok();
        let spawned = self.spawn_shell(cmd, workdir);
        let mut reg = self.reg();
        let (child, stdout, stderr) = match spawned {
            Ok(parts) => parts,
            Err(e) => {
                reg.shells.remove(&id);
                if let Some(hid) = linked_host.as_deref() {
                    if let Some(h) = reg.hosts.iter_mut().find(|h| h.id == hid) {
                        if h.job_id.as_deref() == Some(id.as_str()) {
                            h.job_id = prev_job;
                        }
                    }
                }
                return Err(e);
            }
        };
        match reg.shells.get_mut(&id) {
            Some(sh) if sh.exit.is_none() => {
                sh.child = Some(child);
                sh.spill = spill;
            }
            _ => {
                drop(reg);
                reap(child);
                return Err(std::io::Error::other(
                    "the shell was stopped while starting",
                ));
            }
        }
        drop(reg);
        let (err_inner, err_session, err_id) = (self.inner.clone(), self.sid.clone(), id.clone());
        let err_task = drain_stderr(stderr, move |chunk| {
            append(&err_inner, &err_session, &err_id, chunk);
        });
        tokio::spawn(pump(
            self.inner.clone(),
            self.sid.clone(),
            id.clone(),
            stdout,
            err_task,
        ));
        Ok(id)
    }

    fn with<F, T>(&self, id: &str, f: F) -> Option<T>
    where
        F: FnOnce(&mut LiveShell) -> T,
    {
        let (out, expired) = {
            let mut reg = self.reg();
            let sh = reg.shells.get_mut(id)?;
            let (_, expired) = sh.enforce();
            (f(sh), expired)
        };
        if let Some(child) = expired {
            reap(child);
        }
        Some(out)
    }

    pub fn logs(&self, id: &str, offset: u64, tail: usize) -> Option<LogTail> {
        let (bytes, total, exit) = self.with(id, |sh| {
            let buf_start = sh.total.saturating_sub(sh.buf.len() as u64);
            let from = offset.min(sh.total).max(buf_start);
            let at = usize::try_from(from - buf_start)
                .unwrap_or(usize::MAX)
                .min(sh.buf.len());
            (sh.buf[at..].to_vec(), sh.total, sh.settled())
        })?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        keep_tail(&mut text, tail);
        Some(LogTail {
            text,
            next_offset: total,
            running: exit.is_none(),
            exit,
        })
    }

    pub fn jobs(&self) -> Vec<ShellJob> {
        let mut reg = self.reg();
        let mut expired = vec![];
        let now = parzi_core::now_ms_i64();
        // Foreground first: the sort is stable, and a command that finished and
        // the one started right after it can share a millisecond.
        let mut out: Vec<ShellJob> = reg
            .foreground
            .iter()
            .cloned()
            .map(|mut j| {
                if j.running {
                    j.ms = u64::try_from(now - j.started).unwrap_or(0);
                }
                j
            })
            .collect();
        out.extend(reg.shells.iter_mut().map(|(id, sh)| {
            let (running, gone) = sh.enforce();
            expired.extend(gone);
            let ms = sh.exited_at.unwrap_or_else(Instant::now) - sh.started;
            ShellJob {
                id: id.clone(),
                cmd: sh.cmd.clone(),
                background: true,
                running,
                exit: sh.exit,
                started: sh.started_at,
                ms: u64::try_from(ms.as_millis()).unwrap_or(u64::MAX),
                urls: sh.urls.clone(),
                host_id: sh.host_id.clone(),
            }
        }));
        drop(reg);
        for child in expired {
            reap(child);
        }
        out.sort_by_key(|j| j.started);
        out
    }

    pub fn kill(&self, id: &str) -> bool {
        match self.with(id, |sh| sh.exit.is_none().then(|| sh.kill())) {
            Some(Some(child)) => {
                if let Some(child) = child {
                    reap(child);
                }
                true
            }
            _ => false,
        }
    }

    pub fn kill_all(&self) {
        let doomed: Vec<Child> = self
            .reg()
            .shells
            .values_mut()
            .filter(|s| s.exit.is_none())
            .filter_map(LiveShell::kill)
            .collect();
        for child in doomed {
            reap(child);
        }
    }
}

async fn pump(
    inner: Arc<Mutex<Registry>>,
    sid: String,
    id: String,
    mut stdout: ChildStdout,
    mut err_task: tokio::task::JoinHandle<()>,
) {
    let mut buf = [0u8; 8192];
    let mut out_open = true;
    loop {
        tokio::select! {
            biased;
            n = stdout.read(&mut buf), if out_open => match n {
                Ok(0) | Err(_) => out_open = false,
                Ok(n) => append(&inner, &sid, &id, &buf[..n]),
            },
            () = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
        let (live, expired) = lock(&inner)
            .shells
            .get_mut(&id)
            .map_or((false, None), LiveShell::enforce);
        if let Some(child) = expired {
            reap(child);
        }
        if !live {
            break;
        }
    }
    if out_open {
        let until = tokio::time::Instant::now() + DRAIN_FOR;
        while let Ok(Ok(n)) = tokio::time::timeout_at(until, stdout.read(&mut buf)).await {
            if n == 0 {
                break;
            }
            append(&inner, &sid, &id, &buf[..n]);
        }
    }
    let _ = tokio::time::timeout(DRAIN_FOR, &mut err_task).await;
    err_task.abort();
    if let Some(sh) = lock(&inner).shells.get_mut(&id) {
        sh.child.take();
        sh.drained = true;
        sh.spill = None;
    }
}

#[cfg(test)]
mod tests;
