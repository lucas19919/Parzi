use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use parzi_core::brain::yaml_quote;

use super::scan::gather;
use super::{
    files_with, front_field, key, last_segment, norm_path, one_line, read_capped, safe_name,
    slugify, stem, strip_frontmatter, sub, tilde, unique_slug, Cand, Env, ImportReport, Place,
    NOTE_CAP,
};

fn project_index(vault: &Path, home: &Path) -> (HashMap<String, String>, HashSet<String>) {
    let mut index = HashMap::new();
    let mut used = HashSet::new();
    for p in files_with(&vault.join("projects"), "md") {
        let slug = stem(&p);
        used.insert(slug.to_lowercase());
        let folder = read_capped(&p, NOTE_CAP)
            .ok()
            .and_then(|t| front_field(&t, "folder"))
            .map(
                |f| match f.strip_prefix("~/").or_else(|| f.strip_prefix("~\\")) {
                    Some(rest) => sub(home, &rest.replace('\\', "/"))
                        .to_string_lossy()
                        .into_owned(),
                    None => f,
                },
            )
            .and_then(|f| norm_path(&f));
        if let Some(folder) = folder {
            index.entry(key(&folder)).or_insert(slug);
        }
    }
    (index, used)
}

fn write_file(p: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(p, text).map_err(|e| e.to_string())
}

fn ensure_project(
    vault: &Path,
    raw: &str,
    index: &mut HashMap<String, String>,
    used: &mut HashSet<String>,
) -> Result<String, String> {
    let path = norm_path(raw).ok_or("not an absolute folder path")?;
    let name = last_segment(&path);
    if Path::new(&path).parent().is_none() || name.is_empty() {
        return Err("a drive or root folder cannot be a project".into());
    }
    let k = key(&path);
    if index.contains_key(&k) {
        return Ok(k);
    }
    let slug = unique_slug(&slugify(&name), used);
    write_file(
        &vault.join("projects").join(format!("{slug}.md")),
        &format!(
            "---\ntitle: {}\nfolder: {}\n---\n\n# {}\n",
            yaml_quote(&name),
            yaml_quote(&path),
            one_line(&name)
        ),
    )?;
    used.insert(slug.clone());
    index.insert(k.clone(), slug);
    Ok(k)
}

fn write_note(
    env: &Env,
    vault: &Path,
    c: &Cand,
    index: &HashMap<String, String>,
) -> Result<(), String> {
    let src = Path::new(&c.note.source);
    let text = read_capped(src, NOTE_CAP)?;
    let folder = c.note.project_folder.as_deref();
    let linked = folder.and_then(|f| index.get(&key(f)));
    let dir = vault.join("imported").join(c.tool);
    let file = match &c.place {
        Place::Flat(name) => dir.join(safe_name(name)),
        Place::Skill(name) => dir.join("skills").join(format!("{}.md", safe_name(name))),
        Place::Memory(fallback, name) => {
            let group = linked
                .cloned()
                .or_else(|| folder.map(|f| slugify(&last_segment(f))))
                .unwrap_or_else(|| fallback.clone());
            dir.join("memory").join(group).join(safe_name(name))
        }
    };
    let projects = linked
        .map(|s| format!("projects: [{s}]\n"))
        .unwrap_or_default();
    let description = front_field(&text, "description")
        .map(|d| one_line(&d))
        .filter(|d| !d.is_empty())
        .map(|d| format!("description: {}\n", yaml_quote(&d)))
        .unwrap_or_default();
    let mut out = format!(
        "---\ntitle: {}\nsource: {}\n{description}{projects}---\n\n{}",
        yaml_quote(&c.note.title),
        yaml_quote(&format!("{}:{}", c.tool, tilde(src, &env.home))),
        strip_frontmatter(&text)
    );
    if !out.ends_with('\n') {
        out.push('\n');
    }
    write_file(&file, &out)
}

pub(super) fn import_with(env: &Env, notes: &[String], folders: &[String]) -> ImportReport {
    let vault = env.parzi.join("brain");
    let mut report = ImportReport::default();
    let (mut index, mut used) = project_index(&vault, &env.home);
    let mut done = HashSet::new();
    let plain = |path: &str| match last_segment(path) {
        n if n.is_empty() => path.to_string(),
        n => n,
    };
    for raw in folders {
        match ensure_project(&vault, raw, &mut index, &mut used) {
            Ok(k) => {
                if done.insert(k) {
                    report.projects += 1;
                }
            }
            Err(e) => report.skipped.push(format!("{}: {e}", plain(raw))),
        }
    }
    let (cands, _) = gather(env);
    for src in notes {
        let Some(c) = cands.iter().find(|c| c.note.source == *src) else {
            report
                .skipped
                .push(format!("{}: not one of the scanned notes", plain(src)));
            continue;
        };
        match write_note(env, &vault, c, &index) {
            Ok(()) => report.notes += 1,
            Err(e) => report.skipped.push(format!("{}: {e}", c.note.title)),
        }
    }
    report
}
