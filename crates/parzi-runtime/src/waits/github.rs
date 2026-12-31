//! Pull requests and CI runs, read with the GitHub CLI.

use std::path::Path;

use serde_json::Value;

use super::{quiet, PrGoal, Seen, Target, FIRST_CHECK_MS};

/// The part of a GitHub address after `/<kind>/`, and its repository.
fn from_url(url: &str, kind: &str) -> Option<(String, String)> {
    let rest = url.split("github.com/").nth(1)?;
    let mut parts = rest.split('/');
    let repo = format!("{}/{}", parts.next()?, parts.next()?);
    let id: String = rest
        .split(&format!("/{kind}/"))
        .nth(1)?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (!id.is_empty()).then_some((repo, id))
}

fn is_option(s: &str) -> bool {
    s.starts_with('-')
}

/// "#12", "12", a branch or an address.
pub(crate) fn pr_target(asked: &str, goal: PrGoal) -> Result<Target, String> {
    let pr = asked.trim().trim_start_matches('#').to_string();
    if pr.is_empty() || is_option(&pr) {
        return Err(format!(
            "`{asked}` is no pull request: give its number or address"
        ));
    }
    Ok(Target::Pr { pr, goal })
}

pub(crate) fn pr_name(pr: &str) -> String {
    if let Some((_, n)) = from_url(pr, "pull") {
        return format!("PR #{n}");
    }
    if pr.chars().all(|c| c.is_ascii_digit()) {
        format!("PR #{pr}")
    } else {
        format!("the PR for {pr}")
    }
}

/// A run by its number or address, else the runs of a commit or branch as it stands now.
pub(crate) async fn ci_target(cwd: &Path, asked: &str) -> Result<Target, String> {
    let asked = asked.trim();
    if let Some((repo, id)) = from_url(asked, "runs") {
        let repo = Some(repo);
        return Ok(Target::Run { id, repo });
    }
    if (8..20).contains(&asked.len()) && asked.chars().all(|c| c.is_ascii_digit()) {
        let id = asked.to_string();
        return Ok(Target::Run { id, repo: None });
    }
    if is_option(asked) {
        return Err(format!("`{asked}` is no CI run, commit or branch"));
    }
    let at = match asked {
        "" | "true" => "HEAD",
        other => other,
    };
    // Your own branch first; one that is only on GitHub is known as origin's.
    for name in [at.to_string(), format!("origin/{at}")] {
        let commit = format!("{name}^{{commit}}");
        let args = ["rev-parse", "--verify", "--quiet", &commit];
        if let Ok(sha) = quiet(cwd, "git", &args).await {
            return Ok(Target::Commit { sha });
        }
    }
    Err(format!("no commit or branch `{at}` in {}", cwd.display()))
}

async fn json(cwd: &Path, args: &[&str]) -> Result<Value, String> {
    let raw = quiet(cwd, "gh", args).await?;
    serde_json::from_str(&raw).map_err(|e| format!("gh answered in a way Parzi can't read: {e}"))
}

pub(super) async fn pull_request(cwd: &Path, pr: &str) -> Result<Value, String> {
    let fields = "number,title,state,url,statusCheckRollup";
    json(cwd, &["pr", "view", pr, "--json", fields]).await
}

pub(super) async fn run(cwd: &Path, id: &str, repo: Option<&str>) -> Result<Value, String> {
    let fields = "databaseId,workflowName,status,conclusion,url,jobs";
    let mut args = vec!["run", "view", id, "--json", fields];
    args.extend(repo.iter().flat_map(|r| ["-R", r]));
    json(cwd, &args).await
}

pub(super) async fn runs_of(cwd: &Path, sha: &str) -> Result<Value, String> {
    let fields = "databaseId,workflowName,status,conclusion,url";
    let args = [
        "run", "list", "--commit", sha, "--limit", "50", "--json", fields,
    ];
    json(cwd, &args).await
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Checks, jobs or runs, counted.
struct Tally {
    done: usize,
    total: usize,
    failed: Vec<String>,
}

fn tally(list: &[Value]) -> Tally {
    let mut t = Tally {
        done: 0,
        total: list.len(),
        failed: vec![],
    };
    for c in list {
        // A commit status has only a state; a check has a status, then a conclusion.
        let state = text(c, "state").to_ascii_lowercase();
        let (over, how) = if state.is_empty() {
            (
                text(c, "status").eq_ignore_ascii_case("completed"),
                text(c, "conclusion").to_ascii_lowercase(),
            )
        } else {
            (!matches!(state.as_str(), "pending" | "expected"), state)
        };
        if !over {
            continue;
        }
        t.done += 1;
        if matches!(
            how.as_str(),
            "failure" | "error" | "timed_out" | "cancelled" | "action_required" | "startup_failure"
        ) {
            let name = ["name", "context", "workflowName"]
                .iter()
                .map(|k| text(c, k))
                .find(|n| !n.is_empty())
                .unwrap_or("unnamed");
            let name = name.lines().next().unwrap_or(name);
            t.failed.push(if how == "cancelled" {
                format!("{name} (cancelled)")
            } else {
                name.to_string()
            });
        }
    }
    t
}

impl Tally {
    fn over(&self) -> bool {
        self.total > 0 && self.done == self.total
    }

    fn progress(&self, what: &str) -> String {
        let failed = match self.failed.len() {
            0 => String::new(),
            n => format!(", {n} failed"),
        };
        format!("{} of {} {what} done{failed}", self.done, self.total)
    }

    fn outcome(&self, what: &str) -> String {
        if self.failed.is_empty() {
            format!("all {} {what} passed", self.total)
        } else {
            let n = self.failed.len();
            format!(
                "{n} of {} {what} failed: {}",
                self.total,
                self.failed.join(", ")
            )
        }
    }
}

fn pr_checks(v: &Value) -> Tally {
    let none = vec![];
    tally(
        v.get("statusCheckRollup")
            .and_then(Value::as_array)
            .unwrap_or(&none),
    )
}

pub(super) fn failed_for_good(v: &Value) -> bool {
    let c = pr_checks(v);
    c.over() && !c.failed.is_empty()
}

/// `failed_before`: its checks had failed when the wait began, so only its end is news.
pub(super) fn pr_seen(v: &Value, goal: PrGoal, failed_before: bool, waited: u64) -> Seen {
    let number = v.get("number").and_then(Value::as_u64).unwrap_or(0);
    let named = format!("PR #{number} \"{}\"", text(v, "title"));
    let url = text(v, "url");
    let c = pr_checks(v);
    let state = text(v, "state").to_ascii_uppercase();
    if goal == PrGoal::Merged {
        match state.as_str() {
            "MERGED" => return Seen::Done(format!("{named}: merged. {url}")),
            "CLOSED" => return Seen::Done(format!("{named}: closed without merging. {url}")),
            _ => {}
        }
        if c.over() && !c.failed.is_empty() && !failed_before {
            return Seen::Done(format!(
                "{named}: not merged, {}. {url}",
                c.outcome("checks")
            ));
        }
        return Seen::Going(match (c.total, c.over(), c.failed.is_empty()) {
            (0, ..) => String::new(),
            (_, true, true) => "checks passed".into(),
            (_, true, false) => "checks failed".into(),
            _ => c.progress("checks"),
        });
    }
    if c.over() {
        return Seen::Done(format!("{named}: {}. {url}", c.outcome("checks")));
    }
    if c.total == 0 {
        if waited >= FIRST_CHECK_MS || state != "OPEN" {
            return Seen::Done(format!("{named}: it has no checks. {url}"));
        }
        return Seen::Going("no checks yet".into());
    }
    Seen::Going(c.progress("checks"))
}

pub(super) fn run_seen(v: &Value) -> Seen {
    let none = vec![];
    let c = tally(v.get("jobs").and_then(Value::as_array).unwrap_or(&none));
    if !text(v, "status").eq_ignore_ascii_case("completed") {
        return Seen::Going(if c.total == 0 {
            "queued".into()
        } else {
            c.progress("jobs")
        });
    }
    let (name, id) = (text(v, "workflowName"), &v["databaseId"]);
    let mut out = format!("{name} (run {id}): {}", text(v, "conclusion"));
    if !c.failed.is_empty() {
        out.push_str(&format!(
            ", {}. See why with `gh run view {id} --log-failed`",
            c.outcome("jobs")
        ));
    }
    Seen::Done(format!("{out}. {}", text(v, "url")))
}

pub(super) fn runs_seen(v: &Value, sha: &str, waited: u64) -> Seen {
    let none = vec![];
    let runs = v.as_array().unwrap_or(&none);
    let c = tally(runs);
    let short: String = sha.chars().take(9).collect();
    if c.total == 0 {
        if waited >= FIRST_CHECK_MS {
            return Seen::Done(format!(
                "CI on {short}: GitHub has no run for this commit; is it pushed?"
            ));
        }
        return Seen::Going("no run yet".into());
    }
    if !c.over() {
        return Seen::Going(c.progress(if c.total == 1 { "run" } else { "runs" }));
    }
    let lines: Vec<String> = runs
        .iter()
        .map(|r| {
            let (name, id) = (text(r, "workflowName"), &r["databaseId"]);
            format!("{name} (run {id}): {}", text(r, "conclusion"))
        })
        .collect();
    Seen::Done(format!("CI on {short}:\n{}", lines.join("\n")))
}
