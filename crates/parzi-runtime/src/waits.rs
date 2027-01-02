//! What sessions wait for. Parzi does the watching and wakes the session, so no tool call has to
//! stay open: an agent's own time limit used to cut a long wait off.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use parzi_core::store::{SessionStatus, SessionStore};
use parzi_core::text::{clip, fold};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::shell::ShellRegistry;
use crate::terminal::{is_terminal_id, terminals};

mod github;
pub(crate) use github::{ci_target, pr_name, pr_target};

/// How much of a finished command's output comes with the news.
const TAIL: usize = 1_500;
const TICK: Duration = Duration::from_secs(1);
const GITHUB_EVERY: u64 = 20;
/// How long GitHub gets to list the first check of something just pushed.
const FIRST_CHECK_MS: u64 = 180_000;
/// Who a wait's news is from, for the window.
pub const FROM: &str = "wait";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrGoal {
    Merged,
    Checks,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Target {
    Shell { id: String },
    Session { id: String },
    Until { at: u64, secs: u64 },
    Pr { pr: String, goal: PrGoal },
    Run { id: String, repo: Option<String> },
    Commit { sha: String },
    Command { cmd: String, every: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Watch {
    pub(crate) id: String,
    pub(crate) session: String,
    /// What it waits for, in words that follow "Waiting for".
    pub(crate) label: String,
    pub(crate) cwd: PathBuf,
    pub(crate) targets: Vec<Target>,
    pub(crate) any: bool,
    pub(crate) since: u64,
    pub(crate) deadline: u64,
    /// How far it is: "3 of 5 checks done".
    #[serde(default)]
    pub(crate) note: String,
    /// Everything was looked at once, so a later failure to look is only the connection.
    #[serde(default)]
    pub(crate) looked: bool,
    /// The targets whose checks had failed before the wait began: that is no news.
    #[serde(default)]
    pub(crate) red: Vec<usize>,
    /// The call that asked is still open and hears for itself how it ends.
    #[serde(skip)]
    pub(crate) held: bool,
}

/// A wait as the window shows it.
#[derive(Debug, Clone, Serialize)]
pub struct WaitView {
    pub id: String,
    pub session: String,
    pub label: String,
    pub note: String,
    pub since: u64,
}

impl Watch {
    pub(crate) fn new(
        session: &str,
        label: String,
        cwd: PathBuf,
        targets: Vec<Target>,
        any: bool,
        timeout: Duration,
    ) -> Self {
        let since = parzi_core::now_ms();
        Self {
            id: format!("w-{}", uuid::Uuid::new_v4().simple()),
            session: session.into(),
            label,
            cwd,
            targets,
            any,
            since,
            deadline: since.saturating_add(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX)),
            note: String::new(),
            looked: false,
            red: vec![],
            held: false,
        }
    }

    /// A plain delay, for tests of what happens when a wait ends.
    #[doc(hidden)]
    pub fn delay(session: &str, wait: Duration) -> Self {
        let at = parzi_core::now_ms() + u64::try_from(wait.as_millis()).unwrap_or(0);
        let secs = wait.as_secs();
        let long = Duration::from_secs(3600);
        let targets = vec![Target::Until { at, secs }];
        Self::new(
            session,
            "a moment".into(),
            PathBuf::new(),
            targets,
            false,
            long,
        )
    }

    fn view(&self) -> WaitView {
        WaitView {
            id: self.id.clone(),
            session: self.session.clone(),
            label: self.label.clone(),
            note: self.note.clone(),
            since: self.since,
        }
    }
}

/// Every wait going on, each with what ends it early.
static LIVE: LazyLock<Mutex<Vec<(Watch, CancellationToken)>>> = LazyLock::new(Mutex::default);

fn live() -> std::sync::MutexGuard<'static, Vec<(Watch, CancellationToken)>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn all() -> Vec<WaitView> {
    live().iter().map(|(w, _)| w.view()).collect()
}

pub(crate) fn of(session: &str) -> Vec<WaitView> {
    all().into_iter().filter(|w| w.session == session).collect()
}

/// The session's turn is over but its work is not: it waits for something.
pub(crate) fn pending(session: &str) -> bool {
    live().iter().any(|(w, _)| w.session == session)
}

/// Starts keeping `watch`. A wait of the same session for the same things makes way for it.
pub(crate) fn keep(watch: &Watch) -> CancellationToken {
    let stop = CancellationToken::new();
    {
        let mut all = live();
        all.retain(|(w, old)| {
            let same = w.session == watch.session && w.targets == watch.targets;
            if same {
                old.cancel();
            }
            !same
        });
        all.push((watch.clone(), stop.clone()));
    }
    save(&watch.session);
    stop
}

pub(crate) fn note(id: &str, text: &str) {
    if let Some((w, _)) = live().iter_mut().find(|(w, _)| w.id == id) {
        w.note = text.to_string();
    }
}

/// The call that asked has gone on: from now the session is told.
pub(crate) fn let_go(id: &str) {
    if let Some((w, _)) = live().iter_mut().find(|(w, _)| w.id == id) {
        w.held = false;
    }
}

/// Keeps what the first look found, for the watch to go on with after a restart.
fn first_look(id: &str, red: Vec<usize>) {
    let session = {
        let mut all = live();
        let Some((w, _)) = all.iter_mut().find(|(w, _)| w.id == id) else {
            return;
        };
        w.looked = true;
        w.red = red;
        w.session.clone()
    };
    save(&session);
}

/// Ends one wait; gives back what it was, or nothing when it had ended already.
pub(crate) fn end(id: &str) -> Option<Watch> {
    let gone = {
        let mut all = live();
        let at = all.iter().position(|(w, _)| w.id == id)?;
        all.remove(at)
    };
    gone.1.cancel();
    save(&gone.0.session);
    Some(gone.0)
}

/// Ends all of a session's waits; whether there were any.
pub(crate) fn end_all(session: &str) -> bool {
    let ids: Vec<String> = of(session).into_iter().map(|w| w.id).collect();
    ids.iter().filter_map(|id| end(id)).count() > 0
}

fn file(session: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(session).ok()?;
    let dir = parzi_core::paths::sessions_dir().ok()?.join(session);
    dir.is_dir().then(|| dir.join("waits.json"))
}

/// Writes down what a session waits for, so closing Parzi loses none of it.
fn save(session: &str) {
    let Some(path) = file(session) else {
        return;
    };
    let mine: Vec<Watch> = live()
        .iter()
        .filter(|(w, _)| w.session == session)
        .map(|(w, _)| w.clone())
        .collect();
    let saved = if mine.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        serde_json::to_vec(&mine)
            .map_err(std::io::Error::other)
            .and_then(|raw| std::fs::write(&path, raw))
    };
    if let Err(e) = saved {
        tracing::warn!("waits of {session} not saved: {e}");
    }
}

/// What a session was waiting for when Parzi closed.
pub(crate) fn saved(session: &str) -> Vec<Watch> {
    file(session)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// One look at a target.
enum Seen {
    Done(String),
    /// Not yet, and how far it is, if there is anything to say.
    Going(String),
    /// It could not be looked at.
    Blind(String),
}

struct Going<'a> {
    target: &'a Target,
    next: u64,
    looked: bool,
    done: Option<String>,
    note: String,
    /// A pull request whose checks had failed before the wait began: that is no news.
    failed_before: bool,
}

pub(crate) struct Eyes {
    pub(crate) store: SessionStore,
    pub(crate) shell: Option<Arc<ShellRegistry>>,
    pub(crate) session: String,
    pub(crate) cwd: PathBuf,
}

impl Eyes {
    fn shell_now(&self, id: &str) -> Seen {
        let ended = |how: String, tail: &str| {
            let tail = last_chars(tail, TAIL);
            let gap = if tail.is_empty() { "" } else { "\n" };
            Seen::Done(format!("shell {id}: {how}{gap}{tail}"))
        };
        let done = |exit: Option<i32>| match exit {
            Some(c) => format!("done (exit {c})"),
            None => "done (no exit code)".into(),
        };
        let gone = || Seen::Done(format!("shell {id}: unknown here, dropped from the watch"));
        if is_terminal_id(id) {
            let Some(t) = terminals()
                .info(id)
                .filter(|t| t.session.as_deref() == Some(self.session.as_str()))
            else {
                return gone();
            };
            if t.running {
                return Seen::Going(t.waiting.map_or(String::new(), |_| "needs you".into()));
            }
            terminals().mark_told(id);
            return ended(
                done(t.exit),
                &terminals().text(id, TAIL).unwrap_or_default(),
            );
        }
        match self.shell.as_ref().and_then(|s| s.logs(id, 0, TAIL)) {
            Some(t) if t.running => Seen::Going(String::new()),
            Some(t) => ended(done(t.exit), &t.text),
            None => {
                let was = ShellRegistry::new(&self.session).left_behind(id, TAIL);
                was.map_or_else(gone, |tail| {
                    ended("it ended when Parzi was closed".into(), &tail)
                })
            }
        }
    }

    fn session_now(&self, id: &str) -> Seen {
        let Ok(m) = self.store.get(id) else {
            return Seen::Done(format!(
                "session {id}: unknown here, dropped from the watch"
            ));
        };
        let over = matches!(
            m.status,
            SessionStatus::Idle | SessionStatus::Done | SessionStatus::Killed
        );
        if !over {
            return Seen::Going(String::new());
        }
        if let Some(w) = of(id).first() {
            return Seen::Going(format!("it waits for {}", w.label));
        }
        Seen::Done(format!(
            "session {id}: {} (\"{}\")",
            m.status.word(),
            clip(&fold(&m.title), 80)
        ))
    }

    async fn command_now(&self, cmd: &str) -> Seen {
        let Some(shell) = &self.shell else {
            return Seen::Done(format!(
                "`{}`: no longer run, because Parzi was closed; wait for it again if it still matters",
                clip(&fold(cmd), 80)
            ));
        };
        match shell.probe(cmd, &self.cwd).await {
            Ok((Some(0), text)) => Seen::Done(format!(
                "`{}` succeeded\n{}",
                clip(&fold(cmd), 80),
                last_chars(&text, TAIL)
            )),
            Ok((_, text)) => {
                let last = text.lines().rev().find(|l| !l.trim().is_empty());
                Seen::Going(clip(&fold(last.unwrap_or("")), 80))
            }
            Err(e) => Seen::Blind(format!("cannot run `{}`: {e}", clip(&fold(cmd), 80))),
        }
    }

    async fn look(&self, g: &mut Going<'_>, since: u64) -> Seen {
        let waited = parzi_core::now_ms().saturating_sub(since);
        match g.target {
            Target::Shell { id } => self.shell_now(id),
            Target::Session { id } => self.session_now(id),
            Target::Until { at, secs } if parzi_core::now_ms() >= *at => {
                Seen::Done(format!("waited {secs}s"))
            }
            Target::Until { .. } => Seen::Going(String::new()),
            Target::Pr { pr, goal } => match github::pull_request(&self.cwd, pr).await {
                Ok(v) => {
                    if !g.looked {
                        g.failed_before = github::failed_for_good(&v);
                    }
                    github::pr_seen(&v, *goal, g.failed_before, waited)
                }
                Err(e) => Seen::Blind(e),
            },
            Target::Run { id, repo } => match github::run(&self.cwd, id, repo.as_deref()).await {
                Ok(v) => github::run_seen(&v),
                Err(e) => Seen::Blind(e),
            },
            Target::Commit { sha } => match github::runs_of(&self.cwd, sha).await {
                Ok(v) => github::runs_seen(&v, sha, waited),
                Err(e) => Seen::Blind(e),
            },
            Target::Command { cmd, .. } => self.command_now(cmd).await,
        }
    }

    /// Looks until everything watched is over (with `any`, the first thing) or time is up. False
    /// when something could not be watched at all.
    pub(crate) async fn watch(&self, w: &Watch, mut on_note: impl FnMut(&str)) -> (bool, String) {
        let mut going: Vec<Going> = w
            .targets
            .iter()
            .enumerate()
            .map(|(i, target)| Going {
                target,
                next: 0,
                looked: w.looked,
                done: None,
                note: String::new(),
                failed_before: w.red.contains(&i),
            })
            .collect();
        let mut said = w.note.clone();
        let mut ok = true;
        let mut first = !w.looked;
        loop {
            for g in &mut going {
                if g.done.is_some() || parzi_core::now_ms() < g.next {
                    continue;
                }
                match self.look(g, w.since).await {
                    Seen::Done(how) => g.done = Some(how),
                    Seen::Going(note) => g.note = note,
                    // Never seen: say so now. Later it is only the connection, so keep looking.
                    Seen::Blind(why) if !g.looked => {
                        g.done = Some(why);
                        ok = false;
                    }
                    Seen::Blind(why) => {
                        tracing::info!("a wait of {} looked in vain: {why}", w.session);
                        g.note = "can't be reached right now, still trying".into();
                    }
                }
                g.looked = true;
                g.next = parzi_core::now_ms() + 1_000 * every(g.target);
            }
            if std::mem::take(&mut first) {
                let red = going.iter().enumerate();
                let red = red.filter(|(_, g)| g.failed_before).map(|(i, _)| i);
                first_look(&w.id, red.collect());
            }
            let over = going.iter().filter(|g| g.done.is_some()).count();
            let finished = over == going.len() || (w.any && over > 0);
            if finished || parzi_core::now_ms() >= w.deadline {
                return (ok, report(&going, finished, w));
            }
            let notes: Vec<&str> = going
                .iter()
                .filter(|g| g.done.is_none() && !g.note.is_empty())
                .map(|g| g.note.as_str())
                .collect();
            let count = if going.len() > 1 && over > 0 {
                format!("{over} of {} done", going.len())
            } else {
                String::new()
            };
            let now = std::iter::once(count.as_str())
                .chain(notes)
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if now != said {
                on_note(&now);
                said = now;
            }
            tokio::time::sleep(TICK).await;
        }
    }
}

/// Seconds between two looks.
fn every(t: &Target) -> u64 {
    match t {
        Target::Shell { .. } | Target::Session { .. } | Target::Until { .. } => 1,
        Target::Pr { .. } | Target::Run { .. } | Target::Commit { .. } => GITHUB_EVERY,
        Target::Command { every, .. } => *every,
    }
}

/// What a target is called in a report.
fn name(t: &Target) -> String {
    match t {
        Target::Shell { id } => format!("shell {id}"),
        Target::Session { id } => format!("session {id}"),
        Target::Until { secs, .. } => format!("the {secs}s delay"),
        Target::Pr { pr, .. } => github::pr_name(pr),
        Target::Run { id, .. } => format!("CI run {id}"),
        Target::Commit { sha } => format!("CI on {}", clip(sha, 9)),
        Target::Command { cmd, .. } => format!("`{}`", clip(&fold(cmd), 80)),
    }
}

fn report(going: &[Going], finished: bool, w: &Watch) -> String {
    let mut lines = Vec::new();
    if !finished {
        let secs = w.deadline.saturating_sub(w.since) / 1000;
        lines.push(format!("timed out after {secs}s"));
    }
    lines.extend(going.iter().filter_map(|g| g.done.clone()));
    for g in going.iter().filter(|g| g.done.is_none()) {
        let note = if g.note.is_empty() {
            String::new()
        } else {
            format!(" ({})", g.note)
        };
        lines.push(format!("{}: still going{note}", name(g.target)));
    }
    lines.join("\n")
}

fn last_chars(text: &str, n: usize) -> &str {
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(n);
    let at = text.char_indices().nth(skip).map_or(0, |(i, _)| i);
    text[at..].trim_start()
}

/// Runs a program without a window; its output, or its last words when it failed.
async fn quiet(cwd: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let Some(exe) = parzi_providers::process::which(program) else {
        return Err(if program == "gh" {
            "this needs the GitHub CLI (gh), which isn't installed".into()
        } else {
            format!("{program} isn't installed")
        });
    };
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| format!("{program} did not answer"))?
        .map_err(|e| format!("{program} did not run: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    Err(format!("{program}: {}", clip(line.trim(), 300)))
}

#[cfg(test)]
mod tests;
