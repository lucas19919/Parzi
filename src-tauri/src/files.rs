use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use crate::AppState;

/// Runs blocking work off the async threads; the one helper every command uses.
pub(crate) async fn off_thread<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn remote_or_device(raw: &str) -> bool {
    let b = raw.trim().as_bytes();
    let sep = |c: &u8| *c == b'\\' || *c == b'/';
    let unc = b.len() >= 2 && sep(&b[0]) && sep(&b[1]);
    let nt = b.len() >= 4 && sep(&b[0]) && b[1] == b'?' && b[2] == b'?' && sep(&b[3]);
    unc || nt
}

fn normalize_lexical(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(std::path::MAIN_SEPARATOR.to_string());
    }
    out
}

/// A local path from the window, tidied. Any local path opens; a network or
/// device path (`\\host\share`, `\\?\`) never does: on Windows merely
/// touching one sends the signed-in user's credentials to that host, and a
/// path in an agent's reply can be one.
fn resolve_path(raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("empty path".into());
    }
    if remote_or_device(raw) {
        return Err("network and device paths are not opened".into());
    }
    Ok(normalize_lexical(Path::new(raw)))
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, start: Option<String>) -> Result<Option<String>, String> {
    let mut builder = app.dialog().file().set_title("Choose a folder");
    if let Some(dir) = start
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        builder = builder.set_directory(dir);
    }
    let (tx, rx) = oneshot::channel();
    builder.pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx
        .await
        .map_err(|_| "the folder dialog closed".to_string())?
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn git_branch(cwd: String) -> Result<String, String> {
    if cwd.is_empty() {
        return Ok(String::new());
    }
    let cwd = resolve_path(&cwd)?;
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&cwd)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
    let out = cmd.output().await.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Ok(String::new());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tauri::command]
pub async fn git_branches(cwd: String) -> Result<crate::worktree::Branches, String> {
    if cwd.is_empty() {
        return Ok(crate::worktree::Branches::default());
    }
    off_thread(move || {
        let dir = resolve_path(&cwd)?;
        Ok(crate::worktree::branches(&dir))
    })
    .await
}

#[tauri::command]
pub async fn git_worktrees(cwd: String) -> Result<Vec<crate::worktree::WorktreeEntry>, String> {
    if cwd.is_empty() {
        return Ok(vec![]);
    }
    off_thread(move || {
        let dir = resolve_path(&cwd)?;
        Ok(crate::worktree::list_worktrees(&dir))
    })
    .await
}

#[tauri::command]
pub async fn git_switch_branch(cwd: String, branch: String) -> Result<String, String> {
    if cwd.is_empty() {
        return Err("No workspace folder.".into());
    }
    off_thread(move || {
        let dir = resolve_path(&cwd)?;
        crate::worktree::switch_branch(&dir, &branch)
    })
    .await
}

#[tauri::command]
pub async fn git_create_worktree(
    cwd: String,
    base: String,
    name: String,
) -> Result<String, String> {
    if cwd.is_empty() {
        return Err("No workspace folder.".into());
    }
    off_thread(move || {
        let dir = resolve_path(&cwd)?;
        let base_ref = if base.trim().is_empty() {
            "HEAD"
        } else {
            base.trim()
        };
        let label = if name.trim().is_empty() {
            "session"
        } else {
            name.trim()
        };
        let path = crate::worktree::create(&dir, base_ref, label)?;
        Ok(path.display().to_string())
    })
    .await
}

#[tauri::command]
pub async fn list_files(root: String, query: String) -> Result<Vec<String>, String> {
    const SKIP: &[&str] = &[
        ".git",
        "node_modules",
        "target",
        "dist",
        ".venv",
        "__pycache__",
    ];
    if root.is_empty() {
        return Ok(vec![]);
    }
    let q = query.to_lowercase();
    off_thread(move || {
        let root_path = resolve_path(&root)?;
        let mut out = vec![];
        let mut stack = vec![(root_path.clone(), 0u8)];
        let mut visited = 0usize;
        while let Some((dir, depth)) = stack.pop() {
            if depth > 4 || out.len() >= 200 || visited >= 5000 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                visited += 1;
                if visited >= 5000 || out.len() >= 200 {
                    break;
                }
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                    continue;
                }
                let Ok(kind) = e.file_type() else {
                    continue;
                };
                if kind.is_symlink() {
                    continue;
                }
                let p = e.path();
                if kind.is_dir() {
                    stack.push((p, depth + 1));
                } else if let Ok(rel) = p.strip_prefix(&root_path) {
                    let s = rel.to_string_lossy().replace('\\', "/");
                    if q.is_empty() || s.to_lowercase().contains(&q) {
                        out.push(s);
                    }
                    if out.len() >= 200 {
                        break;
                    }
                }
            }
        }
        out.sort();
        Ok(out)
    })
    .await
}

/// One entry of a folder, for the Files pane's tree.
#[derive(serde::Serialize)]
pub struct DirEntry {
    name: String,
    dir: bool,
}

/// Folders that are only noise in a project tree: version control and
/// build or package output nobody browses by hand.
const TREE_SKIP: &[&str] = &[".git", "node_modules", "target", "__pycache__", ".venv"];

/// The entries of one folder under `root` (`rel` empty for the root itself),
/// folders first, each group by name. `rel` may not leave `root`.
#[tauri::command]
pub async fn list_dir(root: String, rel: String) -> Result<Vec<DirEntry>, String> {
    if root.is_empty() {
        return Ok(vec![]);
    }
    off_thread(move || {
        let base = resolve_path(&root)?;
        let rel = rel.trim_matches(['/', '\\']);
        let dir = if rel.is_empty() {
            base.clone()
        } else {
            base.join(rel)
        };
        if !rel.is_empty()
            && Path::new(rel)
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err("That folder is outside the project.".into());
        }
        let entries =
            std::fs::read_dir(&dir).map_err(|e| format!("Could not read the folder: {e}"))?;
        let mut out: Vec<DirEntry> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let kind = e.file_type().ok()?;
                let dir = if kind.is_symlink() {
                    e.path().is_dir()
                } else {
                    kind.is_dir()
                };
                (!(dir && TREE_SKIP.contains(&name.as_str()))).then_some(DirEntry { name, dir })
            })
            .take(5000)
            .collect();
        out.sort_by(|a, b| {
            b.dir
                .cmp(&a.dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    })
    .await
}

const READ_IMAGE_MAX: u64 = 8 * 1024 * 1024;
const READ_TEXT_MAX: u64 = 4_000_000;

/// Files handed to Parzi from the OS (double-click, Open With, single-instance
/// handoff, or macOS open events), drained once the window is ready.
#[derive(Default)]
pub(crate) struct PendingFiles(std::sync::Mutex<Vec<String>>);

impl PendingFiles {
    pub(crate) fn new(initial: Vec<String>) -> Self {
        Self(std::sync::Mutex::new(initial))
    }

    pub(crate) fn push(&self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let mut q = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        q.extend(paths);
    }

    pub(crate) fn take(&self) -> Vec<String> {
        let mut q = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut *q)
    }
}

#[tauri::command]
pub fn take_pending_files(state: State<'_, PendingFiles>) -> Vec<String> {
    state.take()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn is_windows_drive_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

fn file_uri_to_local(raw: &str) -> Option<String> {
    let rest = raw.get(5..)?.split(['?', '#']).next().unwrap_or("");
    let body = if let Some(after) = rest.strip_prefix("//") {
        if after.starts_with('/') || is_windows_drive_abs(after) {
            after
        } else {
            let stripped = after
                .strip_prefix("localhost/")
                .or_else(|| after.strip_prefix("LOCALHOST/"))?;
            return Some(format!("/{}", percent_decode(stripped)));
        }
    } else {
        rest
    };
    let mut decoded = percent_decode(body);
    if decoded.starts_with('/') && is_windows_drive_abs(&decoded[1..]) {
        decoded.remove(0);
    }
    if remote_or_device(&decoded) || decoded.trim().is_empty() {
        return None;
    }
    Some(decoded)
}

/// Extracts existing local file paths from OS/CLI launch arguments.
pub(crate) fn file_args(args: &[String], cwd: Option<&Path>) -> Vec<String> {
    let fallback_cwd = std::env::current_dir().ok();
    let base = cwd
        .filter(|p| !p.as_os_str().is_empty())
        .or(fallback_cwd.as_deref());
    let mut out = Vec::new();
    for raw in args {
        let trimmed = raw.trim().trim_matches('"');
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let candidate = if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("file:") {
            let Some(local) = file_uri_to_local(trimmed) else {
                continue;
            };
            local
        } else {
            if remote_or_device(trimmed) {
                continue;
            }
            trimmed.to_string()
        };
        let path = Path::new(&candidate);
        let full = if path.is_absolute() || is_windows_drive_abs(&candidate) {
            normalize_lexical(path)
        } else if let Some(dir) = base {
            normalize_lexical(&dir.join(path))
        } else {
            continue;
        };
        if full.is_file() {
            out.push(full.to_string_lossy().into_owned());
        }
    }
    out
}

fn push_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn pick_existing_file(candidate: &Path) -> Option<PathBuf> {
    let norm = normalize_lexical(candidate);
    if norm.is_file() {
        return Some(norm);
    }
    if norm.is_dir() {
        for index in ["README.md", "readme.md", "index.md", "INDEX.md"] {
            let p = norm.join(index);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let ext_is_md = norm
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
    if !ext_is_md {
        for suffix in [".md", ".markdown"] {
            let with_ext = push_suffix(&norm, suffix);
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    None
}

fn find_repo_root(start: &Path) -> Option<PathBuf> {
    const MARKERS: &[&str] = &[
        ".git",
        ".obsidian",
        "Cargo.toml",
        "package.json",
        "parzi.md",
    ];
    let mut cur = Some(start);
    for _ in 0..12 {
        let dir = cur?;
        if MARKERS.iter().any(|m| dir.join(m).exists()) {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn resolve_local_link_sync(
    target: &str,
    base_dir: &str,
    workspace_dir: &str,
) -> Result<Option<String>, String> {
    let target = target.trim();
    if target.is_empty() {
        return Ok(None);
    }
    if remote_or_device(target) {
        return Err("network and device paths are not opened".into());
    }
    let base = (!base_dir.trim().is_empty() && !remote_or_device(base_dir))
        .then(|| normalize_lexical(Path::new(base_dir.trim())));
    let workspace = (!workspace_dir.trim().is_empty() && !remote_or_device(workspace_dir))
        .then(|| normalize_lexical(Path::new(workspace_dir.trim())));
    let repo = base.as_deref().and_then(find_repo_root);

    if is_windows_drive_abs(target) {
        return Ok(pick_existing_file(Path::new(target)).map(|p| p.to_string_lossy().into_owned()));
    }

    if let Some(rel) = target.strip_prefix('/') {
        #[cfg(not(windows))]
        if let Some(found) = pick_existing_file(Path::new(target)) {
            return Ok(Some(found.to_string_lossy().into_owned()));
        }
        let rel = rel.trim_start_matches('/');
        if !rel.is_empty() {
            for root in [workspace.as_ref(), repo.as_ref(), base.as_ref()]
                .into_iter()
                .flatten()
            {
                if let Some(found) = pick_existing_file(&root.join(rel)) {
                    return Ok(Some(found.to_string_lossy().into_owned()));
                }
            }
        }
        return Ok(None);
    }

    let mut roots: Vec<&Path> = Vec::new();
    for cand in [base.as_deref(), workspace.as_deref(), repo.as_deref()]
        .into_iter()
        .flatten()
    {
        if !roots.contains(&cand) {
            roots.push(cand);
        }
    }
    for root in roots {
        if let Some(found) = pick_existing_file(&root.join(target)) {
            return Ok(Some(found.to_string_lossy().into_owned()));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn resolve_local_link(
    target: String,
    base_dir: String,
    workspace_dir: String,
) -> Result<Option<String>, String> {
    off_thread(move || resolve_local_link_sync(&target, &base_dir, &workspace_dir)).await
}

fn file_stamp_sync(path: &str) -> Result<Option<String>, String> {
    let p = resolve_path(path)?;
    let Ok(meta) = std::fs::metadata(&p) else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Ok(None);
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    Ok(Some(format!("{mtime}:{}", meta.len())))
}

#[tauri::command]
pub async fn file_stamp(path: String) -> Result<Option<String>, String> {
    off_thread(move || file_stamp_sync(&path)).await
}

#[tauri::command]
pub async fn read_text_file(path: String) -> Result<String, String> {
    off_thread(move || read_text(&resolve_path(&path)?)).await
}

/// A text file's contents, refusing what is too large or not text.
fn read_text(p: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", p.display()));
    }
    if meta.len() > READ_TEXT_MAX {
        return Err("That file is too large to open here".into());
    }
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    if bytes.len() >= 2 && bytes.len() % 2 == 0 {
        if bytes[0] == 0xFF && bytes[1] == 0xFE {
            let (pairs, _) = bytes[2..].as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().map(|&c| u16::from_le_bytes(c)).collect();
            return String::from_utf16(&units).map_err(|_| "That file isn't text".into());
        }
        if bytes[0] == 0xFE && bytes[1] == 0xFF {
            let (pairs, _) = bytes[2..].as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().map(|&c| u16::from_be_bytes(c)).collect();
            return String::from_utf16(&units).map_err(|_| "That file isn't text".into());
        }
    }
    if bytes.contains(&0) {
        return Err("That file isn't text".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "That file isn't text".to_string())?;
    if let Some(stripped) = text.strip_prefix('\u{FEFF}') {
        Ok(stripped.to_string())
    } else {
        Ok(text)
    }
}

#[tauri::command]
pub async fn read_image_data_url(path: String, cwd: String) -> Result<String, String> {
    let abs = if Path::new(&path).is_absolute() || remote_or_device(&path) {
        path
    } else if cwd.trim().is_empty() {
        return Err("no workspace folder for a relative image path".into());
    } else {
        format!(
            "{}/{}",
            cwd.trim().trim_end_matches(['/', '\\']),
            path.trim().trim_start_matches(['/', '\\'])
        )
    };
    off_thread(move || {
        let p = resolve_path(&abs)?;
        let meta = std::fs::metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !meta.is_file() {
            return Err(format!("{} is not a file", p.display()));
        }
        if meta.len() > READ_IMAGE_MAX {
            return Err(format!(
                "{} is {} KiB, over the {} KiB image limit",
                p.display(),
                meta.len() / 1024,
                READ_IMAGE_MAX / 1024
            ));
        }
        let img = parzi_core::context::encode_picture_file(&p)
            .ok_or_else(|| format!("{} is not a supported image", p.display()))?;
        Ok(img.data_url())
    })
    .await
}

#[tauri::command]
pub async fn tool_image(
    state: State<'_, AppState>,
    session: String,
    path: String,
) -> Result<String, String> {
    let orch = state.orch.clone();
    off_thread(move || {
        let fold = |s: &str| s.replace('\\', "/").to_lowercase();
        let want = fold(&path);
        let named = orch
            .store()
            .events(&session)
            .map_err(|e| e.to_string())?
            .iter()
            .any(|e| match e {
                parzi_core::store::Event::ToolResult { output, .. } => fold(output)
                    .replace("//", "/")
                    .contains(&want.replace("//", "/")),
                _ => false,
            });
        if !named {
            return Err("no tool in this session made that picture".into());
        }
        let p = resolve_path(&path)?;
        let meta = std::fs::metadata(&p).map_err(|e| format!("{path}: {e}"))?;
        if !meta.is_file() || meta.len() > READ_IMAGE_MAX {
            return Err(format!("{path} is not a picture Parzi can show"));
        }
        let img = parzi_core::context::encode_picture_file(&p)
            .ok_or_else(|| format!("{path} is not a supported image"))?;
        Ok(img.data_url())
    })
    .await
}

fn file_name_for(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        "file.txt".into()
    } else {
        clean.chars().take(120).collect()
    }
}

#[tauri::command]
pub async fn save_as(
    app: AppHandle,
    name: String,
    content: String,
    base64: Option<bool>,
) -> Result<Option<String>, String> {
    use base64::Engine as _;
    const SAVE_MAX: usize = 64 * 1024 * 1024;
    let bytes = if base64.unwrap_or(false) {
        base64::engine::general_purpose::STANDARD
            .decode(content.trim())
            .map_err(|_| "that file's data is damaged".to_string())?
    } else {
        content.into_bytes()
    };
    if bytes.len() > SAVE_MAX {
        return Err("that is too big to save from here (64 MB at most)".into());
    }
    let name = file_name_for(&name);
    let mut builder = app
        .dialog()
        .file()
        .set_title("Save as")
        .set_file_name(&name);
    if let Ok(dir) = tauri::Manager::path(&app).download_dir() {
        builder = builder.set_directory(dir);
    }
    if let Some(ext) = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) {
        if !ext.is_empty() && ext.len() <= 8 {
            builder = builder.add_filter(ext.to_ascii_uppercase(), &[ext.as_str()]);
        }
    }
    let (tx, rx) = oneshot::channel();
    builder.save_file(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx.await.map_err(|_| "the save dialog closed".to_string())? else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let target = path.clone();
    off_thread(move || {
        std::fs::write(&target, &bytes).map_err(|e| format!("couldn't save: {e}"))?;
        Ok(())
    })
    .await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn reveal_saved(path: String) -> Result<(), String> {
    off_thread(move || {
        let target = resolve_path(&path)?;
        launch(&reveal(&target, false))
    })
    .await
}

#[tauri::command]
pub async fn stage_image(name: String, base64_data: String) -> Result<String, String> {
    off_thread(move || stage_image_blocking(&name, &base64_data)).await
}

fn stage_image_blocking(name: &str, base64_data: &str) -> Result<String, String> {
    use base64::Engine as _;
    const STAGE_MAX: usize = 8 * 1024 * 1024;
    const KEEP: usize = 32;
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    ) {
        return Err(format!("{name} is not a supported image"));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_data.trim())
        .map_err(|_| "bad image data".to_string())?;
    if bytes.len() > STAGE_MAX {
        return Err("image is over the 8 MiB stage limit".into());
    }
    if parzi_core::context::encode_image(&format!("x.{ext}"), &bytes).is_none() {
        return Err(format!("{name} is not a supported image"));
    }
    let dir = parzi_core::paths::parzi_dir()
        .map_err(|e| e.to_string())?
        .join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
    if let Ok(mut files) = std::fs::read_dir(&dir).map(|rd| {
        rd.flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| {
                e.metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(|t| (t, e.path()))
            })
            .collect::<Vec<_>>()
    }) {
        files.sort_by_key(|(t, _)| *t);
        for (_, p) in files.iter().take(files.len().saturating_sub(KEEP)) {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn open_confirmed_url(url: String) -> Result<(), String> {
    parzi_core::urls::check_open_url(&url)?;
    off_thread(move || launch(&open_with_default(url.into()))).await
}

#[tauri::command]
pub async fn open_file_path(path: String) -> Result<(), String> {
    off_thread(move || {
        let target = resolve_path(&path)?;
        let meta = std::fs::metadata(&target)
            .map_err(|_| format!("path does not exist: {}", target.display()))?;
        let opener = if meta.is_dir() {
            reveal(&target, true)
        } else {
            open_with_default(target.into_os_string())
        };
        launch(&opener)
    })
    .await
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Opener {
    pub(crate) program: &'static str,
    pub(crate) args: Vec<OsString>,
    pub(crate) wait: bool,
}

#[cfg(windows)]
pub(crate) const OPEN: (&str, &[&str]) = ("rundll32", &["url.dll,FileProtocolHandler"]);
#[cfg(target_os = "macos")]
pub(crate) const OPEN: (&str, &[&str]) = ("open", &[]);
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const OPEN: (&str, &[&str]) = ("xdg-open", &[]);

pub(crate) fn open_with_default(target: OsString) -> Opener {
    Opener {
        program: OPEN.0,
        args: OPEN.1.iter().map(OsString::from).chain([target]).collect(),
        wait: true,
    }
}

#[cfg(windows)]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let args = if root {
        vec![full.into()]
    } else {
        vec!["/select,".into(), full.into()]
    };
    Opener {
        program: "explorer.exe",
        args,
        wait: false,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let args = if root {
        vec![full.into()]
    } else {
        vec!["-R".into(), full.into()]
    };
    Opener {
        program: "open",
        args,
        wait: true,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let dir = if root {
        full
    } else {
        full.parent().unwrap_or(full)
    };
    Opener {
        program: "xdg-open",
        args: vec![dir.into()],
        wait: true,
    }
}

pub(crate) fn launch(o: &Opener) -> Result<(), String> {
    let mut cmd = std::process::Command::new(o.program);
    cmd.args(&o.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
    }
    if !o.wait {
        return cmd
            .spawn()
            .map(drop)
            .map_err(|e| format!("couldn't start {}: {e}", o.program));
    }
    let status = cmd
        .status()
        .map_err(|e| format!("couldn't start {}: {e}", o.program))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} couldn't open it", o.program))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_normalize_floors_at_root() {
        let norm = |s: &str| normalize_lexical(Path::new(s));
        #[cfg(windows)]
        {
            assert_eq!(norm("C:\\proj\\a\\..\\b"), PathBuf::from("C:\\proj\\b"));
            assert_eq!(norm("C:\\..\\x"), PathBuf::from("C:\\x"));
        }
        assert_eq!(norm("/proj/a/../b"), PathBuf::from("/proj/b"));
        assert_eq!(norm("/../x"), PathBuf::from("/x"));
        assert_eq!(norm("/a/./b"), PathBuf::from("/a/b"));
    }

    #[test]
    fn resolve_path_accepts_any_non_empty_path() {
        assert!(resolve_path("").is_err());
        assert!(resolve_path("   ").is_err());
        #[cfg(windows)]
        assert_eq!(
            resolve_path("  D:\\Repos\\Parzi\\a\\..\\b.txt  ").unwrap(),
            PathBuf::from("D:\\Repos\\Parzi\\b.txt")
        );
        assert_eq!(
            resolve_path("/tmp/foo/../bar.md").unwrap(),
            PathBuf::from("/tmp/bar.md")
        );
    }

    #[test]
    fn remote_or_device_recognizes_unc_and_nt_paths() {
        for bad in [
            r"\\attacker\s\a.png",
            "//attacker/s/a.png",
            r"\/attacker\s",
            r"/\attacker\s",
            r"\\?\C:\x.png",
            r"\\?\UNC\attacker\s\a.png",
            r"\\.\PhysicalDrive0",
            r"\??\UNC\attacker\s\a.png",
            r"  \\attacker\s",
        ] {
            assert!(remote_or_device(bad), "{bad}");
        }
        assert!(!remote_or_device(r"C:\proj\a.png"));
        assert!(!remote_or_device("/home/me/a.png"));
        assert!(!remote_or_device("a/b.png"));
    }

    #[test]
    fn network_paths_are_never_opened_but_any_local_one_is() {
        for bad in [
            r"\\attacker\s\a.png",
            "//attacker/s/a.txt",
            r"\\?\UNC\attacker\s",
        ] {
            assert!(resolve_path(bad).is_err(), "{bad}");
        }
        assert!(resolve_path(r"C:\anywhere\a.txt").is_ok());
        assert!(resolve_path("/anywhere/a.txt").is_ok());
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("parzi-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_dir_reads_one_folder_folders_first_and_stays_inside() {
        let dir = temp_dir("tree");
        std::fs::create_dir_all(dir.join("src/lib")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(dir.join(".github")).unwrap();
        std::fs::write(dir.join("README.md"), "").unwrap();
        std::fs::write(dir.join("b.txt"), "").unwrap();
        std::fs::write(dir.join("src/main.ts"), "").unwrap();
        let root = dir.to_string_lossy().to_string();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let names = |rel: &str| {
            rt.block_on(list_dir(root.clone(), rel.into())).map(|v| {
                v.into_iter()
                    .map(|e| format!("{}{}", e.name, if e.dir { "/" } else { "" }))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            names("").unwrap(),
            [".github/", "src/", "b.txt", "README.md"]
        );
        assert_eq!(names("src").unwrap(), ["lib/", "main.ts"]);
        assert!(names("../").is_err() || names("..").is_err());
        assert!(names("src/../..").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_args_resolves_local_files_and_skips_flags_and_network() {
        let dir = temp_dir("args");
        let md = dir.join("note.md");
        std::fs::write(&md, "# Hi").unwrap();
        // file:///C:/… on Windows, file:///var/… on Unix, where the path
        // brings its own leading slash (four would make it a network path).
        let p = md.to_string_lossy().replace('\\', "/");
        let uri = format!("file://{}{p}", if p.starts_with('/') { "" } else { "/" });
        let args = vec![
            "--devtools".into(),
            "note.md".into(),
            uri,
            r"\\server\share\a.md".into(),
            "missing.md".into(),
        ];
        let got = file_args(&args, Some(&dir));
        let expected = normalize_lexical(&md).to_string_lossy().into_owned();
        assert_eq!(got, vec![expected.clone(), expected]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_link_handles_relative_workspace_root_extensionless_and_dirs() {
        let root = temp_dir("links");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("docs").join("sub")).unwrap();
        std::fs::create_dir_all(root.join("guides")).unwrap();
        let readme = root.join("README.md");
        let sibling = root.join("docs").join("sub").join("sibling.md");
        let guide = root.join("docs").join("guide.md");
        let v2 = root.join("docs").join("v2.0.md");
        let dir_readme = root.join("guides").join("README.md");
        for f in [&readme, &sibling, &guide, &v2, &dir_readme] {
            std::fs::write(f, "# Doc").unwrap();
        }
        let sub = root.join("docs").join("sub");
        let sub_s = sub.to_string_lossy();
        let root_s = root.to_string_lossy();

        // Sibling relative link
        assert_eq!(
            resolve_local_link_sync("./sibling.md", &sub_s, "").unwrap(),
            Some(normalize_lexical(&sibling).to_string_lossy().into_owned())
        );
        // Parent relative link
        assert_eq!(
            resolve_local_link_sync("../../README.md", &sub_s, "").unwrap(),
            Some(normalize_lexical(&readme).to_string_lossy().into_owned())
        );
        // Repo-root-relative without workspace_dir (discovered via .git)
        assert_eq!(
            resolve_local_link_sync("docs/guide.md", &sub_s, "").unwrap(),
            Some(normalize_lexical(&guide).to_string_lossy().into_owned())
        );
        // Leading-slash root-relative link
        assert_eq!(
            resolve_local_link_sync("/docs/guide.md", &sub_s, &root_s).unwrap(),
            Some(normalize_lexical(&guide).to_string_lossy().into_owned())
        );
        // Extensionless and dotted-name extensionless markdown links
        assert_eq!(
            resolve_local_link_sync("../guide", &sub_s, "").unwrap(),
            Some(normalize_lexical(&guide).to_string_lossy().into_owned())
        );
        assert_eq!(
            resolve_local_link_sync("../v2.0", &sub_s, "").unwrap(),
            Some(normalize_lexical(&v2).to_string_lossy().into_owned())
        );
        // Directory link -> README.md
        assert_eq!(
            resolve_local_link_sync("guides", &sub_s, &root_s).unwrap(),
            Some(
                normalize_lexical(&dir_readme)
                    .to_string_lossy()
                    .into_owned()
            )
        );
        // Network path refused
        assert!(resolve_local_link_sync(r"\\attacker\share\x.md", &sub_s, "").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_text_handles_utf8_and_utf16_boms() {
        let dir = temp_dir("bom");
        let u8p = dir.join("u8.md");
        std::fs::write(&u8p, "\u{FEFF}# Hello").unwrap();
        assert_eq!(read_text(&u8p).unwrap(), "# Hello");

        let u16p = dir.join("u16.md");
        let mut bytes = vec![0xFFu8, 0xFE];
        for u in "# World".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&u16p, bytes).unwrap();
        assert_eq!(read_text(&u16p).unwrap(), "# World");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_stamp_tracks_changes_and_rejects_network_paths() {
        let dir = temp_dir("stamp");
        let p = dir.join("doc.md");
        let ps = p.to_string_lossy().into_owned();
        assert_eq!(file_stamp_sync(&ps).unwrap(), None);
        std::fs::write(&p, "# v1").unwrap();
        let s1 = file_stamp_sync(&ps).unwrap();
        assert!(s1.is_some());
        std::fs::write(&p, "# v2 with more text").unwrap();
        let s2 = file_stamp_sync(&ps).unwrap();
        assert_ne!(s1, s2);
        assert!(file_stamp_sync(r"\\attacker\share\doc.md").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
