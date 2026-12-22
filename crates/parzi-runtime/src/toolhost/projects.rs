//! project.create, project.switch, project.archive and project.delete.

use std::path::{Path, PathBuf};

use parzi_core::brain;
use serde_json::Value;

use super::paths::land;
use super::ToolHost;
use crate::tools::{bool_arg, ApprovalMode};

impl ToolHost {
    fn project_folder(&self, raw: &str) -> Option<PathBuf> {
        use std::path::Component;
        let p = match raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
            Some(rest) => std::env::home_dir()?.join(rest),
            None if raw == "~" => std::env::home_dir()?,
            None => PathBuf::from(raw),
        };
        let p = if p.is_absolute() {
            p
        } else {
            parzi_core::brain::projects_root().join(p)
        };
        let mut out = PathBuf::new();
        for c in p.components() {
            match c {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !out.pop() {
                        return None;
                    }
                }
                c => out.push(c),
            }
        }
        out.is_absolute().then_some(out)
    }

    fn known_folder(&self, folder: &Path) -> bool {
        let Some(real) = land(folder) else {
            return false;
        };
        let root = parzi_core::brain::projects_root();
        let _ = std::fs::create_dir_all(&root);
        let mut homes = vec![PathBuf::from(self.p.tools.cwd.trim()), root];
        if let Ok(v) = brain::Vault::open() {
            homes.extend(v.catalog().1.into_iter().map(|p| PathBuf::from(p.folder)));
        }
        homes
            .iter()
            .filter(|h| h.is_absolute())
            .filter_map(|h| std::fs::canonicalize(h).ok())
            .any(|h| real.starts_with(h))
    }

    pub(super) async fn execute_project(
        &self,
        id: &str,
        name: &str,
        args: &Value,
    ) -> (bool, String) {
        if name == "project.switch" {
            return self.switch_project(id, name, args).await;
        }
        if name == "project.archive" {
            let slug = args
                .get("slug")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if slug.is_empty() {
                return (false, "project.archive needs a `slug`".into());
            }
            let on = bool_arg(args, "archived").unwrap_or(true);
            return match parzi_core::brain::archive_project(slug, on) {
                Ok(_) if on => (true, format!("project {slug} archived")),
                Ok(_) => (true, format!("project {slug} unarchived")),
                Err(e) => (false, e.to_string()),
            };
        }
        if name == "project.delete" {
            let slug = args
                .get("slug")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if slug.is_empty() {
                return (false, "project.delete needs a `slug`".into());
            }
            return match parzi_core::brain::delete_project(slug) {
                Ok(note) => (
                    true,
                    format!("project {slug} deleted (removed {note}; folder on disk kept)"),
                ),
                Err(e) => (false, e.to_string()),
            };
        }
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let folder = args
            .get("folder")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if title.is_empty() || folder.is_empty() {
            return (
                false,
                "project.create needs a `title` and a `folder`".into(),
            );
        }
        let Some(path) = self.project_folder(folder) else {
            return (
                false,
                format!("`{folder}` is not a folder path Parzi can use"),
            );
        };
        if !self.p.full && !self.known_folder(&path) {
            let mut card = args.clone();
            if let Value::Object(o) = &mut card {
                o.insert("folder".into(), Value::String(path.display().to_string()));
                o.insert(
                    "title".into(),
                    Value::String(format!(
                        "{title}: new folder {} outside this session's folder",
                        path.display()
                    )),
                );
            }
            if let Err(why) = self.ask(id, name, &card).await {
                let (_, text) = self.refused(name, why);
                return (
                    false,
                    format!(
                        "{text} ({} is outside this session's folder.)",
                        path.display()
                    ),
                );
            }
        }
        let folder = path.display().to_string();
        let folder = folder.as_str();
        if let Err(e) = std::fs::create_dir_all(folder) {
            return (false, format!("cannot create {folder}: {e}"));
        }
        let project = match parzi_core::brain::project_upsert(None, title, folder) {
            Ok(p) => p,
            Err(e) => {
                return (
                    false,
                    format!("project registered, folder ready, but mapping failed: {e}"),
                )
            }
        };
        let moved = self
            .p
            .store
            .set_cwd(&self.p.session_id, folder)
            .and_then(|()| self.p.store.set_project(&self.p.session_id, &project.slug));
        if let Err(e) = moved {
            return (
                false,
                format!(
                    "project {} ready at {folder}, but this session could not move there: {e}",
                    project.slug
                ),
            );
        }
        self.moved(folder);
        (
            true,
            format!(
                "project {} ready at {folder}; shell commands run there from now on",
                project.slug
            ),
        )
    }

    async fn switch_project(&self, id: &str, name: &str, args: &Value) -> (bool, String) {
        let wanted = args
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if wanted.is_empty() {
            return (false, "project.switch needs a `slug`".into());
        }
        let projects = parzi_core::brain::projects().unwrap_or_default();
        let Some(project) = projects
            .iter()
            .find(|p| p.slug == wanted || p.title.eq_ignore_ascii_case(wanted))
        else {
            return (
                false,
                format!("no project `{wanted}`; brain.search with no query lists them"),
            );
        };
        if project.folder.trim().is_empty() {
            return (false, format!("project {} has no folder", project.slug));
        }
        // Ask mode has already asked. Auto covers work inside a project, and
        // leaving it is the person's call; only full access skips that.
        if self.p.mode == ApprovalMode::Auto && !self.p.full {
            let card = serde_json::json!({
                "slug": format!("{} ({})", project.title, project.folder),
            });
            if let Err(why) = self.ask(id, name, &card).await {
                let (_, text) = self.refused(name, why);
                return (
                    false,
                    format!("{text} (This session stays out of {}.)", project.slug),
                );
            }
        }
        let moved = self
            .p
            .store
            .set_cwd(&self.p.session_id, &project.folder)
            .and_then(|()| self.p.store.set_project(&self.p.session_id, &project.slug));
        match moved {
            Ok(()) => {
                self.moved(&project.folder);
                (
                    true,
                    format!(
                        "this session is now in project {} at {}; shell commands run there from now on",
                        project.slug, project.folder
                    ),
                )
            }
            Err(e) => (false, format!("could not move to {}: {e}", project.slug)),
        }
    }
}
