//! Note paths in the vault and project folders on disk.

use std::path::{Path, PathBuf};

use crate::error::{ParziError, Result};

pub(super) fn note_path(path: &str) -> Result<String> {
    let bad = |why: &str| -> Result<String> {
        Err(ParziError::Validation(format!("note path `{path}` {why}")))
    };
    let p = path.trim().replace('\\', "/");
    if p.starts_with('/') || p.contains(':') || Path::new(path.trim()).is_absolute() {
        return bad("must be relative to the vault");
    }
    let mut parts = vec![];
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => return bad("must stay inside the vault"),
            s if s.starts_with('.') => return bad("must not touch hidden folders"),
            s => parts.push(s),
        }
    }
    match parts.last() {
        Some(name) if is_md(name) => Ok(parts.join("/")),
        _ => bad("must name a .md note"),
    }
}

pub(super) fn confined(root: &Path, full: &Path) -> bool {
    let Ok(base) = std::fs::canonicalize(root) else {
        return std::fs::symlink_metadata(root)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && full.starts_with(root);
    };
    full.ancestors()
        .find_map(|a| std::fs::canonicalize(a).ok())
        .is_some_and(|real| real.starts_with(&base))
}

fn expand(folder: &str) -> PathBuf {
    match folder
        .strip_prefix("~/")
        .or_else(|| folder.strip_prefix("~\\"))
        .or_else(|| (folder == "~").then_some(""))
        .zip(dirs::home_dir())
    {
        Some(("", home)) => home,
        Some((rest, home)) => home.join(rest),
        None => PathBuf::from(folder),
    }
}

pub(super) fn deepest<'a>(
    cwd: &str,
    projects: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<usize> {
    let cwd = cwd.trim();
    if cwd.is_empty() {
        return None;
    }
    let here = normalize(&expand(cwd));
    projects
        .into_iter()
        .enumerate()
        .filter_map(|(i, (slug, folder))| {
            let folder = folder.trim();
            if folder.is_empty() {
                return None;
            }
            let folder = normalize(&expand(folder));
            within(&here, &folder).then_some((i, folder.len(), slug))
        })
        .min_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(b.2)))
        .map(|(i, _, _)| i)
}

pub(super) fn normalize(p: &Path) -> String {
    let real = if crate::paths::is_network_path(&p.to_string_lossy()) {
        p.to_path_buf()
    } else {
        std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
    };
    let s = real.to_string_lossy().replace('\\', "/");
    let s = match s.strip_prefix("//?/") {
        Some(r) => r
            .strip_prefix("UNC/")
            .map_or_else(|| r.to_string(), |u| format!("//{u}")),
        None => s.clone(),
    };
    let s = s.trim_end_matches('/');
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

pub(super) fn within(path: &str, folder: &str) -> bool {
    !folder.is_empty()
        && (path == folder
            || path
                .strip_prefix(folder)
                .is_some_and(|r| r.starts_with('/')))
}

pub(super) fn strip_md(s: &str) -> &str {
    s.len()
        .checked_sub(3)
        .filter(|&i| s.get(i..).is_some_and(|t| t.eq_ignore_ascii_case(".md")))
        .map_or(s, |i| &s[..i])
}

pub(super) fn is_md(name: &str) -> bool {
    name.len() > 3 && strip_md(name).len() < name.len()
}

pub(super) fn stem(path: &str) -> &str {
    strip_md(path.rsplit('/').next().unwrap_or(path))
}
