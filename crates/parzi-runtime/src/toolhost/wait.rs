//! `wait`: hands what the agent waits for to Parzi, which wakes the session with the outcome.

use std::path::PathBuf;
use std::time::Duration;

use parzi_core::text::{clip, fold};
use serde_json::Value;

use super::calls::command_text;
use super::paths::SECRET_FILE;
use super::ToolHost;
use crate::terminal::terminals;
use crate::tools::{bool_arg, int_arg, ApprovalMode};
use crate::waits::{ci_target, pr_name, pr_target, Eyes, PrGoal, Target, Watch};

/// How long the call itself stays open: agents cut one off at a minute.
const INLINE: Duration = Duration::from_secs(45);
const LONGEST: Duration = Duration::from_secs(7 * 24 * 3600);
const USUAL: Duration = Duration::from_secs(24 * 3600);
/// Where nobody can wake the session, the call has to stay open.
const LONGEST_OPEN: Duration = Duration::from_secs(600);
const EVERY: u64 = 30;

const NOTHING: &str = "wait needs something to wait for: `pr` (a pull request to merge), `ci` (a run, commit or branch), `cmd` (a command to succeed), `shells`, `sessions` or `seconds`";

/// Ids as a list, or as one string with commas.
fn ids(args: &Value, key: &str) -> Vec<String> {
    let mut out: Vec<String> = match args.get(key) {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(s)) => s.split(',').collect(),
        _ => vec![],
    }
    .into_iter()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(str::to_string)
    .collect();
    out.sort();
    out.dedup();
    out
}

/// A value agents give as text, a number or true.
fn word(args: &Value, key: &str) -> Option<String> {
    match args.get(key)? {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(true) => Some("true".into()),
        _ => None,
    }
}

/// The agent's own words for it, to follow "Waiting for".
fn asked_label(args: &Value) -> Option<String> {
    let said = clip(&fold(args.get("for").and_then(Value::as_str)?), 80);
    let lower = said.to_ascii_lowercase();
    let cut = ["waiting for ", "wait for ", "for "]
        .iter()
        .find(|p| lower.starts_with(**p))
        .map_or(0, |p| p.len());
    let said = said[cut..].trim_end_matches(['.', '…']).trim().to_string();
    (!said.is_empty()).then_some(said)
}

fn span(secs: u64) -> String {
    match secs {
        0..=119 => format!("{secs} seconds"),
        120..=7199 => format!("{} minutes", secs / 60),
        _ => format!("{} hours", secs / 3600),
    }
}

impl ToolHost {
    fn target_label(&self, t: &Target) -> String {
        match t {
            Target::Shell { id } => {
                let jobs = self.p.shell.jobs();
                let cmd = jobs.iter().find(|j| j.id == *id).map(|j| j.cmd.clone());
                let title = || terminals().info(id).map(|t| t.title);
                let what = cmd.or_else(title).unwrap_or_else(|| id.clone());
                format!("`{}`", clip(&fold(&what), 60))
            }
            Target::Session { id } => match self.p.store.get(id) {
                Ok(m) => format!("\"{}\"", clip(&fold(&m.title), 60)),
                Err(_) => "a session".into(),
            },
            Target::Until { secs, .. } => span(*secs),
            Target::Pr { pr, goal } => match goal {
                PrGoal::Merged => format!("{} to merge", pr_name(pr)),
                PrGoal::Checks => format!("the checks on {}", pr_name(pr)),
            },
            Target::Run { id, .. } => format!("CI run {id}"),
            Target::Commit { sha } => format!("CI on {}", clip(sha, 9)),
            Target::Command { cmd, .. } => format!("`{}` to succeed", clip(&fold(cmd), 60)),
        }
    }

    /// The command is run many times over on one yes.
    async fn command_target(&self, id: &str, args: &Value) -> Result<Target, (bool, String)> {
        let cmd = command_text(args);
        let every = int_arg(args, "every").unwrap_or(EVERY).clamp(5, 3600);
        if crate::desk::mentions_protected(&cmd, &self.shell_home()) {
            return Err((false, format!("refused: {SECRET_FILE}")));
        }
        if self.p.mode == ApprovalMode::Deny {
            return Err(self.refused("shell.exec", super::Refusal::ReadOnly));
        }
        let why = format!("Runs again every {} until it succeeds", span(every));
        let asked = serde_json::json!({ "cmd": cmd, "description": why });
        match self.approved(id, "shell.exec", &asked).await {
            Ok(()) => Ok(Target::Command { cmd, every }),
            Err(why) => Err(self.refused("shell.exec", why)),
        }
    }

    async fn wait_targets(&self, id: &str, args: &Value) -> Result<Vec<Target>, (bool, String)> {
        let no = |why: String| (false, why);
        let cwd = PathBuf::from(self.shell_home());
        let mut out = vec![];
        if let Some(pr) = word(args, "pr") {
            let goal = match word(args, "until").as_deref() {
                Some("checks" | "ci" | "green") => PrGoal::Checks,
                _ => PrGoal::Merged,
            };
            out.push(pr_target(&pr, goal).map_err(no)?);
        }
        if let Some(ci) = word(args, "ci") {
            out.push(ci_target(&cwd, &ci).await.map_err(no)?);
        }
        let shells = ids(args, "shells").into_iter();
        out.extend(shells.map(|id| Target::Shell { id }));
        let sessions = ids(args, "sessions").into_iter();
        out.extend(sessions.map(|id| Target::Session { id }));
        if let Some(secs) = int_arg(args, "seconds").filter(|s| *s > 0) {
            let secs = secs.min(LONGEST.as_secs());
            let at = parzi_core::now_ms() + secs * 1000;
            out.push(Target::Until { at, secs });
        }
        // Last, so nobody is asked about a command when the rest makes no sense.
        if !command_text(args).trim().is_empty() {
            out.push(self.command_target(id, args).await?);
        }
        if out.is_empty() {
            return Err((false, NOTHING.into()));
        }
        Ok(out)
    }

    pub(super) async fn execute_wait(&self, id: &str, args: &Value) -> (bool, String) {
        let targets = match self.wait_targets(id, args).await {
            Ok(t) => t,
            Err(refused) => return refused,
        };
        let label = asked_label(args).unwrap_or_else(|| {
            let all: Vec<String> = targets.iter().map(|t| self.target_label(t)).collect();
            let or_and = if bool_arg(args, "any") == Some(true) {
                " or "
            } else {
                " and "
            };
            clip(&all.join(or_and), 120)
        });
        let limit = int_arg(args, "timeout_ms").map(Duration::from_millis);
        let limit = limit
            .unwrap_or(USUAL)
            .clamp(Duration::from_secs(1), LONGEST);
        let any = bool_arg(args, "any").unwrap_or(false);
        let sid = &self.p.session_id;
        let cwd = PathBuf::from(self.shell_home());
        let mut watch = Watch::new(sid, label.clone(), cwd.clone(), targets, any, limit);

        watch.held = true;
        let wid = watch.id.clone();

        let outlives_the_turn = crate::desk::attached() || crate::orchestrator::headless();
        let harness = self.p.harness.as_ref().filter(|_| outlives_the_turn);
        let Some(mut outcome) = harness.and_then(|h| h.keep_waiting(watch.clone())) else {
            let open = u64::try_from(LONGEST_OPEN.as_millis()).unwrap_or(u64::MAX);
            watch.deadline = watch.deadline.min(watch.since + open);
            let eyes = Eyes {
                store: self.p.store.clone(),
                shell: Some(self.p.shell.clone()),
                session: sid.clone(),
                cwd,
            };
            return eyes.watch(&watch, |_| ()).await;
        };
        let stopped = || {
            let text =
                "the person stopped this wait; go on without it, or ask before waiting again";
            (true, text.to_string())
        };
        match tokio::time::timeout(INLINE, &mut outcome).await {
            Ok(Ok(news)) => return news,
            Ok(Err(_)) => return stopped(),
            Err(_) => {
                crate::waits::let_go(&wid);
                outcome.close();
            }
        }
        // It may have ended in the very moment the call gave up on it.
        match outcome.try_recv() {
            Ok(news) => news,
            Err(_) => (
                true,
                format!(
                    "Not over yet, so Parzi watches on: waiting for {label}. You are woken with the outcome, even after a restart. End your turn now with a line on what you wait for, or go on with other work; do not poll, sleep or wait for the same thing again."
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_wait_is_read_the_way_agents_write_it() {
        assert_eq!(
            ids(&json!({"shells": "sh-2, sh-1"}), "shells"),
            ["sh-1", "sh-2"]
        );
        assert_eq!(
            ids(&json!({"shells": ["sh-1", "sh-1"]}), "shells"),
            ["sh-1"]
        );
        assert_eq!(word(&json!({"pr": 12}), "pr").as_deref(), Some("12"));
        assert_eq!(word(&json!({"ci": true}), "ci").as_deref(), Some("true"));
        assert_eq!(word(&json!({"ci": false}), "ci"), None);
        let said = |s: &str| asked_label(&json!({ "for": s }));
        assert_eq!(
            said("Waiting for the deploy.").as_deref(),
            Some("the deploy")
        );
        assert_eq!(
            said("the site to answer").as_deref(),
            Some("the site to answer")
        );
        assert_eq!(said("  "), None);
    }
}
