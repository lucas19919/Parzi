mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use parzi_core::config::ParziConfig;
use parzi_core::context::InterSessionMessage;
use parzi_core::store::{Event, SessionStatus, SessionStore};
use parzi_providers::{PermissionDecision, TurnEnd};
use parzi_runtime::waits::{WaitView, Watch};
use parzi_runtime::Orchestrator;
use serde_json::json;
use tokio::sync::Semaphore;

#[derive(Debug, Clone)]
struct Woke {
    prompt: String,
    effort: Option<String>,
    write: PermissionDecision,
}

struct Rig {
    orch: Arc<Orchestrator>,
    store: SessionStore,
    release: Arc<Semaphore>,
    woke: Arc<Mutex<Vec<Woke>>>,
    lead: String,
}

async fn rig(n: usize) -> Rig {
    home("wake");
    let release = Arc::new(Semaphore::new(0));
    let woke: Arc<Mutex<Vec<Woke>>> = Arc::default();
    let (gate, log) = (release.clone(), woke.clone());
    let fake = Fake::new(
        "claude",
        script(move |a: Agent| {
            let (gate, log) = (gate.clone(), log.clone());
            async move {
                let prompt = a.spec.prompt.clone();
                if prompt.contains("<parzi:inter") {
                    let write = a
                        .ask("Write", json!({"file_path": "out.txt"}), &["out.txt"])
                        .await;
                    log.lock().unwrap().push(Woke {
                        prompt,
                        effort: a.spec.effort.clone(),
                        write,
                    });
                    a.say("collected the parts");
                    return Ok(TurnEnd::Completed);
                }
                if prompt.contains("do part") {
                    tokio::select! {
                        p = gate.acquire() => p.unwrap().forget(),
                        () = a.cancel.cancelled() => return Ok(TurnEnd::Interrupted),
                    }
                    a.own_tool("1", "Edit", json!({"file_path": "part.rs"}), || async {
                        (true, "ok".to_string())
                    })
                    .await;
                    a.say("part finished");
                    return Ok(TurnEnd::Completed);
                }
                for i in 0..n {
                    let (ok, out) = a
                        .parzi(
                            "session.spawn",
                            json!({"title": format!("Part {i}"), "prompt": format!("do part {i}"), "wait": false}),
                        )
                        .await;
                    assert!(ok, "{out}");
                    assert!(out.contains("do not poll"), "{out}");
                }
                a.say("started the parts");
                Ok(TurnEnd::Completed)
            }
        }),
    );
    let mut cfg = ParziConfig::default();
    cfg.lanes.default_mode = "ask".into();
    cfg.orchestrator.max_concurrent = 8;
    cfg.orchestrator.queue_when_busy = true;
    let (orch, store) = orch_with(cfg, &[fake]);
    let (meta, _rx) = orch
        .spawn(
            "wake-tests",
            "claude",
            "build it in parts",
            None,
            "",
            "high",
            vec![],
            Some("full".into()),
        )
        .await
        .unwrap();
    settle(&store, &meta.id).await;
    let rig = Rig {
        orch,
        store,
        release,
        woke,
        lead: meta.id,
    };
    let kids = rig.children();
    assert_eq!(kids.len(), n);
    for c in kids {
        assert!(wait_status(&rig.store, &c, SessionStatus::Active).await);
    }
    rig
}

impl Rig {
    fn children(&self) -> Vec<String> {
        self.store
            .list_children(&self.lead)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    fn reports(&self) -> Vec<String> {
        self.store
            .events(&self.lead)
            .unwrap()
            .into_iter()
            .filter_map(|e| match e {
                Event::System { text } => InterSessionMessage::decode(&text).map(|m| m.body),
                _ => None,
            })
            .collect()
    }

    async fn quiet(&self, children: usize) {
        for _ in 0..200 {
            if self.reports().len() >= children {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(self.reports().len(), children, "every child reported");
        tokio::time::sleep(Duration::from_secs(3)).await;
    }

    /// This rig's own: tests share the process.
    fn waits(&self) -> Vec<WaitView> {
        let mut all = self.orch.waits();
        all.retain(|w| w.session == self.lead);
        all
    }

    fn woken(&self) -> Vec<Woke> {
        self.woke.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn children_ending_together_wake_the_parent_once_with_its_posture() {
    let rig = rig(3).await;
    assert!(rig.woken().is_empty(), "nothing ended yet");
    rig.release.add_permits(3);
    rig.quiet(3).await;
    for _ in 0..200 {
        if !rig.woken().is_empty()
            && rig.store.get(&rig.lead).unwrap().status != SessionStatus::Active
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let woke = rig.woken();
    assert_eq!(woke.len(), 1, "one wake for three reports: {woke:?}");
    let w = &woke[0];
    for i in 0..3 {
        assert!(
            w.prompt
                .contains(&format!("Session \"Part {i}\" finished.")),
            "{}",
            w.prompt
        );
    }
    assert_eq!(w.prompt.matches("<parzi:inter").count(), 3, "{}", w.prompt);
    assert!(
        w.prompt.contains("\npart finished"),
        "the summary: {}",
        w.prompt
    );
    assert!(w.prompt.contains("Files: part.rs."), "{}", w.prompt);
    assert!(w.prompt.contains("More: session.read "), "{}", w.prompt);
    assert_eq!(w.effort.as_deref(), Some("high"), "its effort came back");
    assert_eq!(
        w.write,
        PermissionDecision::Allow,
        "Full access came back: an Ask lane with nobody to ask would deny"
    );
    for body in rig.reports() {
        assert!(body.chars().count() <= 1_500);
    }
    let lead = rig.store.get(&rig.lead).unwrap();
    assert_eq!(
        lead.last_run.map(|o| o.summary).as_deref(),
        Some("collected the parts"),
        "the wake is the parent's latest run"
    );
}

#[tokio::test]
async fn a_terminal_that_ends_wakes_the_idle_session_that_left_it_open() {
    let rig = rig(1).await;
    rig.orch
        .harness()
        .left_running_ended(
            &rig.lead,
            "tm-1",
            "Terminal tm-1 (`gh auth login`) ended: exit 0.",
        )
        .await;
    rig.quiet(1).await;
    let woke = rig.woken();
    assert_eq!(woke.len(), 1, "{woke:?}");
    assert!(
        woke[0].prompt.contains("(`gh auth login`) ended: exit 0."),
        "{}",
        woke[0].prompt
    );
    rig.release.add_permits(1);
}

#[tokio::test]
async fn a_wait_nobody_holds_wakes_the_session_and_a_held_one_does_not() {
    let rig = rig(1).await;
    let harness = rig.orch.harness();
    let soon = || Watch::delay(&rig.lead, Duration::from_millis(1_500));
    let held = harness.keep_waiting(soon()).unwrap();
    assert_eq!(rig.waits().len(), 1, "the window can show it");
    assert!(held.await.unwrap().0);
    assert!(rig.reports().is_empty() && rig.waits().is_empty());
    drop(harness.keep_waiting(soon()).unwrap());
    rig.quiet(1).await;
    assert_eq!(rig.woken().len(), 1);
    assert!(rig.reports()[0].starts_with("Waited for a moment."));
    rig.release.add_permits(1);
}

#[tokio::test]
async fn a_wait_the_person_stops_wakes_nobody() {
    let rig = rig(1).await;
    drop(
        rig.orch
            .harness()
            .keep_waiting(Watch::delay(&rig.lead, Duration::from_secs(60))),
    );
    let id = rig.waits().remove(0).id;
    assert!(rig.orch.stop_wait(&id).await && !rig.orch.stop_wait(&id).await);
    rig.quiet(1).await;
    assert!(rig.woken().is_empty());
    assert!(rig.reports()[0].starts_with("The person stopped the wait"));
    rig.release.add_permits(1);
}

#[tokio::test]
async fn a_stopped_parent_hears_but_sleeps() {
    let rig = rig(1).await;
    rig.orch.kill(&rig.lead).await.unwrap();
    rig.release.add_permits(1);
    rig.quiet(1).await;
    assert!(rig.woken().is_empty());
    assert_eq!(
        rig.store.get(&rig.lead).unwrap().status,
        SessionStatus::Killed
    );
}

#[tokio::test]
async fn a_child_the_person_stopped_wakes_nobody() {
    let rig = rig(1).await;
    let child = rig.children().remove(0);
    rig.orch.kill(&child).await.unwrap();
    rig.quiet(1).await;
    assert!(rig.woken().is_empty());
    assert!(
        rig.reports()[0].contains("was stopped"),
        "{:?}",
        rig.reports()
    );
}

struct AllowAll;

#[async_trait::async_trait]
impl parzi_runtime::tools::Approver for AllowAll {
    async fn approve(
        &self,
        _call: &parzi_runtime::tools::ToolCallInfo,
    ) -> parzi_runtime::tools::Approval {
        parzi_runtime::tools::Approval::Allow
    }
}

#[tokio::test]
async fn a_wake_asks_the_person_only_for_a_session_that_had_them() {
    home("wake");
    let asked: Arc<Mutex<Vec<(String, PermissionDecision)>>> = Arc::default();
    let log = asked.clone();
    let fake = Fake::new(
        "claude",
        script(move |a: Agent| {
            let log = log.clone();
            async move {
                let prompt = a.spec.prompt.clone();
                if prompt.contains("<parzi:inter") {
                    let away = std::env::temp_dir().join("parzi-wake-elsewhere.txt");
                    let away = away.display().to_string();
                    let d = a.ask("Write", json!({"file_path": away}), &[&away]).await;
                    let who = if prompt.contains("Part A") { "A" } else { "B" };
                    log.lock().unwrap().push((who.to_string(), d));
                    a.say("woken");
                    return Ok(TurnEnd::Completed);
                }
                if prompt.contains("quick part") {
                    a.say("part done");
                    return Ok(TurnEnd::Completed);
                }
                let title = if prompt.contains("lead A") {
                    "Part A"
                } else {
                    "Part B"
                };
                let (ok, out) = a
                    .parzi(
                        "session.spawn",
                        json!({"title": title, "prompt": "quick part", "wait": false}),
                    )
                    .await;
                assert!(ok, "{out}");
                a.say("started");
                Ok(TurnEnd::Completed)
            }
        }),
    );
    let mut cfg = ParziConfig::default();
    cfg.lanes.default_mode = "auto".into();
    cfg.orchestrator.max_concurrent = 8;
    let (orch, store) = orch_with(cfg, &[fake]);
    orch.set_approver(Arc::new(AllowAll));
    for (prompt, approver) in [
        (
            "lead A",
            Some(Arc::new(AllowAll) as Arc<dyn parzi_runtime::tools::Approver>),
        ),
        ("lead B", None),
    ] {
        orch.spawn(
            "wake-approver",
            "claude",
            prompt,
            approver,
            "",
            "low",
            vec![],
            None,
        )
        .await
        .unwrap();
    }
    for _ in 0..300 {
        if asked.lock().unwrap().len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut got = asked.lock().unwrap().clone();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got.len(), 2, "both woke: {got:?}");
    assert_eq!(got[0], ("A".into(), PermissionDecision::Allow));
    assert!(
        matches!(got[1], (ref w, PermissionDecision::Deny(_)) if w == "B"),
        "a session that never had the person's approver is not given it: {got:?}"
    );
    let _ = store;
}

#[tokio::test]
async fn a_working_session_is_told_that_the_person_stopped_its_wait() {
    let rig = rig(1).await;
    let child = rig.children().remove(0);
    let wait = Watch::delay(&child, Duration::from_secs(60));
    drop(rig.orch.harness().keep_waiting(wait));
    let mine = |w: &WaitView| w.session == child;
    let id = rig.orch.waits().into_iter().find(mine).unwrap().id;
    assert!(rig.orch.stop_wait(&id).await);
    let told = rig.store.events(&child).unwrap().into_iter().any(
        |e| matches!(e, Event::System { text } if text.contains("The person stopped the wait")),
    );
    assert!(told);
    rig.release.add_permits(2);
}
