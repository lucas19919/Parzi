use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use parzi_core::brain::Vault;
use parzi_core::config::ParziConfig;
use parzi_core::hash::fnv_hex as fnv;
use parzi_core::store::SessionStore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::provision::{merge_config, portable};
use crate::remote::Link;

const MAX_FILES: usize = 5_000;
const MAX_NOTE: u64 = 1024 * 1024;
const BATCH_PATHS: usize = 200;
const BATCH_BYTES: usize = 4 * 1024 * 1024;
const CALL: Duration = Duration::from_secs(60);

#[must_use]
pub fn manifest(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new(), 0u8)];
    while let Some((dir, rel, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = e.file_type() else { continue };
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if kind.is_dir() && depth < 12 {
                stack.push((e.path(), path, depth + 1));
            } else if kind.is_file()
                && name.to_lowercase().ends_with(".md")
                && e.metadata().is_ok_and(|m| m.len() <= MAX_NOTE)
            {
                if let Ok(bytes) = std::fs::read(e.path()) {
                    out.insert(path, fnv(&bytes));
                }
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Keep,
    Pull,
    Push,
    DeleteHere,
    DeleteThere,
    Conflict,
}

#[must_use]
pub fn plan(
    here: &BTreeMap<String, String>,
    there: &BTreeMap<String, String>,
    base: &BTreeMap<String, String>,
) -> Vec<(String, Act)> {
    let paths: BTreeSet<&String> = here.keys().chain(there.keys()).chain(base.keys()).collect();
    paths
        .into_iter()
        .filter_map(|p| {
            let (h, t, b) = (here.get(p), there.get(p), base.get(p));
            let act = match (h, t) {
                (Some(h), Some(t)) if h == t => Act::Keep,
                (Some(_), Some(t)) if b == Some(t) => Act::Push,
                (Some(h), Some(_)) if b == Some(h) => Act::Pull,
                (Some(_), Some(_)) => Act::Conflict,
                (Some(h), None) if b == Some(h) => Act::DeleteHere,
                (Some(_), None) => Act::Push,
                (None, Some(t)) if b == Some(t) => Act::DeleteThere,
                (None, Some(_)) => Act::Pull,
                (None, None) => return None,
            };
            Some((p.clone(), act))
        })
        .collect()
}

#[must_use]
pub fn conflict_path(path: &str, device: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let stem = path.strip_suffix(".md").unwrap_or(path);
    let mut n = 1;
    loop {
        let candidate = if n == 1 {
            format!("{stem}.conflict-{device}.md")
        } else {
            format!("{stem}.conflict-{device}-{n}.md")
        };
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn sync_dir() -> Result<PathBuf, String> {
    let dir = parzi_core::paths::parzi_dir()
        .map_err(|e| e.to_string())?
        .join("sync");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn load_state<T: for<'a> Deserialize<'a> + Default>(name: &str, server: &str) -> T {
    #[derive(Deserialize)]
    struct Wrapped<T> {
        server: String,
        state: T,
    }
    sync_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
        .and_then(|raw| serde_json::from_str::<Wrapped<T>>(&raw).ok())
        .filter(|w| w.server == server)
        .map(|w| w.state)
        .unwrap_or_default()
}

fn save_state<T: Serialize>(name: &str, server: &str, state: &T) -> Result<(), String> {
    let body = serde_json::to_vec(&json!({ "server": server, "state": state }))
        .map_err(|e| e.to_string())?;
    parzi_core::atomic_write(&sync_dir()?.join(name), &body).map_err(|e| e.to_string())
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct BrainReport {
    pub pulled: usize,
    pub pushed: usize,
    pub deleted_here: usize,
    pub deleted_there: usize,
    pub conflicts: usize,
    #[serde(skip)]
    pub changed: Vec<String>,
}

impl BrainReport {
    #[must_use]
    pub fn changed(&self) -> bool {
        self.pulled + self.pushed + self.deleted_here + self.deleted_there + self.conflicts > 0
    }
}

#[async_trait::async_trait]
pub trait NoteServer: Send + Sync {
    async fn call(&self, op: &str, body: Value) -> Result<Value, String>;
}

#[async_trait::async_trait]
impl NoteServer for Link {
    async fn call(&self, op: &str, body: Value) -> Result<Value, String> {
        Link::call(self, op, body, CALL).await
    }
}

async fn read_there(
    server: &dyn NoteServer,
    paths: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for chunk in paths.chunks(BATCH_PATHS) {
        let v = server.call("brain.read", json!({ "paths": chunk })).await?;
        for n in v
            .get("notes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let (Some(p), Some(t)) = (
                n.get("path").and_then(Value::as_str),
                n.get("text").and_then(Value::as_str),
            ) {
                out.insert(p.to_string(), t.to_string());
            }
        }
    }
    Ok(out)
}

struct Put {
    path: String,
    text: String,
    expect: String,
    counted: bool,
}

fn stale_of(v: &Value) -> Vec<String> {
    v.get("stale")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

async fn push_there(server: &dyn NoteServer, notes: &[Put]) -> Result<Vec<String>, String> {
    let mut stale = vec![];
    let mut batch: Vec<Value> = vec![];
    let mut size = 0;
    for n in notes {
        if size + n.text.len() > BATCH_BYTES && !batch.is_empty() {
            let v = server.call("brain.apply", json!({ "put": batch })).await?;
            stale.extend(stale_of(&v));
            batch = vec![];
            size = 0;
        }
        size += n.text.len();
        batch.push(json!({ "path": n.path, "text": n.text, "expect": n.expect }));
    }
    if !batch.is_empty() {
        let v = server.call("brain.apply", json!({ "put": batch })).await?;
        stale.extend(stale_of(&v));
    }
    Ok(stale)
}

fn hash_now(full: &Path) -> Option<String> {
    std::fs::read(full).ok().map(|b| fnv(&b))
}

pub async fn sync_brain(link: &Link, server: &str) -> Result<BrainReport, String> {
    let vault = Vault::open().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(vault.root()).map_err(|e| e.to_string())?;
    vault.claim_plain_folders();
    let base: BTreeMap<String, String> = load_state("brain.json", server);
    let (report, agreed) = sync_notes(&vault, link, &base).await?;
    save_state("brain.json", server, &agreed)?;
    Ok(report)
}

pub async fn sync_notes(
    vault: &Vault,
    server: &dyn NoteServer,
    base: &BTreeMap<String, String>,
) -> Result<(BrainReport, BTreeMap<String, String>), String> {
    let device = parzi_core::device::id();
    let here = manifest(vault.root());
    let there: BTreeMap<String, String> = server
        .call("brain.manifest", json!({}))
        .await?
        .get("notes")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let steps = plan(&here, &there, base);
    let mut agreed: BTreeMap<String, String> = base
        .iter()
        .filter(|(p, _)| here.contains_key(*p) || there.contains_key(*p))
        .map(|(p, h)| (p.clone(), h.clone()))
        .collect();

    let mut report = BrainReport::default();
    let wanted: Vec<String> = steps
        .iter()
        .filter(|(_, a)| matches!(a, Act::Pull | Act::Conflict))
        .map(|(p, _)| p.clone())
        .collect();
    let fetched = read_there(server, &wanted).await?;
    let mut puts: Vec<Put> = vec![];
    let mut deletes: Vec<String> = vec![];
    let local =
        |p: &str| -> Result<PathBuf, String> { vault.resolve(p).map_err(|e| e.to_string()) };
    let untouched = |p: &str, full: &Path| hash_now(full).as_ref() == here.get(p);
    for (path, act) in &steps {
        match act {
            Act::Keep => {
                if let Some(h) = here.get(path) {
                    agreed.insert(path.clone(), h.clone());
                }
            }
            Act::Pull => {
                let Some(text) = fetched.get(path) else {
                    continue;
                };
                let full = local(path)?;
                if !untouched(path, &full) {
                    continue;
                }
                parzi_core::atomic_write(&full, text.as_bytes())
                    .map_err(|e| format!("{path}: {e}"))?;
                agreed.insert(path.clone(), fnv(text.as_bytes()));
                report.pulled += 1;
                report.changed.push(path.clone());
            }
            Act::Push => {
                let text = match std::fs::read(local(path)?) {
                    Ok(t) => t,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(format!("{path}: {e}")),
                };
                puts.push(Put {
                    path: path.clone(),
                    text: String::from_utf8_lossy(&text).into_owned(),
                    expect: there.get(path).cloned().unwrap_or_default(),
                    counted: true,
                });
                report.pushed += 1;
            }
            Act::DeleteHere => {
                let full = local(path)?;
                if !untouched(path, &full) {
                    continue;
                }
                let _ = std::fs::remove_file(&full);
                agreed.remove(path);
                report.deleted_here += 1;
                report.changed.push(path.clone());
            }
            Act::DeleteThere => {
                deletes.push(path.clone());
                report.deleted_there += 1;
            }
            Act::Conflict => {
                let Some(theirs) = fetched.get(path) else {
                    continue;
                };
                let full = local(path)?;
                let mine = std::fs::read(&full).map_err(|e| format!("{path}: {e}"))?;
                let taken = |p: &str| here.contains_key(p) || there.contains_key(p);
                let aside = conflict_path(path, &device, &taken);
                parzi_core::atomic_write(&local(&aside)?, &mine)
                    .map_err(|e| format!("{aside}: {e}"))?;
                parzi_core::atomic_write(&full, theirs.as_bytes())
                    .map_err(|e| format!("{path}: {e}"))?;
                agreed.insert(path.clone(), fnv(theirs.as_bytes()));
                puts.push(Put {
                    path: aside.clone(),
                    text: String::from_utf8_lossy(&mine).into_owned(),
                    expect: String::new(),
                    counted: false,
                });
                report.conflicts += 1;
                report.changed.push(path.clone());
                report.changed.push(aside);
            }
        }
    }
    let stale = push_there(server, &puts).await?;
    for p in &puts {
        if stale.contains(&p.path) {
            if p.counted {
                report.pushed = report.pushed.saturating_sub(1);
            }
        } else {
            agreed.insert(p.path.clone(), fnv(p.text.as_bytes()));
        }
    }
    if !deletes.is_empty() {
        let expect: serde_json::Map<String, Value> = deletes
            .iter()
            .filter_map(|p| Some((p.clone(), json!(there.get(p)?))))
            .collect();
        let v = server
            .call(
                "brain.apply",
                json!({ "delete": deletes, "delete_expect": expect }),
            )
            .await?;
        let refused = stale_of(&v);
        for p in &deletes {
            if refused.contains(p) {
                report.deleted_there = report.deleted_there.saturating_sub(1);
            } else {
                agreed.remove(p);
            }
        }
    }
    Ok((report, agreed))
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SettingsState {
    server_rev: u64,
    local_mtime: u64,
}

fn config_mtime() -> u64 {
    parzi_core::paths::config_path()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[derive(Debug)]
pub enum SettingsOutcome {
    Same,
    Pushed,
    Pulled(Box<ParziConfig>),
}

#[must_use]
pub fn settings_direction(
    local_mtime: u64,
    server_rev: u64,
    last: Option<(u64, u64)>,
) -> Option<bool> {
    let Some((last_rev, last_mtime)) = last else {
        return Some(server_rev == 0);
    };
    let local_changed = local_mtime != last_mtime;
    let remote_changed = server_rev != last_rev;
    match (local_changed, remote_changed) {
        (false, false) => None,
        (true, false) => Some(true),
        (false, true) => Some(false),
        (true, true) => Some(local_mtime > server_rev),
    }
}

pub async fn sync_settings(link: &Link, server: &str) -> Result<SettingsOutcome, String> {
    let v = link.call("settings.get", json!({}), CALL).await?;
    let rev = v.get("rev").and_then(Value::as_u64).unwrap_or(0);
    let raw_state = sync_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok());
    let known = raw_state
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(|w| w.get("server").and_then(Value::as_str) == Some(server))
        .and_then(|w| serde_json::from_value::<SettingsState>(w.get("state")?.clone()).ok())
        .map(|s| (s.server_rev, s.local_mtime));
    let mtime = config_mtime();
    match settings_direction(mtime, rev, known) {
        None => Ok(SettingsOutcome::Same),
        Some(true) => {
            let local = ParziConfig::load().map_err(|e| e.to_string())?;
            let put = link
                .call("settings.put", json!({ "config": portable(local) }), CALL)
                .await?;
            let rev = put.get("rev").and_then(Value::as_u64).unwrap_or(rev);
            save_state(
                "settings.json",
                server,
                &SettingsState {
                    server_rev: rev,
                    local_mtime: mtime,
                },
            )?;
            Ok(SettingsOutcome::Pushed)
        }
        Some(false) => {
            let incoming: ParziConfig = v
                .get("config")
                .cloned()
                .and_then(|c| serde_json::from_value(c).ok())
                .ok_or("the server sent no settings")?;
            let local = ParziConfig::load().unwrap_or_default();
            let merged = merge_config(local, incoming);
            merged.save().map_err(|e| e.to_string())?;
            save_state(
                "settings.json",
                server,
                &SettingsState {
                    server_rev: rev,
                    local_mtime: config_mtime(),
                },
            )?;
            Ok(SettingsOutcome::Pulled(Box::new(merged)))
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Mirrored {
    events: usize,
    updated: String,
}

pub async fn mirror_sessions(
    link: &Link,
    store: &SessionStore,
    server: &str,
) -> Result<usize, String> {
    let me = parzi_core::device::this();
    let mut state: BTreeMap<String, Mirrored> = load_state("mirror.json", server);
    let all = store.list().map_err(|e| e.to_string())?;
    let mut moved = 0;
    for meta in &all {
        let count = store.event_count(&meta.id).unwrap_or(0);
        let updated = meta.updated.to_rfc3339();
        let prev = state.get(&meta.id).cloned().unwrap_or_default();
        if prev.events == count && prev.updated == updated {
            continue;
        }
        let from = if prev.events <= count { prev.events } else { 0 };
        let events = store
            .events_from(&meta.id, from)
            .map_err(|e| e.to_string())?;
        let mut start = from;
        let mut chunk: Vec<Value> = vec![];
        let mut size = 0;
        let flush = |start: usize, chunk: Vec<Value>| {
            json!({
                "device": me.id, "name": me.name, "session": meta,
                "from": start, "events": chunk,
            })
        };
        let mut held = None;
        for ev in events {
            let v = serde_json::to_value(&ev).unwrap_or(Value::Null);
            let n = v.to_string().len();
            if size + n > BATCH_BYTES && !chunk.is_empty() {
                let sent = std::mem::take(&mut chunk);
                let end = start + sent.len();
                let have = put_mirror(link, flush(start, sent)).await?;
                size = 0;
                if have != end {
                    held = Some(have);
                    break;
                }
                start = end;
            }
            size += n;
            chunk.push(v);
        }
        let have = match held {
            Some(h) => h,
            None => put_mirror(link, flush(start, chunk)).await?,
        };
        state.insert(
            meta.id.clone(),
            Mirrored {
                events: have.min(count),
                updated,
            },
        );
        moved += 1;
    }
    let live: BTreeSet<&str> = all.iter().map(|m| m.id.as_str()).collect();
    let gone: Vec<String> = state
        .keys()
        .filter(|id| !live.contains(id.as_str()))
        .cloned()
        .collect();
    for id in gone {
        link.call("mirror.delete", json!({ "device": me.id, "id": id }), CALL)
            .await?;
        state.remove(&id);
        moved += 1;
    }
    save_state("mirror.json", server, &state)?;
    Ok(moved)
}

#[derive(Debug)]
pub struct Synced {
    pub settings: SettingsOutcome,
    pub brain: BrainReport,
    pub sessions: usize,
    pub errors: Vec<String>,
}

impl Synced {
    #[must_use]
    pub fn summary(&self) -> String {
        let b = &self.brain;
        let mut parts = vec![];
        if b.pulled + b.deleted_here > 0 {
            parts.push(format!("{} notes in", b.pulled + b.deleted_here));
        }
        if b.pushed + b.deleted_there > 0 {
            parts.push(format!("{} notes out", b.pushed + b.deleted_there));
        }
        if b.conflicts > 0 {
            parts.push(format!(
                "{} notes changed on both sides, both kept",
                b.conflicts
            ));
        }
        match self.settings {
            SettingsOutcome::Pulled(_) => parts.push("settings from the server".into()),
            SettingsOutcome::Pushed => parts.push("settings to the server".into()),
            SettingsOutcome::Same => {}
        }
        if self.sessions > 0 {
            parts.push(format!("{} sessions mirrored", self.sessions));
        }
        parts.join(", ")
    }
}

pub async fn everything(link: &Link, store: &SessionStore, server: &str) -> Synced {
    let mut errors = vec![];
    let settings = sync_settings(link, server).await.unwrap_or_else(|e| {
        errors.push(format!("settings: {e}"));
        SettingsOutcome::Same
    });
    let brain = sync_brain(link, server).await.unwrap_or_else(|e| {
        errors.push(format!("brain: {e}"));
        BrainReport::default()
    });
    let sessions = mirror_sessions(link, store, server)
        .await
        .unwrap_or_else(|e| {
            errors.push(format!("sessions: {e}"));
            0
        });
    Synced {
        settings,
        brain,
        sessions,
        errors,
    }
}

async fn put_mirror(link: &Link, body: Value) -> Result<usize, String> {
    let v = link.call("mirror.put", body, CALL).await?;
    Ok(v.get("have")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0))
}

#[cfg(test)]
mod tests;
