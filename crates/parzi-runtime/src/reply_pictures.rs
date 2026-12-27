//! Pictures an agent writes into its reply as `![caption](path)`.
//!
//! The window draws them where they stand in the text. The files are often in
//! a temp folder, or drawn over by the next one, so each reply's pictures are
//! copied into the session when it is saved, and a line in an index says which
//! copy belongs to which reply. The reply itself is saved as it was written.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use parzi_core::store::SessionStore;
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// A reply that names more is not a lesson but a listing.
const MAX_IN_ONE: usize = 40;
const INDEX: &str = "pictures.jsonl";
const ENDINGS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "svg", "bmp"];

#[derive(Serialize, Deserialize)]
struct Kept {
    at: i64,
    /// As the reply wrote it, folded.
    path: String,
    file: String,
}

/// The path in a `file:` address; anything else as it is.
fn plain(raw: &str) -> String {
    let raw = raw.trim();
    let Some(path) = raw.strip_prefix("file://") else {
        return raw.to_string();
    };
    let drive = path.as_bytes().get(2) == Some(&b':');
    if drive { &path[1..] } else { path }.to_string()
}

/// `%20` and the like, as links write them.
fn decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| path.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_string())
}

/// One spelling for a path, whichever slashes and case it is written with.
fn fold(path: &str) -> String {
    let path = decoded(&plain(path)).replace('\\', "/");
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    }
}

/// The local pictures a reply shows, in order. Mirrors `pictureAt` in the
/// window's `pictureText.ts`.
#[must_use]
pub fn written(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| trimmed.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            _ => {}
        }
        if fence.is_some() || mark.is_some() {
            continue;
        }
        let mut rest = line;
        while let Some(start) = rest.find("![") {
            rest = &rest[start + 2..];
            let Some(open) = rest.find("](") else { break };
            if !balanced(&rest[..open]) {
                continue;
            }
            let target = &rest[open + 2..];
            let Some((path, after)) = destination(target) else {
                continue;
            };
            rest = after;
            if !out.contains(&path) && out.len() < MAX_IN_ONE {
                out.push(path);
            }
        }
    }
    out
}

/// A caption's own brackets come in pairs; if not, it ended earlier.
fn balanced(caption: &str) -> bool {
    let mut depth = 0i32;
    for c in caption.chars() {
        depth += i32::from(c == '[') - i32::from(c == ']');
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

/// The path up to a closing bracket that follows a picture's ending: folders
/// and names with spaces and brackets are common on Windows.
fn destination(target: &str) -> Option<(String, &str)> {
    for (i, _) in target.match_indices(')') {
        let mut path = target[..i].trim();
        if path.contains("](") {
            return None;
        }
        if let Some((before, title)) = path.split_once(" \"") {
            if title.ends_with('"') {
                path = before.trim();
            }
        }
        let path = path.trim_start_matches('<').trim_end_matches('>').trim();
        let ending = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        if !ending.is_some_and(|e| ENDINGS.contains(&e.as_str())) {
            continue;
        }
        let scheme = path.split_once(':').map_or("", |(s, _)| s);
        if scheme.len() > 1 && !scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        return Some((path.to_string(), &target[i + 1..]));
    }
    None
}

/// Where a written path is on disk.
fn on_disk(raw: &str, cwd: &str) -> Result<PathBuf, String> {
    let raw = plain(raw);
    if parzi_core::paths::is_network_path(&raw) {
        return Err("images on network paths are not kept; copy it to this computer".into());
    }
    let path = Path::new(cwd).join(&raw);
    if raw.contains('%') && !path.exists() {
        return Ok(Path::new(cwd).join(decoded(&raw)));
    }
    Ok(path)
}

/// Copies a picture into the session, so it outlives the file it came from.
/// Named by its bytes, so the same picture twice is one file.
pub fn keep(store: &SessionStore, session: &str, cwd: &str, raw: &str) -> Result<String, String> {
    let source = on_disk(raw, cwd)?;
    let meta = std::fs::metadata(&source).map_err(|e| format!("{raw}: {e}"))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{raw} is not an image file of at most 8 MiB"));
    }
    let bytes = std::fs::read(&source).map_err(|e| format!("{raw}: {e}"))?;
    let ext = source
        .extension()
        .map_or_else(String::new, |e| e.to_string_lossy().to_ascii_lowercase());
    let drawing = ext == "svg" && parzi_core::context::is_svg_text(&bytes);
    if !drawing && !parzi_core::context::is_image_bytes(&bytes) {
        return Err(format!(
            "{raw} is not a picture Parzi shows (png, jpg, webp, gif or svg)"
        ));
    }
    let kept = store
        .artifact_dir(session)
        .join(format!("{}.{ext}", parzi_core::hash::fnv_hex(&bytes)));
    if !kept.exists() {
        parzi_core::atomic_write(&kept, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(kept.to_string_lossy().into_owned())
}

/// Keeps every picture of a reply that was just saved.
pub fn keep_all(store: &SessionStore, session: &str, cwd: &str, text: &str) {
    if !text.contains("![") {
        return;
    }
    let at = chrono::Utc::now().timestamp();
    for path in written(text) {
        let kept = keep(store, session, cwd, &path).and_then(|file| {
            let line = Kept {
                at,
                path: fold(&path),
                file: Path::new(&file)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            };
            let mut line = serde_json::to_string(&line).map_err(|e| e.to_string())?;
            line.push('\n');
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(store.artifact_dir(session).join(INDEX))
                .and_then(|mut f| f.write_all(line.as_bytes()))
                .map_err(|e| e.to_string())
        });
        if let Err(why) = kept {
            tracing::info!(session, "a picture in the reply is not kept: {why}");
        }
    }
}

/// The file to show for a picture in the reply of `at`: the copy kept with
/// that reply, or the newest copy of an older one. `None` for a reply still
/// being written, which shows the file as it is now.
#[must_use]
pub fn find(
    store: &SessionStore,
    session: &str,
    cwd: &str,
    path: &str,
    at: Option<i64>,
) -> Option<PathBuf> {
    let now = on_disk(path, cwd).ok();
    if at.is_none() && now.as_ref().is_some_and(|p| p.is_file()) {
        return now;
    }
    let dir = store.artifact_dir(session);
    let want = fold(path);
    let copies: Vec<Kept> = std::fs::read_to_string(dir.join(INDEX))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Kept>(l).ok())
        .filter(|k| k.path == want && !k.file.contains(['/', '\\']))
        .collect();
    let copy = copies
        .iter()
        .find(|k| at.is_some_and(|at| k.at >= at))
        .or(copies.last())
        .map(|k| dir.join(&k.file));
    copy.filter(|p| p.is_file()).or(now.filter(|p| p.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_read_out_of_a_reply() {
        let text =
            "The cycle:\n\n![Diesel [1], $p$ and $v$](C:\\TUM\\WS 2026 (new)\\.out\\p_128.png)\n\n\
            ![a](shots/a.svg \"Title\") ![b](<file:///C:/x%20y/b.JPG>)\n\n\
            ![web](https://example.com/x.png) and [a link](C:\\x\\c.png)\n\n\
            ```md\n![not this](C:\\x\\d.png)\n```\n\n![again](shots/a.svg)";
        assert_eq!(
            written(text),
            [
                "C:\\TUM\\WS 2026 (new)\\.out\\p_128.png",
                "shots/a.svg",
                "file:///C:/x%20y/b.JPG"
            ]
        );
        assert!(written("![an aside] and [a link](C:\\x\\e.png)").is_empty());
        assert_eq!(fold("file:///C:/x%20y/b.JPG"), fold("C:\\x y\\b.JPG"));
        assert!(written("no pictures ![half](C:\\x").is_empty());
    }
}
