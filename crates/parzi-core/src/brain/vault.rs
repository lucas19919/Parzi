//! The vault: notes on disk, projects, search and the context a session gets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{atomic_write, ParziError, Result};
use crate::paths;

use super::context::assemble;
use super::location::{confined, deepest, is_md, note_path};
use super::note::{
    fields_raw, front_blocks, front_fields, list_line, load, read_head, read_whole, rewrite_raw,
    too_big, walk, yaml_quote, Block, Note, Resolver,
};
use super::project::{check_slug, folders_of, project_slug, projects_of};
use super::search::{score, snippet};
use super::{
    conflict_original, BrainContext, NoteMeta, Project, SearchHit, Vault, EVERYWHERE, MAX_BYTES,
    MAX_HITS,
};

impl Vault {
    pub fn open() -> Result<Self> {
        Ok(Self::at(paths::brain_dir()?))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            device: None,
        }
    }

    pub fn at_device(root: impl Into<PathBuf>, device: &str) -> Self {
        Self {
            root: root.into(),
            device: Some(device.to_string()),
        }
    }

    fn device(&self) -> String {
        self.device.clone().unwrap_or_else(crate::device::id)
    }

    pub fn claim_plain_folders(&self) -> usize {
        let key = format!("folder@{}", self.device());
        let mut changed = 0;
        for (rel, full) in walk(&self.root) {
            let Ok(raw) = read_head(&full, MAX_BYTES + 1) else {
                continue;
            };
            if raw.len() as u64 > MAX_BYTES {
                continue;
            }
            let f = fields_raw(&front_blocks(&raw));
            let Some(plain) = f.folders.get("").filter(|_| f.folders.len() == 1) else {
                continue;
            };
            let edits = [
                ("folder", None),
                (key.as_str(), Some(format!("{key}: {}", yaml_quote(plain)))),
            ];
            if let Ok(text) = rewrite_raw(&raw, &edits) {
                if atomic_write(&full, &text).is_ok() {
                    changed += 1;
                } else {
                    tracing::warn!("could not claim the folder of {rel}");
                }
            }
        }
        changed
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub(super) fn list(&self) -> Vec<NoteMeta> {
        self.scan().into_iter().map(|n| n.meta).collect()
    }

    #[must_use]
    pub(crate) fn projects(&self) -> Vec<Project> {
        projects_of(&self.scan())
    }

    #[must_use]
    pub fn catalog(&self) -> (Vec<NoteMeta>, Vec<Project>) {
        let notes = self.scan();
        let projects = projects_of(&notes);
        (notes.into_iter().map(|n| n.meta).collect(), projects)
    }

    pub fn read(&self, path: &str) -> Result<String> {
        let full = self.locate(path)?.1;
        Ok(String::from_utf8_lossy(&read_whole(&full, path)?).into_owned())
    }

    pub fn resolve(&self, path: &str) -> Result<PathBuf> {
        if path.trim().is_empty() {
            return Ok(self.root.clone());
        }
        let (rel, _) = self.locate(path)?;
        Ok(rel.split('/').fold(self.root.clone(), |p, s| p.join(s)))
    }

    pub fn write(&self, path: &str, content: &str) -> Result<NoteMeta> {
        let (rel, full) = self.locate(path)?;
        if content.len() as u64 > MAX_BYTES {
            return Err(too_big(path));
        }
        atomic_write(&full, content.as_bytes())?;
        self.meta(rel, &full)
    }

    pub(super) fn delete(&self, path: &str) -> Result<()> {
        Ok(std::fs::remove_file(self.locate(path)?.1)?)
    }

    #[must_use]
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let mut terms: Vec<String> = vec![];
        for t in query.split_whitespace().map(str::to_lowercase) {
            if !terms.contains(&t) {
                terms.push(t);
            }
        }
        if terms.is_empty() {
            return vec![];
        }
        let mut found = vec![];
        for n in self.scan() {
            if n.meta.conflict_of.is_some() {
                continue;
            }
            let Some((titled, hits, at)) = score(&n.meta.title, &n.body, &terms) else {
                continue;
            };
            let hit = SearchHit {
                snippet: snippet(&n.body, at.unwrap_or(0)),
                path: n.meta.path,
                title: n.meta.title,
            };
            found.push((titled, hits, hit));
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        found.into_iter().take(MAX_HITS).map(|f| f.2).collect()
    }

    pub(super) fn project_upsert(
        &self,
        slug: Option<&str>,
        title: &str,
        folder: &str,
    ) -> Result<Project> {
        let folder = folder.trim();
        if folder.is_empty() {
            return Err(ParziError::Validation("a project needs a folder".into()));
        }
        let slug = match slug.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => check_slug(s)?.to_string(),
            None => self.fresh_slug(title),
        };
        let title = match title.trim() {
            "" => slug.clone(),
            t => t.to_string(),
        };
        let (rel, full) = self.locate(&format!("projects/{slug}.md"))?;
        let raw = match read_whole(&full, &rel) {
            Ok(raw) => raw,
            Err(ParziError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e),
        };
        let key = format!("folder@{}", self.device());
        let text = rewrite_raw(
            &raw,
            &[
                ("title", Some(format!("title: {}", yaml_quote(&title)))),
                ("folder", None),
                (key.as_str(), Some(format!("{key}: {}", yaml_quote(folder)))),
            ],
        )?;
        atomic_write(&full, &text)?;
        self.projects()
            .into_iter()
            .find(|p| p.note.eq_ignore_ascii_case(&rel))
            .ok_or_else(|| ParziError::Store(format!("project note `{rel}` did not read back")))
    }

    pub(super) fn map(&self, note_path: &str, slug: &str, on: bool) -> Result<NoteMeta> {
        let slug = slug.trim();
        if slug.is_empty() {
            return Err(ParziError::Validation("project slug is empty".into()));
        }
        let (rel, full) = self.locate(note_path)?;
        let raw = read_whole(&full, &rel)?;
        let found = front_blocks(&raw);
        let current = found.iter().find(|b| b.key.as_deref() == Some("projects"));
        let block_style = current.is_some_and(Block::is_block_list);
        let mut items = current.map(Block::list).unwrap_or_default();
        if items.iter().any(|p| p.eq_ignore_ascii_case(slug)) != on {
            if on {
                items.push(slug.to_string());
            } else {
                items.retain(|p| !p.eq_ignore_ascii_case(slug));
            }
            let text = rewrite_raw(
                &raw,
                &[("projects", list_line("projects", &items, block_style))],
            )?;
            atomic_write(&full, &text)?;
        }
        self.meta(rel, &full)
    }

    pub(super) fn set_pinned(&self, path: &str, on: bool) -> Result<NoteMeta> {
        self.set_flag(path, "pinned", on)
    }

    fn set_archived(&self, path: &str, on: bool) -> Result<NoteMeta> {
        self.set_flag(path, "archived", on)
    }

    fn set_flag(&self, path: &str, key: &str, on: bool) -> Result<NoteMeta> {
        let (rel, full) = self.locate(path)?;
        let raw = read_whole(&full, &rel)?;
        let found = front_blocks(&raw);
        let block = found.iter().rfind(|b| b.key.as_deref() == Some(key));
        let set = block
            .and_then(Block::scalar)
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        if on != set || (!on && block.is_some()) {
            let text = rewrite_raw(&raw, &[(key, on.then(|| format!("{key}: true")))])?;
            atomic_write(&full, &text)?;
        }
        self.meta(rel, &full)
    }

    fn project_note(&self, slug: &str) -> Result<(String, PathBuf)> {
        let slug = check_slug(slug.trim())?;
        let (rel, full) = self.locate(&format!("projects/{slug}.md"))?;
        let homed = std::fs::symlink_metadata(&full)
            .is_ok_and(|m| m.is_file())
            .then(|| front_fields(&full, &self.device()))
            .flatten()
            .is_some_and(|f| !f.folders.is_empty());
        if !homed {
            return Err(ParziError::Validation(format!("no project `{slug}`")));
        }
        Ok((rel, full))
    }

    pub(super) fn project_archive(&self, slug: &str, on: bool) -> Result<Project> {
        let (rel, _) = self.project_note(slug)?;
        let slug = slug.trim();
        let meta = self.set_archived(&rel, on)?;
        if !on {
            return self
                .projects()
                .into_iter()
                .find(|p| p.note.eq_ignore_ascii_case(&meta.path))
                .ok_or_else(|| {
                    ParziError::Validation(format!(
                        "unarchived `{rel}` but it is not a project (missing folder?)"
                    ))
                });
        }
        Ok(Project {
            slug: slug.to_string(),
            title: meta.title.clone(),
            folder: meta.folder.clone().unwrap_or_default(),
            folders: folders_of(&meta),
            color: meta.color.clone(),
            icon: meta.icon.clone(),
            note: meta.path.clone(),
            notes: vec![],
        })
    }

    /// Sets a project's folders on this device: the first is `folder@`, the
    /// rest `folders@`. A project keeps at least one.
    pub(super) fn project_set_folders(&self, slug: &str, folders: &[String]) -> Result<Project> {
        let mut list: Vec<String> = vec![];
        for f in folders.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
            if !list.iter().any(|o| o.eq_ignore_ascii_case(f)) {
                list.push(f.to_string());
            }
        }
        let Some(first) = list.first().cloned() else {
            return Err(ParziError::Validation("a project needs a folder".into()));
        };
        let (rel, full) = self.project_note(slug)?;
        let raw = read_whole(&full, &rel)?;
        let device = self.device();
        let one = format!("folder@{device}");
        let more = format!("folders@{device}");
        let text = rewrite_raw(
            &raw,
            &[
                ("folder", None),
                (one.as_str(), Some(format!("{one}: {}", yaml_quote(&first)))),
                (more.as_str(), list_line(&more, &list[1..], true)),
            ],
        )?;
        atomic_write(&full, &text)?;
        self.projects()
            .into_iter()
            .find(|p| p.note.eq_ignore_ascii_case(&rel))
            .ok_or_else(|| ParziError::Store(format!("project note `{rel}` did not read back")))
    }

    /// A project's icon: its colour (a palette name) and its characters (a
    /// letter or two, or an emoji); None puts back the default.
    pub(super) fn project_look(
        &self,
        slug: &str,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> Result<Project> {
        let clean = |v: Option<&str>, most: usize| {
            v.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| v.chars().take(most).collect::<String>())
        };
        let color = clean(color, 24);
        if color
            .as_deref()
            .is_some_and(|c| !c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-'))
        {
            return Err(ParziError::Validation(
                "a project colour is a palette name".into(),
            ));
        }
        let icon = clean(icon, 2);
        let (rel, full) = self.project_note(slug)?;
        let raw = read_whole(&full, &rel)?;
        let text = rewrite_raw(
            &raw,
            &[
                ("color", color.map(|c| format!("color: {}", yaml_quote(&c)))),
                ("icon", icon.map(|i| format!("icon: {}", yaml_quote(&i)))),
            ],
        )?;
        atomic_write(&full, &text)?;
        self.projects()
            .into_iter()
            .find(|p| p.note.eq_ignore_ascii_case(&rel))
            .ok_or_else(|| ParziError::Store(format!("project note `{rel}` did not read back")))
    }

    pub(super) fn project_delete(&self, slug: &str) -> Result<String> {
        let (rel, full) = self.project_note(slug)?;
        std::fs::remove_file(&full)?;
        Ok(rel)
    }

    pub(super) fn project_at(&self, cwd: &str) -> Option<String> {
        let homes = self.project_folders();
        let at = deepest(cwd, homes.iter().map(|(s, f)| (s.as_str(), f.as_str())))?;
        homes.into_iter().nth(at).map(|(slug, _)| slug)
    }

    fn project_folders(&self) -> Vec<(String, String)> {
        let device = self.device();
        let mut out = vec![];
        let Ok(top) = std::fs::read_dir(&self.root) else {
            return out;
        };
        for dir in top.flatten() {
            let name = dir.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("projects") || !dir.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(dir.path()) else {
                continue;
            };
            for e in entries.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if file.starts_with('.')
                    || !is_md(&file)
                    || !e.file_type().is_ok_and(|t| t.is_file())
                {
                    continue;
                }
                let rel = format!("{name}/{file}");
                let Some(slug) = project_slug(&rel) else {
                    continue;
                };
                if conflict_original(&rel).is_some_and(|o| self.root.join(o).is_file()) {
                    continue;
                }
                let Some(f) = front_fields(&e.path(), &device).filter(|f| !f.archived) else {
                    continue;
                };
                for folder in f.folder.iter().chain(&f.more_here) {
                    if !folder.trim().is_empty() {
                        out.push((slug.to_string(), folder.trim().to_string()));
                    }
                }
            }
        }
        out
    }

    #[must_use]
    pub(super) fn context(&self, cwd: &Path, named: Option<&str>) -> Option<BrainContext> {
        if !self.root.is_dir() {
            return None;
        }
        let notes = self.scan();
        let all = projects_of(&notes);
        let at = named
            .and_then(|slug| all.iter().position(|p| p.slug == slug))
            .or_else(|| {
                let each: Vec<(usize, &str, &str)> = all
                    .iter()
                    .enumerate()
                    .flat_map(|(i, p)| {
                        p.folders
                            .iter()
                            .map(move |f| (i, p.slug.as_str(), f.as_str()))
                    })
                    .collect();
                let hit = deepest(
                    &cwd.to_string_lossy(),
                    each.iter().map(|(_, s, f)| (*s, *f)),
                )?;
                Some(each[hit].0)
            });
        let project = at.and_then(|at| all.into_iter().nth(at));
        assemble(&notes, project)
    }

    #[must_use]
    pub fn overflow(&self) -> BTreeMap<String, Vec<String>> {
        let notes = self.scan();
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let places = projects_of(&notes)
            .into_iter()
            .map(|p| (p.slug.clone(), Some(p)))
            .chain([(EVERYWHERE.to_string(), None)]);
        for (slug, project) in places {
            for path in assemble(&notes, project)
                .map(|c| c.overflow)
                .unwrap_or_default()
            {
                out.entry(path).or_default().push(slug.clone());
            }
        }
        out
    }

    pub fn resolve_conflict(&self, copy: &str, keep_copy: bool) -> Result<String> {
        let (rel, full) = self.locate(copy)?;
        let original = conflict_original(&rel).ok_or_else(|| {
            ParziError::Validation(format!("`{rel}` is not a sync conflict copy"))
        })?;
        let (_, home) = self.locate(&original)?;
        if keep_copy {
            atomic_write(&home, &read_whole(&full, &rel)?)?;
        } else if !home.is_file() {
            return Err(ParziError::Validation(format!(
                "`{original}` is gone; keep the copy instead"
            )));
        }
        std::fs::remove_file(&full)?;
        Ok(original)
    }

    fn locate(&self, path: &str) -> Result<(String, PathBuf)> {
        let rel = note_path(path)?;
        let full = self.root.join(&rel);
        if !confined(&self.root, &full) {
            return Err(ParziError::Validation(format!(
                "note path `{path}` leaves the vault"
            )));
        }
        Ok((rel, full))
    }

    fn meta(&self, rel: String, full: &Path) -> Result<NoteMeta> {
        let resolver = Resolver::new(&walk(&self.root));
        Ok(load(rel, full, &resolver, &self.device())?.meta)
    }

    fn scan(&self) -> Vec<Note> {
        let device = self.device();
        let files = walk(&self.root);
        let resolver = Resolver::new(&files);
        files
            .into_iter()
            .filter_map(|(rel, full)| load(rel, &full, &resolver, &device).ok())
            .collect()
    }

    fn fresh_slug(&self, title: &str) -> String {
        let mut base = String::new();
        for c in title.to_lowercase().chars() {
            if c.is_ascii_alphanumeric() {
                base.push(c);
            } else if !base.is_empty() && !base.ends_with('-') {
                base.push('-');
            }
        }
        let base = match base.trim_end_matches('-') {
            "" => "project".to_string(),
            b => b.to_string(),
        };
        let taken = |s: &str| {
            s.eq_ignore_ascii_case(EVERYWHERE)
                || self.root.join("projects").join(format!("{s}.md")).exists()
        };
        let mut slug = base.clone();
        let mut n = 1;
        while taken(&slug) {
            n += 1;
            slug = format!("{base}-{n}");
        }
        slug
    }
}
