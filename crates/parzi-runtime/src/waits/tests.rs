use serde_json::json;

use super::github::*;
use super::*;

fn done(s: Seen) -> String {
    match s {
        Seen::Done(t) => t,
        Seen::Going(n) => panic!("still going: {n}"),
        Seen::Blind(e) => panic!("blind: {e}"),
    }
}

fn going(s: Seen) -> String {
    match s {
        Seen::Going(n) => n,
        Seen::Done(t) => panic!("done: {t}"),
        Seen::Blind(e) => panic!("blind: {e}"),
    }
}

fn pr(state: &str, checks: serde_json::Value) -> serde_json::Value {
    json!({"number": 12, "title": "Faster tabs", "state": state, "url": "u", "statusCheckRollup": checks})
}

#[test]
fn a_pull_request_is_waited_for_until_it_merges() {
    let checks = json!([
        {"name": "ui", "status": "COMPLETED", "conclusion": "SUCCESS"},
        {"name": "mac", "status": "IN_PROGRESS", "conclusion": ""},
        {"context": "deploy", "state": "PENDING"},
    ]);
    let open = pr("OPEN", checks);
    let merged = PrGoal::Merged;
    assert_eq!(
        going(pr_seen(&open, merged, false, 0)),
        "1 of 3 checks done"
    );
    let passed = pr(
        "OPEN",
        json!([{"name": "ui", "status": "COMPLETED", "conclusion": "SUCCESS"}]),
    );
    assert_eq!(going(pr_seen(&passed, merged, false, 0)), "checks passed");
    assert!(done(pr_seen(&passed, PrGoal::Checks, false, 0)).contains("all 1 checks passed"));
    assert!(done(pr_seen(&pr("MERGED", json!([])), merged, false, 0)).contains(": merged."));
    let closed = done(pr_seen(&pr("CLOSED", json!([])), merged, false, 0));
    assert!(closed.contains("closed without merging"));
}

#[test]
fn failed_checks_end_the_wait_for_a_merge_unless_they_had_failed_before() {
    let red = pr(
        "OPEN",
        json!([{"name": "mac", "status": "COMPLETED", "conclusion": "FAILURE"}, {"context": "deploy", "state": "SUCCESS"}]),
    );
    assert!(failed_for_good(&red));
    let said = done(pr_seen(&red, PrGoal::Merged, false, 0));
    assert!(said.contains("1 of 2 checks failed: mac"), "{said}");
    assert_eq!(
        going(pr_seen(&red, PrGoal::Merged, true, 0)),
        "checks failed"
    );
}

#[test]
fn checks_get_a_while_to_appear() {
    let none = pr("OPEN", json!([]));
    assert_eq!(
        going(pr_seen(&none, PrGoal::Checks, false, 0)),
        "no checks yet"
    );
    assert!(done(pr_seen(&none, PrGoal::Checks, false, FIRST_CHECK_MS)).contains("no checks"));
    assert_eq!(going(runs_seen(&json!([]), "abc", 0)), "no run yet");
    assert!(done(runs_seen(&json!([]), "abc", FIRST_CHECK_MS)).contains("is it pushed"));
}

#[test]
fn a_ci_run_names_the_jobs_that_failed() {
    let mut run = json!({"databaseId": 52_953_487_899_u64, "workflowName": "CI", "status": "in_progress", "conclusion": "", "url": "u",
        "jobs": [{"name": "ui", "status": "completed", "conclusion": "success"}, {"name": "engine", "status": "in_progress", "conclusion": ""}]});
    assert_eq!(going(run_seen(&run)), "1 of 2 jobs done");
    run["status"] = "completed".into();
    run["conclusion"] = "failure".into();
    run["jobs"][1] = json!({"name": "engine", "status": "completed", "conclusion": "failure"});
    let said = done(run_seen(&run));
    assert!(said.contains("CI (run 52953487899): failure"), "{said}");
    assert!(said.contains("failed: engine"), "{said}");
}

#[tokio::test]
async fn addresses_and_numbers_name_the_same_things() {
    let here = Path::new(".");
    let run = ci_target(here, "https://github.com/a/b/actions/runs/529/job/7").await;
    let repo = Some("a/b".to_string());
    assert_eq!(
        run,
        Ok(Target::Run {
            id: "529".into(),
            repo
        })
    );
    let id = "52953487899".to_string();
    let run = ci_target(here, &id).await;
    assert_eq!(run, Ok(Target::Run { id, repo: None }));
    assert!(ci_target(here, "--help").await.is_err());
    assert!(pr_target("-R x", PrGoal::Merged).is_err());
    let pr = pr_target("#12", PrGoal::Merged).unwrap();
    assert_eq!(name(&pr), "PR #12");
    assert_eq!(pr_name("https://github.com/a/b/pull/12/files"), "PR #12");
    assert_eq!(pr_name("fix-tabs"), "the PR for fix-tabs");
}

#[test]
fn the_same_wait_twice_is_one_wait() {
    let sid = "not-a-stored-session";
    let first = Watch::delay(sid, Duration::from_secs(600));
    let mut again = first.clone();
    again.id = "w-again".into();
    let stop = keep(&first);
    keep(&again);
    assert!(stop.is_cancelled(), "the first makes way");
    assert_eq!(of(sid).len(), 1);
    note("w-again", "nearly");
    assert_eq!(of(sid)[0].note, "nearly");
    assert!(end("w-again").is_some() && end("w-again").is_none());
    assert!(!pending(sid));
}

#[tokio::test]
async fn only_the_very_first_look_may_give_up() {
    let dir = tempfile::tempdir().unwrap();
    let target = pr_target("12", PrGoal::Merged).unwrap();
    let limit = Duration::from_secs(1);
    let mut w = Watch::new(
        "s",
        "x".into(),
        dir.path().into(),
        vec![target],
        false,
        limit,
    );
    let eyes = Eyes {
        store: SessionStore::open().unwrap(),
        shell: None,
        session: "s".into(),
        cwd: dir.path().into(),
    };
    assert!(!eyes.watch(&w, |_| ()).await.0, "no such pull request");
    // As after a restart without a connection.
    w.looked = true;
    w.deadline = parzi_core::now_ms() + 1_000;
    let (ok, said) = eyes.watch(&w, |_| ()).await;
    assert!(ok && said.contains("still trying"), "{said}");
}

#[test]
fn what_the_first_look_found_is_kept() {
    let w = Watch::delay("first-look", Duration::from_secs(600));
    keep(&w);
    first_look(&w.id, vec![0]);
    let kept = end(&w.id).unwrap();
    let raw = serde_json::to_string(&kept).unwrap();
    let back: Watch = serde_json::from_str(&raw).unwrap();
    assert!(back.looked && back.red == [0]);
}

/// Against GitHub itself: `cargo test -p parzi-runtime --lib github_live -- --ignored`.
#[tokio::test]
#[ignore = "needs gh, signed in, in a repository with CI"]
async fn github_live_reads_the_runs_of_the_last_release() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = ci_target(here, "origin/main").await.unwrap();
    let Target::Commit { sha } = target else {
        panic!("a branch is its commit");
    };
    let said = done(runs_seen(&runs_of(here, &sha).await.unwrap(), &sha, 0));
    assert!(said.contains("CI (run "), "{said}");
    println!("{said}");
    let id = said.split("CI (run ").nth(1).unwrap();
    let id = id.split(')').next().unwrap();
    let one = done(run_seen(&run(here, id, None).await.unwrap()));
    println!("{one}");
}
