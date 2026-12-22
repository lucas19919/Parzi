//! Projects from their notes, and project slugs.

use crate::error::{ParziError, Result};

use super::location::strip_md;
use super::note::Note;
use super::{NoteMeta, Project, EVERYWHERE};

pub(super) fn projects_of(notes: &[Note]) -> Vec<Project> {
    notes
        .iter()
        .filter_map(|home| {
            let slug = project_slug(&home.meta.path)?;
            if home.meta.archived || home.meta.conflict_of.is_some() {
                return None;
            }
            if home.meta.folders.is_empty() {
                return None;
            }
            let folder = home.meta.folder.as_deref().map_or("", str::trim);
            let filed = format!("projects/{slug}/");
            let notes = notes
                .iter()
                .filter(|n| {
                    n.meta.path != home.meta.path
                        && (n.meta.projects.iter().any(|p| p.eq_ignore_ascii_case(slug))
                            || n.meta.links.contains(&home.meta.path)
                            || note_in_project_folder(&n.meta.path, &filed))
                })
                .map(|n| n.meta.path.clone())
                .collect();
            Some(Project {
                slug: slug.to_string(),
                title: home.meta.title.clone(),
                folder: folder.to_string(),
                folders: folders_of(&home.meta),
                color: home.meta.color.clone(),
                icon: home.meta.icon.clone(),
                note: home.meta.path.clone(),
                notes,
            })
        })
        .collect()
}

/// A project note's folders on this device: its first, then the rest, each once.
pub(super) fn folders_of(meta: &NoteMeta) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for f in meta.folder.iter().chain(&meta.more_folders) {
        let f = f.trim();
        if !f.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(f)) {
            out.push(f.to_string());
        }
    }
    out
}

pub(super) fn note_in_project_folder(path: &str, prefix: &str) -> bool {
    path.get(..prefix.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(prefix))
        && path.len() > prefix.len()
        && !path[prefix.len()..].contains('/')
}

pub(super) fn check_slug(slug: &str) -> Result<&str> {
    if slug.is_empty() {
        return Err(ParziError::Validation("project slug is empty".into()));
    }
    if slug.contains(['/', '\\']) {
        return Err(ParziError::Validation(format!(
            "project slug `{slug}` must be a plain name"
        )));
    }
    if slug.eq_ignore_ascii_case(EVERYWHERE) {
        return Err(ParziError::Validation(format!(
            "project slug `{slug}` is reserved for notes that apply to every session"
        )));
    }
    Ok(slug)
}

pub(super) fn project_slug(path: &str) -> Option<&str> {
    let (dir, name) = path.split_once('/')?;
    let slug = strip_md(name);
    (dir.eq_ignore_ascii_case("projects")
        && !name.contains('/')
        && !slug.eq_ignore_ascii_case(EVERYWHERE))
    .then_some(slug)
}
