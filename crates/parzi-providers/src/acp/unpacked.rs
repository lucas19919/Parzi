//! An unpacked copy of an agent that ships as one packed program.
//!
//! Antigravity's server for Windows is a PyInstaller file: each start first
//! unpacks 8,000 files (330 MB) into the temp folder, which is most of the
//! time it takes to start. PyInstaller's starter skips that when it is told
//! where an unpacked copy is, as it tells its own second half. So Parzi has
//! the program unpack itself once, in the background, and starts it from
//! there. A copy counts only after the agent has answered from it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use super::Acp;

/// The start that led here, and the turn after it, go first.
const LATER: Duration = Duration::from_secs(60);

static MAKING: AtomicBool = AtomicBool::new(false);

fn root(agent: &str) -> Option<PathBuf> {
    let dir = parzi_core::paths::parzi_dir().ok()?.join("tmp");
    Some(dir.join(format!("{agent}-copy")))
}

/// Names one build of the program: a reinstall gets a copy of its own. Short,
/// as the files inside have long names and Windows stops at 260 characters.
fn key(program: &Path) -> Option<String> {
    let meta = std::fs::metadata(program).ok()?;
    let at = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{:x}", meta.len().rotate_left(20) ^ at.as_secs()))
}

/// Holds the copy's folder once the agent answered from it, or nothing when
/// it would not.
fn note(root: &Path, key: &str) -> PathBuf {
    root.join(format!("{key}.ok"))
}

fn ready_in(root: &Path, key: &str) -> Option<PathBuf> {
    let name = std::fs::read_to_string(note(root, key)).ok()?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let dir = root.join(key).join(name);
    dir.is_dir().then_some(dir)
}

/// The one folder the program unpacked itself into.
fn unpacked_in(dir: &Path) -> Option<PathBuf> {
    let mut found = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("_MEI"))
        .map(|e| e.path());
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

fn starts_from(program: &Path, dir: &Path) -> Vec<(String, String)> {
    let text = |p: &Path| p.display().to_string();
    vec![
        ("_PYI_ARCHIVE_FILE".into(), text(program)),
        ("_PYI_APPLICATION_HOME_DIR".into(), text(dir)),
        ("_PYI_PARENT_PROCESS_LEVEL".into(), "0".into()),
    ]
}

/// What starts `program` from its unpacked copy, when there is one.
pub(super) fn env(agent: &str, program: &Path) -> Option<Vec<(String, String)>> {
    let dir = ready_in(&root(agent)?, &key(program)?)?;
    Some(starts_from(program, &dir))
}

/// The copy did not start: it is made again.
pub(super) fn forget(agent: &str, program: &Path) {
    if let (Some(root), Some(key)) = (root(agent), key(program)) {
        let _ = std::fs::remove_file(note(&root, &key));
    }
}

/// Clears what earlier builds and a copy cut short left, and gives this build
/// an empty folder.
fn make_room(root: &Path, key: &str) -> std::io::Result<PathBuf> {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = e.path();
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
    let dir = root.join(key);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Makes the copy in the background, unless there is one or this build has
/// shown it cannot start from one.
pub(super) fn make(acp: Acp, program: PathBuf) {
    if !cfg!(windows) || cfg!(test) || MAKING.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(LATER).await;
        if let Err(why) = unpack(&acp, &program).await {
            tracing::warn!(provider = acp.agent.id, "no unpacked copy: {why}");
        }
        MAKING.store(false, Ordering::SeqCst);
    });
}

pub(super) async fn unpack(acp: &Acp, program: &Path) -> Result<(), String> {
    let (root, key) = root(acp.agent.id)
        .zip(key(program))
        .ok_or("the program cannot be read")?;
    if note(&root, &key).is_file() {
        return Ok(());
    }
    let started = std::time::Instant::now();
    let dir = {
        let (root, key) = (root.clone(), key.clone());
        tokio::task::spawn_blocking(move || make_room(&root, &key))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?
    };
    let here = std::env::temp_dir();
    let tmp = dir.display().to_string();
    let temp = vec![("TEMP".to_string(), tmp.clone()), ("TMP".to_string(), tmp)];
    // Killed, not closed: a program that ends by itself takes its files along.
    let mut conn = acp
        .start(program, &here, temp)
        .await
        .map_err(|e| e.message().to_string())?;
    conn.proc.kill().await;
    let copy = unpacked_in(&dir).ok_or("it unpacked nothing")?;
    let answer = acp.start(program, &here, starts_from(program, &copy)).await;
    let name = match answer {
        Ok(mut conn) => {
            conn.proc.kill().await;
            copy.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        }
        Err(_) => String::new(),
    };
    std::fs::write(note(&root, &key), &name).map_err(|e| e.to_string())?;
    if name.is_empty() {
        return Err("it does not start from one".into());
    }
    tracing::info!(
        provider = acp.agent.id,
        took_ms = started.elapsed().as_millis() as u64,
        "unpacked copy ready"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_counts_once_the_agent_answered_from_it() {
        let root = std::env::temp_dir().join(format!("parzi-unpacked-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("old-build").join("_MEI1")).unwrap();
        std::fs::write(note(&root, "old-build"), "_MEI1").unwrap();
        assert!(ready_in(&root, "old-build").is_some());

        let dir = make_room(&root, "new-build").unwrap();
        assert!(!root.join("old-build").exists(), "an old build's copy goes");
        assert_eq!(ready_in(&root, "old-build"), None);
        assert_eq!(unpacked_in(&dir), None);

        let copy = dir.join("_MEI2");
        std::fs::create_dir_all(&copy).unwrap();
        assert_eq!(unpacked_in(&dir).as_deref(), Some(&*copy));
        assert_eq!(ready_in(&root, "new-build"), None, "nobody tried it yet");

        std::fs::write(note(&root, "new-build"), "").unwrap();
        assert_eq!(ready_in(&root, "new-build"), None, "it would not start");
        std::fs::write(note(&root, "new-build"), "_MEI2").unwrap();
        assert_eq!(ready_in(&root, "new-build").as_deref(), Some(&*copy));

        std::fs::remove_dir_all(&copy).unwrap();
        assert_eq!(ready_in(&root, "new-build"), None, "somebody deleted it");
        let _ = std::fs::remove_dir_all(&root);
    }
}
