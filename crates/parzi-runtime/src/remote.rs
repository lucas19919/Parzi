use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};

use crate::provision;

mod install;
mod link;

pub use install::{local_spec, setup, upgrade, Probe, Progress, SetupOptions};
pub use link::Link;

pub const REMOTE_BIN: &str = "~/.local/bin/parzi";
const RELEASES: &str = "lucas19919/Parzi";
const CONNECT: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_secs(120);
const SETUP_WAIT: Duration = Duration::from_secs(300);
const DOWNLOAD: Duration = Duration::from_secs(600);
const MAX_SPEC_NOTES_BYTES: usize = 8 * 1024 * 1024;
const MAX_REPLY: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub user: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<PathBuf>,
}

impl Target {
    pub fn parse(user: &str, host: &str) -> Result<Self, String> {
        let user = word(user, "user")?;
        let host = word(host, "host")?;
        let (host, port) = match host.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') && !p.is_empty() => {
                let port = p
                    .parse::<u16>()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| format!("`{p}` is not a port"))?;
                (h.to_string(), Some(port))
            }
            _ => (host, None),
        };
        if host.is_empty() {
            return Err("enter an SSH host".into());
        }
        Ok(Self {
            user,
            host,
            port,
            identity: None,
        })
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self.port {
            Some(p) => format!("{}@{}:{p}", self.user, self.host),
            None => format!("{}@{}", self.user, self.host),
        }
    }

    fn destination(&self) -> String {
        format!("{}@{}", self.user, self.host)
    }
}

fn word(field: &str, what: &str) -> Result<String, String> {
    let t = field.trim();
    if t.is_empty() {
        return Err(format!("enter an SSH {what}"));
    }
    if t.starts_with('-') || t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("the {what} must be a single word"));
    }
    Ok(t.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    #[serde(flatten)]
    pub target: Target,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub linked_at: i64,
}

fn saved_path() -> Option<PathBuf> {
    parzi_core::paths::parzi_dir()
        .ok()
        .map(|d| d.join("remote.json"))
}

#[must_use]
pub fn load_saved() -> Option<Saved> {
    let raw = std::fs::read_to_string(saved_path()?).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save(saved: &Saved) -> Result<(), String> {
    let path = saved_path().ok_or("no home directory")?;
    let body = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
    parzi_core::atomic_write(&path, &body).map_err(|e| e.to_string())
}

pub fn forget() -> Result<(), String> {
    match saved_path() {
        Some(p) if p.exists() => std::fs::remove_file(p).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone)]
pub struct Transport {
    program: OsString,
    args: Vec<OsString>,
    envs: Vec<(OsString, OsString)>,
}

impl Transport {
    #[must_use]
    pub fn ssh(target: &Target) -> Self {
        Self::build(target, true)
    }

    fn build(target: &Target, batch: bool) -> Self {
        let mut args: Vec<OsString> = vec![];
        let mut opt = |o: &str| {
            args.push("-o".into());
            args.push(o.into());
        };
        opt("ConnectTimeout=12");
        opt("StrictHostKeyChecking=accept-new");
        opt("ServerAliveInterval=20");
        opt("ServerAliveCountMax=3");
        if batch {
            opt("BatchMode=yes");
        } else {
            opt("NumberOfPasswordPrompts=1");
            opt("PreferredAuthentications=password,keyboard-interactive");
            opt("PubkeyAuthentication=no");
        }
        if let Some(key) = &target.identity {
            args.push("-i".into());
            args.push(key.clone().into_os_string());
        }
        if let Some(port) = target.port {
            args.push("-p".into());
            args.push(port.to_string().into());
        }
        args.push("-T".into());
        args.push(target.destination().into());
        Self {
            program: "ssh".into(),
            args,
            envs: vec![],
        }
    }

    fn with_password(target: &Target, askpass: &Askpass) -> Self {
        let mut t = Self::build(target, false);
        t.envs
            .push(("SSH_ASKPASS".into(), askpass.path.clone().into()));
        t.envs.push(("SSH_ASKPASS_REQUIRE".into(), "force".into()));
        t.envs.push(("DISPLAY".into(), "parzi:0".into()));
        t
    }

    #[must_use]
    pub fn custom(program: impl Into<OsString>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            envs: vec![],
        }
    }

    fn command(&self, remote: &str) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&self.program);
        cmd.args(&self.args).arg(remote);
        for (k, v) in &self.envs {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
        cmd.kill_on_drop(true);
        cmd
    }

    pub async fn script(&self, script: &str, wait: Duration) -> Result<Ran, String> {
        let mut lines = vec![];
        let ran = self
            .script_lines(script, wait, |l| lines.push(l.to_string()))
            .await?;
        Ok(Ran {
            stdout: lines.join("\n"),
            ..ran
        })
    }

    pub async fn script_lines(
        &self,
        script: &str,
        wait: Duration,
        mut on_line: impl FnMut(&str),
    ) -> Result<Ran, String> {
        let mut cmd = self.command("sh -s");
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(spawn_error)?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        let body = script.as_bytes().to_vec();
        let feed = tokio::spawn(async move {
            let _ = stdin.write_all(&body).await;
            let _ = stdin.shutdown().await;
        });
        let err = tokio::spawn(read_tail(stderr));
        let work = async {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                let n = provision::read_line_capped(&mut reader, &mut buf, 1024 * 1024)
                    .await
                    .map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                on_line(String::from_utf8_lossy(&buf).trim_end());
            }
            child.wait().await.map_err(|e| e.to_string())
        };
        let status = tokio::time::timeout(wait, work)
            .await
            .map_err(|_| "the remote did not finish in time".to_string())??;
        feed.abort();
        let stderr = err.await.unwrap_or_default();
        Ok(Ran {
            ok: status.success(),
            code: status.code(),
            stdout: String::new(),
            stderr,
        })
    }

    #[must_use]
    pub fn terminal_args(&self, remote: &str) -> Option<Vec<String>> {
        if self.program != "ssh" {
            return None;
        }
        let mut out: Vec<String> = vec!["ssh".into(), "-t".into()];
        for a in &self.args {
            let a = a.to_string_lossy().to_string();
            if a != "-T" && a != "BatchMode=yes" {
                out.push(a);
            } else if a == "BatchMode=yes" {
                out.pop();
            }
        }
        out.push(remote.to_string());
        Some(out)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Ran {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    #[must_use]
    pub fn why(&self) -> String {
        if let Some(line) = self
            .stdout
            .lines()
            .find_map(|l| l.strip_prefix("PARZI-ERR "))
        {
            return line.trim().to_string();
        }
        last_line(&self.stderr)
    }
}

fn last_line(text: &str) -> String {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(300)
        .collect()
}

fn spawn_error(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "no SSH client found. Install OpenSSH".into()
    } else {
        format!("could not start ssh: {e}")
    }
}

async fn read_tail(mut r: impl tokio::io::AsyncRead + Unpin) -> String {
    let mut all = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                all.extend_from_slice(&buf[..n]);
                if all.len() > 16 * 1024 {
                    all.drain(..all.len() - 8 * 1024);
                }
            }
        }
    }
    String::from_utf8_lossy(&all).to_string()
}

#[must_use]
pub fn unreachable(stderr: &str) -> bool {
    let l = stderr.to_lowercase();
    [
        "could not resolve hostname",
        "name or service not known",
        "connection timed out",
        "operation timed out",
        "connection refused",
        "no route to host",
        "network is unreachable",
        "connection reset",
    ]
    .iter()
    .any(|m| l.contains(m))
}

struct Askpass {
    path: PathBuf,
}

impl Drop for Askpass {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn askpass_dir() -> Result<PathBuf, String> {
    Ok(parzi_core::paths::parzi_dir()
        .map_err(|e| e.to_string())?
        .join("tmp"))
}

pub fn sweep_askpass() {
    let Ok(dir) = askpass_dir() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with("askpass-") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Askpass {
    fn write(password: &str) -> Result<Self, String> {
        if password
            .chars()
            .any(|c| c == '\r' || c == '\n' || c == '\0')
        {
            return Err("that password has characters ssh cannot take".into());
        }
        sweep_askpass();
        let dir = askpass_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        if cfg!(windows) {
            let path = dir.join(format!("askpass-{id}.bat"));
            let body = format!(
                "@echo off\r\nsetlocal DisableDelayedExpansion\r\necho({}\r\n",
                batch_escape(password)
            );
            std::fs::write(&path, body).map_err(|e| e.to_string())?;
            Ok(Self { path })
        } else {
            let path = dir.join(format!("askpass-{id}.sh"));
            let body = format!("#!/bin/sh\nprintf '%s\\n' {}\n", sh_quote(password));
            write_private(&path, body.as_bytes(), 0o700)?;
            Ok(Self { path })
        }
    }
}

fn write_private(path: &Path, bytes: &[u8], _mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(_mode)
            .open(path)
            .map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }
}

fn batch_escape(password: &str) -> String {
    let mut out = String::with_capacity(password.len() + 4);
    for c in password.chars() {
        match c {
            '%' => out.push_str("%%"),
            '&' | '|' | '<' | '>' | '^' | '"' | '(' | ')' => {
                out.push('^');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

pub use parzi_providers::process::sh_quote;

#[cfg(test)]
mod tests;
