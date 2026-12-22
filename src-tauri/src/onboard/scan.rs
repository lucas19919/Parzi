use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf, MAIN_SEPARATOR};

use serde::Deserialize;
use serde_json::Value;

use super::{
    claude_encode, dirs, entries, file_name, files_with, head_lines, hit, is_secret, key,
    last_segment, mtime_ms, norm_path, percent_decode, read_json, slugify, stem, strip_hash, sub,
    Cand, Env, FolderCandidate, Hit, NoteCandidate, Place, ToolSource, CODEX_FILES, JSON_CAP,
    MAX_FOLDERS, NOTE_CAP, TOOLS,
};

fn tool_name(id: &str) -> &'static str {
    TOOLS.iter().find(|(t, _)| *t == id).map_or("", |(_, n)| *n)
}

fn tool_dirs(home: &Path, id: &str) -> Vec<PathBuf> {
    if id == "opencode" {
        vec![
            sub(home, ".config/opencode"),
            sub(home, ".local/share/opencode"),
        ]
    } else {
        vec![home.join(format!(".{id}"))]
    }
}

fn note(
    env: &Env,
    tool: &'static str,
    path: &Path,
    title: String,
    kind: &str,
    folder: Option<String>,
    place: Place,
) -> Option<Cand> {
    let ext_md = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"));
    if !ext_md || is_secret(path.strip_prefix(&env.home).unwrap_or(path)) {
        return None;
    }
    let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    Some(Cand {
        tool,
        note: NoteCandidate {
            source: path.to_string_lossy().into_owned(),
            title,
            kind: kind.into(),
            project_folder: folder,
            bytes: meta.len(),
        },
        place,
    })
}

fn flat(env: &Env, tool: &'static str, dir: &Path, file: &str) -> Option<Cand> {
    note(
        env,
        tool,
        &dir.join(file),
        format!("{} {file}", tool_name(tool)),
        "instructions",
        None,
        Place::Flat(file.into()),
    )
}

fn skills(env: &Env, tool: &'static str, dir: &Path) -> Vec<Cand> {
    dirs(dir)
        .into_iter()
        .filter_map(|d| {
            let name = file_name(&d);
            note(
                env,
                tool,
                &d.join("SKILL.md"),
                name.clone(),
                "skill",
                None,
                Place::Skill(name),
            )
        })
        .collect()
}

fn memories(
    env: &Env,
    tool: &'static str,
    dir: &Path,
    folder: Option<&str>,
    fallback: &str,
) -> Vec<Cand> {
    let label = folder.map_or_else(|| fallback.to_string(), last_segment);
    files_with(dir, "md")
        .into_iter()
        .filter_map(|p| {
            let s = stem(&p);
            let title = if s.eq_ignore_ascii_case("memory") {
                format!("{label} memory")
            } else {
                s
            };
            let file = file_name(&p);
            note(
                env,
                tool,
                &p,
                title,
                "memory",
                folder.map(str::to_string),
                Place::Memory(fallback.to_string(), file),
            )
        })
        .collect()
}

fn claude_keys(home: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    struct ClaudeJson {
        #[serde(default)]
        projects: HashMap<String, serde::de::IgnoredAny>,
    }
    let mut out: Vec<String> = [home.join(".claude.json"), sub(home, ".claude/.claude.json")]
        .iter()
        .filter_map(|p| read_json::<ClaudeJson>(p, JSON_CAP))
        .flat_map(|j| j.projects.into_keys())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn claude_projects(home: &Path, keys: &[String]) -> Vec<(String, Option<String>, Option<i64>)> {
    dirs(&sub(home, ".claude/projects"))
        .into_iter()
        .map(|d| {
            let dir = file_name(&d);
            let newest = files_with(&d, "jsonl")
                .into_iter()
                .filter_map(|f| mtime_ms(&f).map(|t| (t, f)))
                .max_by_key(|(t, _)| *t);
            let cwd = newest.as_ref().and_then(|(_, f)| {
                head_lines(f, 12).iter().find_map(|l| {
                    let v: Value = serde_json::from_str(l).ok()?;
                    v.get("cwd")?.as_str().map(str::to_string)
                })
            });
            let folder = cwd
                .or_else(|| keys.iter().find(|k| claude_encode(k) == dir).cloned())
                .and_then(|f| norm_path(&f));
            (dir, folder, newest.map(|(t, _)| t))
        })
        .collect()
}

fn collect_rollouts(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for p in entries(dir) {
        if p.is_dir() && depth > 0 {
            collect_rollouts(&p, depth - 1, out);
        } else if file_name(&p).starts_with("rollout-")
            && p.extension().is_some_and(|e| e == "jsonl")
        {
            out.push(p);
        }
    }
}

fn codex_hits(home: &Path) -> Vec<Hit> {
    let mut files = Vec::new();
    for root in ["sessions", "archived_sessions"] {
        collect_rollouts(&home.join(".codex").join(root), 4, &mut files);
    }
    files.sort_by_key(|f| std::cmp::Reverse(file_name(f)));
    files.truncate(CODEX_FILES);
    files
        .iter()
        .filter_map(|f| {
            let line = head_lines(f, 1).into_iter().next()?;
            let v: Value = serde_json::from_str(&line).ok()?;
            if v.get("type")?.as_str()? != "session_meta" {
                return None;
            }
            let cwd = v.get("payload")?.get("cwd")?.as_str()?;
            Some(hit(cwd, "codex", mtime_ms(f)))
        })
        .collect()
}

fn grok_hits(home: &Path) -> Vec<Hit> {
    dirs(&sub(home, ".grok/sessions"))
        .iter()
        .filter_map(|d| Some(hit(&percent_decode(&file_name(d))?, "grok", mtime_ms(d))))
        .collect()
}

fn opencode_hits(home: &Path) -> Vec<Hit> {
    files_with(&sub(home, ".local/share/opencode/storage/project"), "json")
        .iter()
        .filter_map(|f| {
            let v: Value = read_json(f, NOTE_CAP)?;
            Some(hit(v.get("worktree")?.as_str()?, "opencode", mtime_ms(f)))
        })
        .collect()
}

fn unique_by_name(hits: &[Hit], label: &str) -> Option<String> {
    let label = label.to_lowercase();
    let mut found: Vec<String> = hits
        .iter()
        .filter_map(|h| norm_path(&h.path))
        .filter(|p| last_segment(p).to_lowercase() == label)
        .collect();
    found.sort_by_key(|p| key(p));
    found.dedup_by_key(|p| key(p));
    if found.len() == 1 {
        found.pop()
    } else {
        None
    }
}

pub(super) fn gather(env: &Env) -> (Vec<Cand>, Vec<Hit>) {
    let h = &env.home;
    let mut cands = Vec::new();
    let keys = claude_keys(h);
    let mut hits: Vec<Hit> = keys.iter().map(|k| hit(k, "claude", None)).collect();

    let claude = h.join(".claude");
    cands.extend(flat(env, "claude", &claude, "CLAUDE.md"));
    cands.extend(skills(env, "claude", &claude.join("skills")));
    for (dir, folder, at) in claude_projects(h, &keys) {
        if let Some(f) = &folder {
            hits.push(hit(f, "claude", at));
        }
        let mem = claude.join("projects").join(&dir).join("memory");
        cands.extend(memories(
            env,
            "claude",
            &mem,
            folder.as_deref(),
            &slugify(&dir),
        ));
    }

    let codex = h.join(".codex");
    for f in ["AGENTS.md", "instructions.md"] {
        cands.extend(flat(env, "codex", &codex, f));
    }
    cands.extend(skills(env, "codex", &codex.join("skills")));
    for p in files_with(&codex.join("skills"), "md") {
        let s = stem(&p);
        cands.extend(note(
            env,
            "codex",
            &p,
            s.clone(),
            "skill",
            None,
            Place::Skill(s),
        ));
    }

    let grok = h.join(".grok");
    let grok_found = grok_hits(h);
    for f in ["GROK.md", "AGENTS.md"] {
        cands.extend(flat(env, "grok", &grok, f));
    }
    cands.extend(skills(env, "grok", &grok.join("skills")));
    let mem = grok.join("memory-v2");
    cands.extend(memories(env, "grok", &mem.join("global"), None, "global"));
    for ws in dirs(&mem.join("workspaces")) {
        let id = file_name(&ws);
        let label = strip_hash(&id);
        let folder = unique_by_name(&grok_found, label);
        let mut found = memories(env, "grok", &ws, folder.as_deref(), &slugify(&id));
        for c in &mut found {
            if folder.is_none() && c.note.title.ends_with(" memory") {
                c.note.title = format!("{label} memory");
            }
        }
        cands.extend(found);
    }
    hits.extend(grok_found);

    let cursor = h.join(".cursor");
    cands.extend(skills(env, "cursor", &cursor.join("skills")));
    for p in files_with(&cursor.join("rules"), "md") {
        let file = file_name(&p);
        cands.extend(note(
            env,
            "cursor",
            &p,
            stem(&p),
            "instructions",
            None,
            Place::Flat(file),
        ));
    }

    let opencode = sub(h, ".config/opencode");
    cands.extend(flat(env, "opencode", &opencode, "AGENTS.md"));
    for d in ["skills", "skill"] {
        cands.extend(skills(env, "opencode", &opencode.join(d)));
    }

    cands.extend(flat(env, "gemini", &h.join(".gemini"), "GEMINI.md"));
    (cands, hits)
}

pub(super) fn merge_folders(env: &Env, hits: Vec<Hit>) -> Vec<FolderCandidate> {
    let norm_key = |p: &Path| norm_path(&p.to_string_lossy()).map(|s| key(&s));
    let home = norm_key(&env.home).unwrap_or_default();
    let roots: Vec<String> = [&env.parzi, &env.temp]
        .into_iter()
        .filter_map(|p| norm_key(p))
        .collect();
    let skip = |path: &str| {
        let k = key(path);
        let p = Path::new(path);
        p.parent().is_none()
            || k == home
            || roots
                .iter()
                .any(|r| k == *r || k.starts_with(&format!("{r}{MAIN_SEPARATOR}")))
            || p.components().any(|c| {
                matches!(c, Component::Normal(n) if {
                    let n = n.to_string_lossy();
                    n.starts_with('.') || n.eq_ignore_ascii_case("AppData")
                })
            })
    };
    let mut by: HashMap<String, FolderCandidate> = HashMap::new();
    for h in hits {
        let Some(path) = norm_path(&h.path) else {
            continue;
        };
        if skip(&path) {
            continue;
        }
        let f = by.entry(key(&path)).or_insert_with(|| FolderCandidate {
            name: last_segment(&path),
            path,
            sources: Vec::new(),
            last_used: None,
            exists: false,
        });
        if !f.sources.iter().any(|s| s == h.tool) {
            f.sources.push(h.tool.to_string());
        }
        f.last_used = f.last_used.max(h.at);
    }
    let mut out: Vec<FolderCandidate> = by.into_values().collect();
    out.sort_by(|a, b| {
        b.last_used
            .cmp(&a.last_used)
            .then_with(|| key(&a.path).cmp(&key(&b.path)))
    });
    out.truncate(MAX_FOLDERS);
    for f in &mut out {
        f.exists = Path::new(&f.path).is_dir();
        f.sources
            .sort_by_key(|s| TOOLS.iter().position(|(t, _)| *t == s.as_str()));
    }
    out
}

pub(super) fn local_scan(env: &Env) -> (Vec<ToolSource>, Vec<FolderCandidate>) {
    let (cands, mut hits) = gather(env);
    hits.extend(codex_hits(&env.home));
    hits.extend(opencode_hits(&env.home));
    let tools = TOOLS
        .iter()
        .map(|(id, name)| ToolSource {
            id: (*id).to_string(),
            name: (*name).to_string(),
            found: tool_dirs(&env.home, id).iter().any(|d| d.is_dir()),
            notes: cands
                .iter()
                .filter(|c| c.tool == *id)
                .map(|c| c.note.clone())
                .collect(),
        })
        .collect();
    (tools, merge_folders(env, hits))
}
