//! The agent's own log, read while a turn waits, for a failed model call it
//! logged but never reported.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// OpenCode can log a failed model call, such as a used-up quota, and then wait
/// with nothing on the protocol and no answer to the prompt. Its log is the only
/// place that says why, so a turn reads it. A call it retries moves on in the
/// log, so only an error that stays the session's last word counts.
pub(super) struct LoggedFailure {
    path: PathBuf,
    sid: String,
    pub(super) next: tokio::time::Instant,
    pub(super) seen: Option<(String, tokio::time::Instant)>,
}

const LOG_CHECK_EVERY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 15_000 });
pub(super) const LOG_STUCK_AFTER: Duration =
    Duration::from_millis(if cfg!(test) { 60 } else { 60_000 });
const LOG_TAIL: u64 = 256 * 1024;

impl LoggedFailure {
    pub(super) fn new(path: PathBuf, sid: &str) -> Self {
        Self {
            path,
            sid: sid.to_string(),
            next: tokio::time::Instant::now() + LOG_CHECK_EVERY,
            seen: None,
        }
    }

    pub(super) async fn check(&mut self) -> Option<String> {
        self.next = tokio::time::Instant::now() + LOG_CHECK_EVERY;
        let (path, sid) = (self.path.clone(), self.sid.clone());
        let last = tokio::task::spawn_blocking(move || last_log_line(&path, &sid))
            .await
            .ok()
            .flatten();
        let Some((line, error)) = last.and_then(|l| logged_error(&l).map(|e| (l, e))) else {
            self.seen = None;
            return None;
        };
        match &self.seen {
            Some((old, since)) if *old == line => {
                (since.elapsed() >= LOG_STUCK_AFTER).then_some(error)
            }
            _ => {
                self.seen = Some((line, tokio::time::Instant::now()));
                None
            }
        }
    }
}

/// The session's last line, leaving out its side job of naming the session.
pub(super) fn last_log_line(path: &Path, sid: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL)))
        .ok()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    let tag = format!("session.id={sid}");
    String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .find(|l| l.contains(&tag) && !l.contains(" small=true "))
        .map(str::to_string)
}

pub(super) fn logged_error(line: &str) -> Option<String> {
    if !line.contains(r#"message="stream error""#) {
        return None;
    }
    let text = line
        .split_once(r#"error.error=""#)
        .map_or("", |(_, t)| t.split("\" ").next().unwrap_or(t))
        .trim_end_matches('"');
    let text = text
        .split_once(": ")
        .filter(|(kind, _)| kind.ends_with("Error"))
        .map_or(text, |(_, message)| message)
        .replace("\\\"", "\"");
    Some(if text.is_empty() {
        "its model call failed and it is not saying why".to_string()
    } else {
        text
    })
}
