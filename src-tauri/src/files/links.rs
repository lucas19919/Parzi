use std::path::{Path, PathBuf};

use super::{normalize_lexical, remote_or_device};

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

pub(super) fn resolve_local_link_sync(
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
