use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Default, serde::Serialize)]
pub struct Branches {
    pub current: String,
    pub all: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WorktreeEntry {
    pub path: String,
    pub branch: String,
    pub current: bool,
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("git did not run: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The branch `dir` is on, read without starting git; "HEAD" when on none, empty outside a
/// repository. `None` when only git can tell.
pub fn branch_on_disk(dir: &Path) -> Option<String> {
    let Some((root, dot)) = dir
        .ancestors()
        .map(|d| (d, d.join(".git")))
        .find(|(_, g)| g.exists())
    else {
        return Some(String::new());
    };
    let home = if dot.is_dir() {
        dot
    } else {
        let text = std::fs::read_to_string(&dot).ok()?;
        root.join(text.strip_prefix("gitdir:")?.trim())
    };
    let head = std::fs::read_to_string(home.join("HEAD")).ok()?;
    match head.trim().strip_prefix("ref: refs/heads/") {
        Some(".invalid") => None,
        Some(name) => Some(name.to_string()),
        None => Some("HEAD".into()),
    }
}

pub fn branches(dir: &Path) -> Branches {
    let current = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    let all = git(
        dir,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )
    .map(|out| {
        out.lines()
            .map(str::to_string)
            .filter(|b| !b.is_empty())
            .collect()
    })
    .unwrap_or_default();
    Branches { current, all }
}

pub fn list_worktrees(dir: &Path) -> Vec<WorktreeEntry> {
    let Ok(out) = git(dir, &["worktree", "list", "--porcelain"]) else {
        return vec![];
    };
    let top_canon = git(dir, &["rev-parse", "--show-toplevel"])
        .ok()
        .and_then(|p| PathBuf::from(p).canonicalize().ok());
    let mut entries = Vec::new();
    let mut cur_path: Option<String> = None;
    let mut cur_branch = String::new();
    let flush = |entries: &mut Vec<WorktreeEntry>, path: Option<String>, branch: String| {
        if let Some(p) = path {
            let p_canon = PathBuf::from(&p).canonicalize().ok();
            let is_cur = match (&top_canon, &p_canon) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            entries.push(WorktreeEntry {
                path: p,
                branch: if branch.is_empty() {
                    "detached".into()
                } else {
                    branch
                },
                current: is_cur,
            });
        }
    };
    for line in out.lines() {
        if line.trim().is_empty() {
            flush(
                &mut entries,
                cur_path.take(),
                std::mem::take(&mut cur_branch),
            );
        } else if let Some(rest) = line.strip_prefix("worktree ") {
            cur_path = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("branch ") {
            let r = rest.trim();
            cur_branch = r.strip_prefix("refs/heads/").unwrap_or(r).to_string();
        }
    }
    flush(&mut entries, cur_path.take(), cur_branch);
    entries
}

pub fn switch_branch(dir: &Path, branch: &str) -> Result<String, String> {
    let name = branch.trim();
    if name.is_empty()
        || name.starts_with('-')
        || name.contains("..")
        || name.chars().any(char::is_control)
    {
        return Err("Invalid branch name.".into());
    }
    let dirty = git(dir, &["status", "--porcelain"]).is_ok_and(|s| !s.is_empty());
    if dirty {
        return Err(
            "Working tree has uncommitted changes — commit, stash, or create a new worktree instead."
                .into(),
        );
    }
    git(dir, &["checkout", name]).map_err(|e| format!("Could not switch to {name}: {e}"))?;
    Ok(branches(dir).current)
}

pub fn root() -> Result<PathBuf, String> {
    Ok(parzi_core::paths::parzi_dir()
        .map_err(|e| e.to_string())?
        .join("worktrees"))
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace().take(5) {
        let w: String = word
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if w.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&w);
        if out.len() >= 30 {
            break;
        }
    }
    if out.is_empty() {
        "session".into()
    } else {
        out.chars()
            .take(30)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    }
}

pub fn create(repo: &Path, base: &str, about: &str) -> Result<PathBuf, String> {
    create_in(&root()?, repo, base, about)
}

fn create_in(root: &Path, repo: &Path, base: &str, about: &str) -> Result<PathBuf, String> {
    let top = PathBuf::from(
        git(repo, &["rev-parse", "--show-toplevel"])
            .map_err(|_| format!("{} is not a git repository", repo.display()))?,
    );
    let repo_name = top
        .file_name()
        .map_or_else(|| "repo".into(), |n| n.to_string_lossy().to_string());
    let tag = &uuid::Uuid::new_v4().simple().to_string()[..4];
    let name = format!("{}-{tag}", slug(about));
    let branch = format!("parzi/{name}");
    let dir = root.join(&repo_name).join(&name);
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let dir_s = dir.display().to_string();
    git(&top, &["worktree", "add", "-b", &branch, &dir_s, base])
        .map_err(|e| format!("could not make a worktree from {base}: {e}"))?;
    Ok(dir)
}

pub fn remove(dir: &Path) -> Option<String> {
    remove_in(&root().ok()?, dir)
}

fn remove_in(root: &Path, dir: &Path) -> Option<String> {
    let inside = dir
        .canonicalize()
        .ok()
        .zip(root.canonicalize().ok())
        .is_some_and(|(d, r)| d.starts_with(r));
    if !inside {
        return None;
    }
    let dirty = git(dir, &["status", "--porcelain"]).map_or(true, |s| !s.is_empty());
    if dirty {
        return Some(format!(
            "kept {}: it has uncommitted changes",
            dir.display()
        ));
    }
    let common = git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()?;
    let main = Path::new(&common).parent()?.to_path_buf();
    let dir_s = dir.display().to_string();
    let mut tried = git(&main, &["worktree", "remove", &dir_s]);
    if tried.is_err() && dir.exists() {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        tried = git(&main, &["worktree", "remove", "--force", &dir_s]).or_else(|e| {
            std::fs::remove_dir(dir)
                .map(|()| String::new())
                .map_err(|_| e)
        });
        let _ = git(&main, &["worktree", "prune"]);
    }
    match tried {
        Ok(_) => None,
        Err(e) => Some(format!("could not remove {}: {e}", dir.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_short_lowercase_words() {
        assert_eq!(
            slug("Fix the Composer freeze, please!"),
            "fix-the-composer-freeze-please"
        );
        assert_eq!(slug("   "), "session");
        assert!(slug(&"word ".repeat(20)).len() <= 30);
    }

    #[test]
    fn the_branch_is_read_without_git() {
        let base = std::env::temp_dir().join(format!("parzi-br-{}", uuid::Uuid::new_v4().simple()));
        let (repo, tree) = (base.join("repo"), base.join("tree"));
        let kept = repo.join(".git").join("worktrees").join("tree");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/fix/tabs\n").unwrap();
        std::fs::write(kept.join("HEAD"), "0123456789abcdef\n").unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", kept.display())).unwrap();
        assert_eq!(
            branch_on_disk(&repo.join("src")).as_deref(),
            Some("fix/tabs")
        );
        assert_eq!(branch_on_disk(&tree).as_deref(), Some("HEAD"));
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/.invalid\n").unwrap();
        assert_eq!(branch_on_disk(&repo), None);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_worktree_comes_and_goes_and_keeps_your_checkout() {
        let base = std::env::temp_dir().join(format!("parzi-wt-{}", uuid::Uuid::new_v4().simple()));
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let root = base.join("worktrees");
        std::fs::create_dir_all(&root).unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec![
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "one",
            ],
        ] {
            git(&repo, &args).unwrap();
        }
        let b = branches(&repo);
        assert_eq!(
            (b.current.as_str(), b.all.clone()),
            ("main", vec!["main".to_string()])
        );
        let wt = create_in(&root, &repo, "main", "Try the slate accent").unwrap();
        assert!(wt.join(".git").exists(), "a checkout of its own");
        assert!(branches(&wt)
            .current
            .starts_with("parzi/try-the-slate-accent-"));
        assert_eq!(
            branches(&repo).current,
            "main",
            "your checkout is untouched"
        );
        let listed = list_worktrees(&repo);
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().any(|w| w.current && w.branch == "main"));
        assert!(listed
            .iter()
            .any(|w| !w.current && w.branch.starts_with("parzi/try-the-slate-accent-")));
        git(&repo, &["branch", "feature-test"]).unwrap();
        assert_eq!(
            switch_branch(&repo, "feature-test").unwrap(),
            "feature-test"
        );
        assert_eq!(switch_branch(&repo, "main").unwrap(), "main");
        assert!(switch_branch(&repo, "-bad").is_err());
        assert_eq!(remove_in(&root, &wt), None);
        assert!(!wt.exists(), "gone with its last session");
        assert_eq!(remove_in(&root, &repo), None, "never a folder of yours");
        assert!(repo.exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
