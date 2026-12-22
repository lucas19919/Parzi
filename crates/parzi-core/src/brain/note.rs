//! Notes as files: walking the vault, parsing a note and its front matter,
//! and rewriting the keys Parzi owns.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::UNIX_EPOCH;

use crate::error::{ParziError, Result};

use super::location::{is_md, stem, strip_md};
use super::{conflict_original, NoteMeta, MAX_BYTES, MAX_NOTES, SUMMARY_MAX, TITLE_MAX};

pub(super) struct Note {
    pub(super) meta: NoteMeta,
    pub(super) body: String,
}

pub(super) struct Resolver {
    paths: HashMap<String, String>,
    stems: HashMap<String, Option<String>>,
}

impl Resolver {
    pub(super) fn new(files: &[(String, PathBuf)]) -> Self {
        let mut paths = HashMap::new();
        let mut stems: HashMap<String, Option<String>> = HashMap::new();
        for (rel, _) in files {
            paths.insert(strip_md(rel).to_lowercase(), rel.clone());
            stems
                .entry(stem(rel).to_lowercase())
                .and_modify(|v| *v = None)
                .or_insert_with(|| Some(rel.clone()));
        }
        Self { paths, stems }
    }

    fn resolve(&self, target: &str) -> Option<&str> {
        let key = strip_md(target.replace('\\', "/").trim_start_matches('/')).to_lowercase();
        self.paths
            .get(&key)
            .or_else(|| self.stems.get(&key)?.as_ref())
            .map(String::as_str)
    }

    fn original_of(&self, path: &str) -> Option<String> {
        let original = conflict_original(path)?;
        self.paths.get(&strip_md(&original).to_lowercase()).cloned()
    }
}

#[derive(Default)]
pub(super) struct Fields {
    pub(super) title: Option<String>,
    pub(super) projects: Vec<String>,
    pub(super) tags: Vec<String>,
    pub(super) folder: Option<String>,
    pub(super) folders: std::collections::BTreeMap<String, String>,
    /// `folders@<device>`: a project's folders after its first, per device.
    pub(super) more: std::collections::BTreeMap<String, Vec<String>>,
    /// `more` for this device.
    pub(super) more_here: Vec<String>,
    pub(super) color: Option<String>,
    pub(super) icon: Option<String>,
    pub(super) source: Option<String>,
    pub(super) description: Option<String>,
    pub(super) pinned: bool,
    pub(super) archived: bool,
}

pub(super) struct Block {
    pub(super) key: Option<String>,
    pub(super) lines: Vec<String>,
}

impl Block {
    fn value(&self) -> &str {
        self.lines
            .first()
            .and_then(|l| l.split_once(':'))
            .map_or("", |(_, v)| v.trim())
    }

    pub(super) fn scalar(&self) -> Option<String> {
        Some(yaml_unquote(self.value())).filter(|v| !v.is_empty())
    }

    fn text(&self) -> Option<String> {
        let head = self.value();
        let mut out = if head.starts_with(['>', '|']) {
            String::new()
        } else {
            yaml_unquote(head)
        };
        for line in self.lines[1..]
            .iter()
            .filter(|l| l.starts_with(char::is_whitespace))
        {
            out.push(' ');
            out.push_str(line.trim());
        }
        Some(out).filter(|t| !t.trim().is_empty())
    }

    pub(super) fn is_block_list(&self) -> bool {
        self.value().is_empty() && self.lines.len() > 1
    }

    pub(super) fn list(&self) -> Vec<String> {
        let v = self.value();
        let items = if let Some(inner) = v.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            split_inline(inner)
        } else if v.is_empty() {
            self.lines[1..]
                .iter()
                .filter_map(|l| l.trim().strip_prefix('-'))
                .map(yaml_unquote)
                .collect()
        } else {
            vec![yaml_unquote(v)]
        };
        items.into_iter().filter(|i| !i.is_empty()).collect()
    }
}

pub(super) fn walk(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    'walk: while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                stack.push(e.path());
            } else if kind.is_file() && is_md(&name) {
                if out.len() >= MAX_NOTES {
                    static WARNED: AtomicBool = AtomicBool::new(false);
                    if !WARNED.swap(true, Relaxed) {
                        tracing::warn!(
                            "brain vault {} holds over {MAX_NOTES} notes; the rest are skipped",
                            root.display()
                        );
                    }
                    break 'walk;
                }
                let full = e.path();
                let Ok(rel) = full.strip_prefix(root) else {
                    continue;
                };
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push((rel.join("/"), full));
            }
        }
    }
    out.sort();
    out
}

pub(super) fn load(
    path: String,
    full: &Path,
    resolver: &Resolver,
    device: &str,
) -> std::io::Result<Note> {
    let md = std::fs::metadata(full)?;
    let raw = String::from_utf8_lossy(&read_head(full, MAX_BYTES)?).into_owned();
    let modified = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    Ok(parse(path, &raw, modified, md.len(), resolver, device))
}

pub(super) fn parse(
    path: String,
    raw: &str,
    modified: i64,
    bytes: u64,
    resolver: &Resolver,
    device: &str,
) -> Note {
    let (front, body) = split(raw);
    let f = front
        .map(|t| fields_for(&blocks(t), device))
        .unwrap_or_default();
    let title = f
        .title
        .or_else(|| heading(body))
        .unwrap_or_else(|| stem(&path).to_string());
    let title = crate::text::clip(&title, TITLE_MAX);
    let conflict_of = resolver.original_of(&path);
    let mut links: Vec<String> = vec![];
    for target in link_targets(raw) {
        if let Some(p) = resolver.resolve(&target) {
            if !links.iter().any(|l| l == p) {
                links.push(p.to_string());
            }
        }
    }
    Note {
        meta: NoteMeta {
            path,
            title,
            projects: f.projects,
            tags: f.tags,
            folder: f.folder,
            folders: f.folders,
            more_folders: f.more_here,
            color: f.color,
            icon: f.icon,
            source: f.source,
            pinned: f.pinned,
            archived: f.archived,
            links,
            modified,
            bytes,
            summary: summary(f.description.as_deref(), body),
            conflict_of,
        },
        body: body.trim().to_string(),
    }
}

pub(super) fn split(raw: &str) -> (Option<&str>, &str) {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some(first) = text.find('\n') else {
        return (None, text);
    };
    if text[..first].trim_end() != "---" {
        return (None, text);
    }
    let start = first + 1;
    let mut pos = start;
    while pos < text.len() {
        let end = text[pos..].find('\n').map_or(text.len(), |i| pos + i);
        if text[pos..end].trim_end() == "---" {
            return (Some(&text[start..pos]), text.get(end + 1..).unwrap_or(""));
        }
        pos = end + 1;
    }
    (None, text)
}

fn summary(description: Option<&str>, body: &str) -> String {
    let text = description
        .map(str::to_string)
        .or_else(|| first_prose(body))
        .unwrap_or_default();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::text::clip(&text, SUMMARY_MAX)
}

fn first_prose(body: &str) -> Option<String> {
    let mut fence: Option<&str> = None;
    for line in body.lines() {
        let t = line.trim();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            fence = Some(f);
            continue;
        }
        if t.starts_with('#') {
            continue;
        }
        let text = plain(unmark(t));
        if text.chars().any(char::is_alphanumeric) {
            return Some(text);
        }
    }
    None
}

fn unmark(line: &str) -> &str {
    let mut t = line.trim();
    loop {
        let rest = ["- ", "* ", "+ ", "[ ] ", "[x] ", "[X] "]
            .into_iter()
            .find_map(|m| t.strip_prefix(m))
            .or_else(|| t.strip_prefix('>'))
            .or_else(|| {
                let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                (1..10)
                    .contains(&digits)
                    .then(|| {
                        t[digits..]
                            .strip_prefix(". ")
                            .or_else(|| t[digits..].strip_prefix(") "))
                    })
                    .flatten()
            });
        match rest {
            Some(r) => t = r.trim_start(),
            None => return t,
        }
    }
}

fn plain(text: &str) -> String {
    let text = delink(text);
    let mut out = String::with_capacity(text.len());
    for (i, part) in text.split('`').enumerate() {
        if i % 2 == 1 {
            out.push_str(part);
            continue;
        }
        let part = part.replace("**", "").replace("__", "").replace("~~", "");
        let chars: Vec<char> = part.chars().collect();
        let spaced = |at: Option<usize>| {
            at.and_then(|k| chars.get(k))
                .is_none_or(|c| c.is_whitespace())
        };
        for (j, c) in chars.iter().enumerate() {
            if *c != '*' || (spaced(j.checked_sub(1)) && spaced(Some(j + 1))) {
                out.push(*c);
            }
        }
    }
    out
}

fn delink(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('[') {
        let (before, from) = rest.split_at(i);
        let wiki = from
            .strip_prefix("[[")
            .and_then(|r| r.split_once("]]"))
            .map(|(inner, after)| {
                let label = match inner.rsplit_once('|') {
                    Some((_, alias)) => alias,
                    None => inner.split_once('#').map_or(inner, |(target, _)| target),
                };
                (label.trim(), after)
            });
        let link = wiki.or_else(|| {
            let (label, tail) = from[1..].split_once("](")?;
            let (_, after) = tail.split_once(')')?;
            (!label.contains(['[', ']'])).then_some((label, after))
        });
        if let Some((label, after)) = link {
            out.push_str(before.strip_suffix('!').unwrap_or(before));
            out.push_str(label);
            rest = after;
        } else {
            out.push_str(before);
            out.push('[');
            rest = &from[1..];
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn blocks(front: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    for line in front.lines() {
        match (key_of(line), out.last_mut()) {
            (None, Some(last)) => last.lines.push(line.to_string()),
            (key, _) => out.push(Block {
                key,
                lines: vec![line.to_string()],
            }),
        }
    }
    out
}

fn key_of(line: &str) -> Option<String> {
    if line.starts_with(|c: char| c.is_whitespace() || c == '-' || c == '#') {
        return None;
    }
    let key = line.split_once(':')?.0.trim();
    (!key.is_empty()).then(|| key.to_string())
}

pub(super) fn fields_for(blocks: &[Block], device: &str) -> Fields {
    let mut f = fields_raw(blocks);
    f.folder = f
        .folders
        .get(device)
        .cloned()
        .or_else(|| f.folders.get("").cloned().filter(|_| f.folders.len() == 1));
    f.more_here = f.more.get(device).cloned().unwrap_or_default();
    f
}

pub(super) fn fields_raw(blocks: &[Block]) -> Fields {
    let mut f = Fields::default();
    for b in blocks {
        match b.key.as_deref() {
            Some("title") => f.title = b.scalar(),
            Some("folder") => {
                if let Some(path) = b.scalar().filter(|p| !p.trim().is_empty()) {
                    f.folders.insert(String::new(), path);
                }
            }
            Some(k) if k.starts_with("folders@") => {
                let dev = &k["folders@".len()..];
                if crate::device::valid_id(dev) {
                    f.more.insert(dev.to_string(), b.list());
                }
            }
            Some(k) if k.starts_with("folder@") => {
                let dev = &k["folder@".len()..];
                if let Some(path) = b.scalar().filter(|p| !p.trim().is_empty()) {
                    if crate::device::valid_id(dev) {
                        f.folders.insert(dev.to_string(), path);
                    }
                }
            }
            Some("color") => f.color = b.scalar().filter(|c| !c.trim().is_empty()),
            Some("icon") => f.icon = b.scalar().filter(|c| !c.trim().is_empty()),
            Some("source") => f.source = b.scalar(),
            Some("description") => f.description = b.text(),
            Some("projects") => f.projects = b.list(),
            Some("tags") => f.tags = b.list(),
            Some("pinned") => f.pinned = b.scalar().is_some_and(|v| v.eq_ignore_ascii_case("true")),
            Some("archived") => {
                f.archived = b.scalar().is_some_and(|v| v.eq_ignore_ascii_case("true"))
            }
            _ => {}
        }
    }
    f
}

pub(super) fn rewrite(raw: &str, edits: &[(&str, Option<String>)]) -> String {
    let nl = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let (front, body) = split(raw);
    let mut found = front.map(blocks).unwrap_or_default();
    for (key, text) in edits {
        let at = found.iter().position(|b| b.key.as_deref() == Some(*key));
        let lines = text
            .as_deref()
            .map(|t| t.lines().map(str::to_string).collect::<Vec<_>>());
        match (at, lines) {
            (Some(i), Some(lines)) => found[i].lines = lines,
            (Some(i), None) => {
                found.remove(i);
            }
            (None, Some(lines)) => found.push(Block {
                key: Some((*key).to_string()),
                lines,
            }),
            (None, None) => {}
        }
    }
    let mut out = format!("---{nl}");
    for line in found.iter().flat_map(|b| &b.lines) {
        out.push_str(line);
        out.push_str(nl);
    }
    out.push_str("---");
    out.push_str(nl);
    out.push_str(body);
    out
}

pub(super) fn rewrite_raw(raw: &[u8], edits: &[(&str, Option<String>)]) -> Result<Vec<u8>> {
    let text = String::from_utf8_lossy(raw);
    let body = split(&text).1.len();
    let head = text.len() - body;
    if raw.get(..head) != Some(&text.as_bytes()[..head]) {
        return Err(ParziError::Validation(
            "the note's frontmatter is not UTF-8 text".into(),
        ));
    }
    let mut out = rewrite(&text, edits).into_bytes();
    out.truncate(out.len() - body);
    out.extend_from_slice(&raw[head..]);
    Ok(out)
}

pub(super) fn too_big(path: &str) -> ParziError {
    ParziError::Validation(format!(
        "note `{path}` is over the 1 MB note limit; edit it outside Parzi"
    ))
}

pub(super) fn read_whole(full: &Path, path: &str) -> Result<Vec<u8>> {
    let raw = read_head(full, MAX_BYTES + 1)?;
    if raw.len() as u64 > MAX_BYTES {
        return Err(too_big(path));
    }
    Ok(raw)
}

pub(super) fn read_head(full: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut raw = vec![];
    std::fs::File::open(full)?.take(cap).read_to_end(&mut raw)?;
    Ok(raw)
}

pub(super) fn front_blocks(raw: &[u8]) -> Vec<Block> {
    split(&String::from_utf8_lossy(raw))
        .0
        .map(blocks)
        .unwrap_or_default()
}

pub(super) fn front_fields(full: &Path, device: &str) -> Option<Fields> {
    Some(fields_for(
        &front_blocks(&read_head(full, MAX_BYTES).ok()?),
        device,
    ))
}

pub(super) fn list_line(key: &str, items: &[String], block: bool) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let quoted = items.iter().map(|i| yaml_quote(i));
    Some(if block {
        std::iter::once(format!("{key}:"))
            .chain(quoted.map(|i| format!("  - {i}")))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        format!("{key}: [{}]", quoted.collect::<Vec<_>>().join(", "))
    })
}

/// A front-matter value, quoted when YAML would read it as something else
/// (a bool, a list, a comment), on one line.
pub fn yaml_quote(v: &str) -> String {
    let v = v.replace(['\r', '\n'], " ");
    let v = v.trim();
    let plain = !v.is_empty()
        && !v.starts_with(|c: char| "[]{}&*!|>'\"%@`#,?:-".contains(c))
        && !v.contains(": ")
        && !v.contains(" #")
        && !v.ends_with(':')
        && !v.contains([',', '[', ']', '{', '}'])
        && !matches!(
            v.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "~"
        );
    if plain {
        v.to_string()
    } else {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// A front-matter value as written, quotes and escapes undone.
pub fn yaml_unquote(v: &str) -> String {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek()) {
                ('\\', Some(&n @ ('\\' | '"'))) => {
                    out.push(n);
                    chars.next();
                }
                _ => out.push(c),
            }
        }
        return out;
    }
    if let Some(inner) = v.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    v.split(" #").next().unwrap_or("").trim().to_string()
}

fn split_inline(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut open: Option<char> = None;
    for c in s.chars() {
        match (open, c) {
            (None, '"' | '\'') => {
                open = Some(c);
                cur.push(c);
            }
            (Some(q), _) if q == c => {
                open = None;
                cur.push(c);
            }
            (None, ',') => out.push(yaml_unquote(&std::mem::take(&mut cur))),
            _ => cur.push(c),
        }
    }
    out.push(yaml_unquote(&cur));
    out
}

fn heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

fn link_targets(raw: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = raw;
    while let Some(open) = rest.find("[[") {
        rest = &rest[open + 2..];
        let Some(close) = rest.find("]]") else {
            break;
        };
        let mut inner = &rest[..close];
        rest = &rest[close + 2..];
        if let Some(again) = inner.rfind("[[") {
            inner = &inner[again + 2..];
        }
        if inner.contains('\n') {
            continue;
        }
        let target = inner
            .split(['|', '#'])
            .next()
            .unwrap_or("")
            .trim_end_matches('\\')
            .trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
    }
    out
}
