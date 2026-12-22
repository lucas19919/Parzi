use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;

mod context;
mod location;
mod note;
mod project;
mod search;
mod vault;

use location::{is_md, normalize, strip_md, within};
pub use note::{yaml_quote, yaml_unquote};

const CONTEXT_CAP: usize = 12_000;
pub const EVERYWHERE: &str = "all";
const MAX_NOTES: usize = 5_000;
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_HITS: usize = 20;
const MAX_LISTED: usize = 50;
const SUMMARY_MAX: usize = 140;
const TITLE_MAX: usize = 120;
const CONTEXT_HEAD: &str = "# The user's notes (Parzi brain)\nPinned notes are included in full. \
On-demand notes are listed with a one-line summary; read one with brain_read when the task needs it.";
const ON_DEMAND: &str = "\n\n## On demand";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMeta {
    pub path: String,
    pub title: String,
    pub projects: Vec<String>,
    pub tags: Vec<String>,
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub folders: std::collections::BTreeMap<String, String>,
    /// A project's folders on this device after `folder` (`folders@<device>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_folders: Vec<String>,
    /// A project's colour, a palette name (`blue`), for its icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A project's icon: a letter or two, or an emoji, instead of its initial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub source: Option<String>,
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    pub links: Vec<String>,
    pub modified: i64,
    pub bytes: u64,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_of: Option<String>,
}

impl NoteMeta {
    #[must_use]
    pub fn everywhere(&self) -> bool {
        self.projects
            .iter()
            .any(|p| p.eq_ignore_ascii_case(EVERYWHERE))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub slug: String,
    pub title: String,
    /// The first of `folders`: where a new session in the project starts.
    pub folder: String,
    /// Every folder of the project on this device; a session in any of them is in it.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Its icon's colour (a palette name) and characters, when chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub note: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrainContext {
    pub project: Option<Project>,
    pub text: String,
    pub attached: Vec<String>,
    pub listed: Vec<String>,
    #[serde(default)]
    pub overflow: Vec<String>,
    pub chars: usize,
    pub tokens: usize,
}

pub fn list() -> Result<Vec<NoteMeta>> {
    Ok(Vault::open()?.list())
}

pub fn read(path: &str) -> Result<String> {
    Vault::open()?.read(path)
}

pub fn write(path: &str, content: &str) -> Result<NoteMeta> {
    Vault::open()?.write(path, content)
}

pub fn delete(path: &str) -> Result<()> {
    Vault::open()?.delete(path)
}

pub fn projects() -> Result<Vec<Project>> {
    Ok(Vault::open()?.projects())
}

#[must_use]
pub fn project_for_folder(cwd: &str) -> Option<String> {
    Vault::open().ok()?.project_at(cwd)
}

pub fn project_upsert(slug: Option<&str>, title: &str, folder: &str) -> Result<Project> {
    Vault::open()?.project_upsert(slug, title, folder)
}

pub fn map(note_path: &str, slug: &str, on: bool) -> Result<NoteMeta> {
    Vault::open()?.map(note_path, slug, on)
}

pub fn pin(path: &str, on: bool) -> Result<NoteMeta> {
    Vault::open()?.set_pinned(path, on)
}

#[must_use]
pub fn projects_root() -> PathBuf {
    if let Some(root) = std::env::var_os("PARZI_PROJECTS").filter(|r| !r.is_empty()) {
        return PathBuf::from(root);
    }
    let folders = Vault::open()
        .map(|v| {
            v.catalog()
                .1
                .into_iter()
                .map(|p| p.folder)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let own = crate::paths::parzi_dir().ok();
    root_of(&folders, own.as_deref()).unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Projects")
    })
}

fn root_of(folders: &[String], own: Option<&Path>) -> Option<PathBuf> {
    let mut counts: Vec<(PathBuf, usize)> = vec![];
    for f in folders.iter().filter(|f| !f.trim().is_empty()) {
        let p = Path::new(f.trim());
        if !p.is_absolute() || own.is_some_and(|o| inside(o, p)) {
            continue;
        }
        let Some(parent) = p.parent().filter(|q| q.parent().is_some()) else {
            continue;
        };
        match counts.iter_mut().find(|(q, _)| q == parent) {
            Some((_, n)) => *n += 1,
            None => counts.push((parent.to_path_buf(), 1)),
        }
    }
    let best = counts.iter().map(|(_, n)| *n).max()?;
    counts.into_iter().find(|(_, n)| *n == best).map(|(p, _)| p)
}

pub fn archive_project(slug: &str, on: bool) -> Result<Project> {
    Vault::open()?.project_archive(slug, on)
}

pub fn delete_project(slug: &str) -> Result<String> {
    Vault::open()?.project_delete(slug)
}

pub fn set_project_folders(slug: &str, folders: &[String]) -> Result<Project> {
    Vault::open()?.project_set_folders(slug, folders)
}

pub fn set_project_look(slug: &str, color: Option<&str>, icon: Option<&str>) -> Result<Project> {
    Vault::open()?.project_look(slug, color, icon)
}

#[must_use]
pub fn context_for(cwd: &Path) -> Option<BrainContext> {
    Vault::open().ok()?.context(cwd, None)
}

/// The notes for a session: its own project when it names one that exists,
/// else the project whose folder holds `cwd`.
pub fn context_for_session(cwd: &Path, project: Option<&str>) -> Option<BrainContext> {
    Vault::open().ok()?.context(cwd, project)
}

pub fn overflow() -> Result<BTreeMap<String, Vec<String>>> {
    Ok(Vault::open()?.overflow())
}

pub fn resolve_conflict(copy: &str, keep_copy: bool) -> Result<String> {
    Vault::open()?.resolve_conflict(copy, keep_copy)
}

#[must_use]
pub fn conflict_original(path: &str) -> Option<String> {
    let (base, device) = strip_md(path).rsplit_once(".conflict-")?;
    let name = base.rsplit('/').next().unwrap_or(base);
    if name.is_empty() || !crate::device::valid_id(device) {
        return None;
    }
    Some(if is_md(name) {
        base.to_string()
    } else {
        format!("{base}.md")
    })
}

#[must_use]
pub fn inside(folder: &Path, path: &Path) -> bool {
    within(&normalize(path), &normalize(folder))
}

pub struct Vault {
    root: PathBuf,
    device: Option<String>,
}

#[cfg(test)]
mod tests;
