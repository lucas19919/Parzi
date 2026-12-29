//! Letting the agent see: a picture on disk, the pages of a PDF, a
//! screenshot. Agents differ in what reaches their eyes. Some take a picture
//! as a tool's result; the others take one only inside a message, so theirs
//! come with the next turn (run.rs).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::paths::SECRET_FILE;
use super::ToolHost;

/// Pages one call draws.
const MAX_PAGES: usize = 8;
/// Pictures that wait for one message.
const MAX_WAITING: usize = 16;

impl ToolHost {
    pub(super) async fn look(&self, id: &str, args: &Value) -> (bool, String) {
        let text = |key: &str| match args.get(key) {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let raw = text("path");
        if raw.is_empty() {
            return (false, "look needs the `path` of a picture or a PDF".into());
        }
        if parzi_core::paths::is_network_path(&raw) {
            return (false, "that file is on a network drive".into());
        }
        if crate::desk::protected_path(&raw, &self.p.tools.cwd) {
            return (false, format!("refused: {SECRET_FILE}"));
        }
        let path = Path::new(&self.p.tools.cwd).join(&raw);
        if !path.is_file() {
            return (false, format!("no file at {}", path.display()));
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "pdf" {
            if !parzi_providers::is_picture(&path) {
                return (
                    false,
                    "look shows PNG, JPEG, GIF and WebP pictures up to 20 MB, and PDFs".into(),
                );
            }
            let name = file_name(&path);
            return (true, self.show(id, &name, vec![path]));
        }
        let pages = match crate::pdf_pages::wanted(&text("pages"), MAX_PAGES) {
            Ok(p) => p,
            Err(e) => return (false, e),
        };
        let Ok(dir) = parzi_core::paths::scratch_dir(&self.p.session_id) else {
            return (false, "this session has no scratch folder".into());
        };
        let (pdf, asked) = (path.clone(), pages.clone());
        let drawn = tokio::task::spawn_blocking(move || {
            crate::pdf_pages::draw(&pdf, &asked, &dir.join("pages"))
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        match drawn {
            Err(e) => (false, e),
            Ok(d) if d.files.is_empty() => (
                false,
                match d.total {
                    Some(n) => format!("it has only {n} pages"),
                    None => "no such page".into(),
                },
            ),
            Ok(d) => {
                let shown: Vec<String> = pages
                    .iter()
                    .take(d.files.len())
                    .map(u32::to_string)
                    .collect();
                let of = d.total.map(|n| format!(" of {n}")).unwrap_or_default();
                let what = format!("{}, page {}{of}", file_name(&path), shown.join(", "));
                (true, self.show(id, &what, d.files))
            }
        }
    }

    /// Puts pictures before the agent, and returns what to tell it: with this
    /// call's result, or in the message its next turn starts with.
    pub(super) fn show(&self, id: &str, what: &str, files: Vec<PathBuf>) -> String {
        if self.sees_results {
            if let Ok(mut shown) = self.shown.lock() {
                shown.insert(id.to_string(), files);
            }
            return format!("{what}:");
        }
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.retain(|(_, f)| !files.contains(f));
            waiting.extend(files.into_iter().map(|f| (what.to_string(), f)));
            let over = waiting.len().saturating_sub(MAX_WAITING);
            waiting.drain(..over);
        }
        format!(
            "{what}: you will see it in the next message. Ask for anything else you need to see now, then end your turn without an answer; the message comes at once."
        )
    }

    /// The pictures a finished call shows, as MCP content.
    pub(super) fn shown_by(&self, id: &str) -> Vec<Value> {
        let files = self.shown.lock().ok().and_then(|mut s| s.remove(id));
        files
            .unwrap_or_default()
            .iter()
            .filter_map(|f| parzi_providers::image_base64(f))
            .map(|(mime, data)| json!({"type": "image", "mimeType": mime, "data": data}))
            .collect()
    }

    /// The pictures asked for in the turn that ended, with the words to send along.
    pub(crate) fn waiting_pictures(&self) -> Option<(String, Vec<PathBuf>)> {
        let waiting = std::mem::take(&mut *self.waiting.lock().ok()?);
        if waiting.is_empty() {
            return None;
        }
        let mut names: Vec<String> = vec![];
        for (what, _) in &waiting {
            if names.last() != Some(what) {
                names.push(what.clone());
            }
        }
        let text = format!(
            "(From Parzi, not the person: here is what you asked to see, in order: {}. Go on with their request.)",
            names.join("; ")
        );
        Some((text, waiting.into_iter().map(|(_, f)| f).collect()))
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
