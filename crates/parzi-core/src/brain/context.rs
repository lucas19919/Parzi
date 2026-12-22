//! The context a session gets: pinned notes in full, the rest listed.

use std::collections::{HashMap, HashSet};

use super::note::Note;
use super::{BrainContext, Project, CONTEXT_CAP, CONTEXT_HEAD, MAX_LISTED, ON_DEMAND};

pub(super) fn assemble(notes: &[Note], project: Option<Project>) -> Option<BrainContext> {
    let by_path: HashMap<&str, &Note> = notes
        .iter()
        .filter(|n| n.meta.conflict_of.is_none())
        .map(|n| (n.meta.path.as_str(), n))
        .collect();
    let home = project
        .as_ref()
        .and_then(|p| by_path.get(p.note.as_str()).copied());
    let mut mapped: Vec<&Note> = project
        .iter()
        .flat_map(|p| &p.notes)
        .filter_map(|p| by_path.get(p.as_str()).copied())
        .collect();
    let taken: HashSet<&str> = mapped
        .iter()
        .chain(&home)
        .map(|n| n.meta.path.as_str())
        .collect();
    let mut everywhere: Vec<&Note> = notes
        .iter()
        .filter(|n| n.meta.conflict_of.is_none() && n.meta.everywhere())
        .filter(|n| !taken.contains(n.meta.path.as_str()))
        .collect();
    if project.is_none() && everywhere.is_empty() {
        return None;
    }
    let by_title = |n: &&Note| (n.meta.title.to_lowercase(), n.meta.path.clone());
    mapped.sort_by_cached_key(by_title);
    everywhere.sort_by_cached_key(by_title);
    let mut text = CONTEXT_HEAD.to_string();
    if let Some(p) = &project {
        text.push_str(&format!(
            "\n\n## Project: {}\nFolder: {}",
            p.title, p.folder
        ));
        if let Some(h) = home.filter(|h| !h.body.is_empty()) {
            text.push_str("\n\n");
            text.push_str(&truncated(&h.body, CONTEXT_CAP / 2));
        }
    }
    let mut chars = text.chars().count();
    let order: Vec<&Note> = mapped.into_iter().chain(everywhere).collect();
    let reserve = ON_DEMAND.len() + more_line(order.len()).chars().count();
    let (mut attached, mut overflow, mut rest) = (vec![], vec![], vec![]);
    for n in order {
        if !n.meta.pinned {
            rest.push(n);
            continue;
        }
        let mut section = format!("\n\n## {} ({})", n.meta.title, n.meta.path);
        if !n.body.is_empty() {
            section.push_str("\n\n");
            section.push_str(&n.body);
        }
        let len = section.chars().count();
        if chars + len + reserve <= CONTEXT_CAP {
            text.push_str(&section);
            chars += len;
            attached.push(n.meta.path.clone());
        } else {
            overflow.push(n);
        }
    }
    let listed: Vec<&Note> = overflow.iter().chain(&rest).copied().collect();
    if !listed.is_empty() {
        text.push_str(ON_DEMAND);
        chars += ON_DEMAND.len();
        let mut shown = 0;
        for (i, n) in listed.iter().take(MAX_LISTED).enumerate() {
            let line = demand_line(n, i < overflow.len());
            let after = match listed.len() - i - 1 {
                0 => 0,
                left => more_line(left).chars().count(),
            };
            let len = line.chars().count();
            if chars + len + after > CONTEXT_CAP {
                break;
            }
            text.push_str(&line);
            chars += len;
            shown += 1;
        }
        if listed.len() > shown {
            text.push_str(&more_line(listed.len() - shown));
        }
    }
    let paths =
        |list: &[&Note]| -> Vec<String> { list.iter().map(|n| n.meta.path.clone()).collect() };
    let chars = text.chars().count();
    Some(BrainContext {
        project,
        text,
        attached,
        listed: paths(&listed),
        overflow: paths(&overflow),
        chars,
        tokens: chars.div_ceil(4),
    })
}

fn demand_line(n: &Note, pinned: bool) -> String {
    let mut line = format!("\n- {} — {}", n.meta.path, n.meta.title);
    if pinned {
        line.push_str(" (pinned, too long to include in full)");
    }
    if !n.meta.summary.is_empty() {
        line.push_str(": ");
        line.push_str(&n.meta.summary);
    }
    line
}

fn more_line(left: usize) -> String {
    format!("\n- …and {left} more (brain_search)")
}

fn truncated(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => format!("{}\n…(truncated)", &text[..i]),
        None => text.to_string(),
    }
}
