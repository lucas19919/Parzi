use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use parzi_core::brain::yaml_unquote;

mod import;
mod scan;
#[cfg(test)]
mod tests;

use import::import_with;
use scan::local_scan;

const NOTE_CAP: u64 = 256 * 1024;
const JSON_CAP: u64 = 8 * 1024 * 1024;
const MAX_FOLDERS: usize = 200;
const CODEX_FILES: usize = 300;

const TOOLS: [(&str, &str); 6] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("grok", "Grok"),
    ("cursor", "Cursor"),
    ("opencode", "OpenCode"),
    ("gemini", "Gemini"),
];

#[derive(Debug, Clone, Serialize)]
pub struct Scan {
    pub tools: Vec<ToolSource>,
    pub folders: Vec<FolderCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSource {
    pub id: String,
    pub name: String,
    pub found: bool,
    pub notes: Vec<NoteCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteCandidate {
    pub source: String,
    pub title: String,
    pub kind: String,
    pub project_folder: Option<String>,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderCandidate {
    pub path: String,
    pub name: String,
    pub sources: Vec<String>,
    pub last_used: Option<i64>,
    pub exists: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub notes: usize,
    pub projects: usize,
    pub skipped: Vec<String>,
}

#[tauri::command]
pub async fn onboard_scan() -> Result<Scan, String> {
    crate::files::off_thread(|| {
        let env = Env::system()?;
        let (tools, folders) = local_scan(&env);
        Ok(Scan { tools, folders })
    })
    .await
}

#[tauri::command]
pub async fn onboard_import(
    notes: Vec<String>,
    folders: Vec<String>,
) -> Result<ImportReport, String> {
    crate::files::off_thread(move || {
        let env = Env::system()?;
        Ok(import_with(&env, &notes, &folders))
    })
    .await
}

#[tauri::command]
pub async fn agent_install(provider: String) -> Result<(), String> {
    let script = parzi_providers::install_script(&provider)
        .ok_or_else(|| format!("no install is known for {provider}"))?;
    let name = parzi_providers::display_name(&provider);
    open_terminal(&format!("Install {name}"), &script)
}

#[tauri::command]
pub async fn agent_login(
    app: AppHandle,
    state: State<'_, AppState>,
    provider: String,
) -> Result<bool, String> {
    let cfg = state.orch.config();
    match parzi_providers::login_script(&provider, &cfg) {
        Some(script) => {
            let name = parzi_providers::display_name(&provider);
            open_terminal(&format!("Sign in to {name}"), &script).map(|()| false)
        }
        None => {
            let step = |step: &str| {
                let _ = app.emit(
                    "parzi://sign-in",
                    serde_json::json!({ "provider": provider, "step": step }),
                );
            };
            step("starting");
            parzi_providers::sign_in(&provider, &cfg, || step("browser"))
                .await
                .map(|()| true)
                .map_err(|e| e.message)
        }
    }
}

#[cfg(windows)]
pub(crate) fn open_terminal(title: &str, script: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let title = title.replace('\'', "''");
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-NoExit",
            "-Command",
        ])
        .arg(format!("$Host.UI.RawUI.WindowTitle = '{title}'; {script}"))
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(drop)
        .map_err(|e| format!("could not open a terminal: {e}"))
}

#[cfg(target_os = "macos")]
pub(crate) fn open_terminal(_title: &str, script: &str) -> Result<(), String> {
    let script = script.replace('\\', "\\\\").replace('"', "\\\"");
    let tell = format!("tell application \"Terminal\" to do script \"{script}\"");
    let mut child = Command::new("osascript")
        .args([
            "-e",
            tell.as_str(),
            "-e",
            "tell application \"Terminal\" to activate",
        ])
        .spawn()
        .map_err(|e| format!("could not open Terminal: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn open_terminal(_title: &str, script: &str) -> Result<(), String> {
    Err(format!("Open a terminal and run: {script}"))
}

struct Env {
    home: PathBuf,
    parzi: PathBuf,
    temp: PathBuf,
}

impl Env {
    fn system() -> Result<Self, String> {
        Ok(Self {
            home: std::env::home_dir().ok_or("cannot locate the home folder")?,
            parzi: parzi_core::paths::parzi_dir().map_err(|e| e.to_string())?,
            temp: std::env::temp_dir(),
        })
    }
}

enum Place {
    Flat(String),
    Skill(String),
    Memory(String, String),
}

struct Cand {
    tool: &'static str,
    note: NoteCandidate,
    place: Place,
}

struct Hit {
    path: String,
    tool: &'static str,
    at: Option<i64>,
}

fn hit(path: &str, tool: &'static str, at: Option<i64>) -> Hit {
    Hit {
        path: path.to_string(),
        tool,
        at,
    }
}

fn sub(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, s| p.join(s))
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn dirs(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|p| p.is_dir() && !file_name(p).starts_with('.'))
        .collect()
}

fn files_with(dir: &Path, ext: &str) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
        })
        .collect()
}

fn mtime_ms(p: &Path) -> Option<i64> {
    let t = fs::metadata(p).and_then(|m| m.modified()).ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(d.as_millis()).ok()
}

fn is_secret(rel: &Path) -> bool {
    rel.components().any(|c| {
        let Component::Normal(n) = c else {
            return false;
        };
        let n = n.to_string_lossy().to_lowercase();
        ["token", "secret", "oauth", "credential", "cookie"]
            .iter()
            .any(|w| n.contains(w))
            || [".key", ".sqlite", ".db", ".pem"]
                .iter()
                .any(|e| n.ends_with(e))
            || ["auth.json", "cap_sid", "login data", "web data"].contains(&n.as_str())
    })
}

fn named_secret(p: &Path) -> bool {
    p.file_name().is_none_or(|n| is_secret(Path::new(n)))
}

fn read_capped(p: &Path, cap: u64) -> Result<String, String> {
    if named_secret(p) {
        return Err("refused to read a credential file".into());
    }
    let meta = fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > cap {
        return Err(format!("larger than {} KB", cap / 1024));
    }
    let mut s = String::new();
    File::open(p)
        .and_then(|f| f.take(cap).read_to_string(&mut s))
        .map_err(|e| e.to_string())?;
    Ok(s)
}

fn read_json<T: serde::de::DeserializeOwned>(p: &Path, cap: u64) -> Option<T> {
    if named_secret(p) {
        return None;
    }
    let f = File::open(p).ok()?;
    serde_json::from_reader(BufReader::new(f.take(cap))).ok()
}

fn head_lines(p: &Path, n: usize) -> Vec<String> {
    if named_secret(p) {
        return Vec::new();
    }
    File::open(p)
        .map(|f| {
            BufReader::new(f.take(NOTE_CAP))
                .lines()
                .take(n)
                .map_while(Result::ok)
                .collect()
        })
        .unwrap_or_default()
}

fn norm_with(raw: &str, windows: bool) -> Option<String> {
    let raw = raw.trim();
    if !windows {
        if !raw.starts_with('/') {
            return None;
        }
        let mut out = String::with_capacity(raw.len());
        for c in raw.chars() {
            if !(c == '/' && out.ends_with('/')) {
                out.push(c);
            }
        }
        while out.len() > 1 && out.ends_with('/') {
            out.pop();
        }
        return Some(out);
    }
    let s = raw.replace('/', "\\");
    let s = s
        .strip_prefix(r"\\?\UNC\")
        .map(|r| format!(r"\\{r}"))
        .or_else(|| s.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or(s);
    let unc = s.starts_with(r"\\");
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !(c == '\\' && out.ends_with('\\')) {
            out.push(c);
        }
    }
    if unc {
        out.insert(0, '\\');
    }
    while out.len() > 3 && out.ends_with('\\') {
        out.pop();
    }
    let b = out.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    if drive {
        out[..1].make_ascii_uppercase();
    }
    (drive || (unc && out.len() > 2)).then_some(out)
}

fn norm_path(raw: &str) -> Option<String> {
    norm_with(raw, cfg!(windows))
}

fn key(path: &str) -> String {
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

fn last_segment(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() {
        "project".into()
    } else {
        out.to_string()
    }
}

fn unique_slug(base: &str, used: &HashSet<String>) -> String {
    if !used.contains(base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let s = format!("{base}-{n}");
        if !used.contains(&s) {
            return s;
        }
        n += 1;
    }
}

fn safe_name(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let out = out.trim_start_matches('.');
    if out.is_empty() {
        "note".into()
    } else {
        out.to_string()
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn claude_encode(path: &str) -> String {
    path.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn strip_hash(id: &str) -> &str {
    match id.rsplit_once('-') {
        Some((head, tail))
            if !head.is_empty()
                && tail.len() == 8
                && tail.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            head
        }
        _ => id,
    }
}

fn strip_frontmatter(s: &str) -> &str {
    let s = s.trim_start_matches('\u{feff}');
    let Some(rest) = s.strip_prefix("---") else {
        return s;
    };
    let mut off = 0;
    for (i, line) in rest.split_inclusive('\n').enumerate() {
        off += line.len();
        if i == 0 {
            if !line.trim().is_empty() {
                return s;
            }
        } else if line.trim_end() == "---" {
            return rest[off..].trim_start_matches(['\r', '\n']);
        }
    }
    s
}

fn front_field(s: &str, field: &str) -> Option<String> {
    let mut lines = s.trim_start_matches('\u{feff}').lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    for line in lines {
        let line = line.trim_end();
        if line == "---" {
            break;
        }
        if let Some(v) = line.strip_prefix(field).and_then(|r| r.strip_prefix(':')) {
            return Some(yaml_unquote(v));
        }
    }
    None
}

fn tilde(p: &Path, home: &Path) -> String {
    p.strip_prefix(home).map_or_else(
        |_| p.to_string_lossy().into_owned(),
        |rel| {
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            format!("~/{}", parts.join("/"))
        },
    )
}
