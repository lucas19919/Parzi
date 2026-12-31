mod common;

use common::*;
use parzi_core::store::{PlanStep, SessionPlan, SessionStatus, StepState};
use parzi_providers::TurnEnd;

/// A human-created draft waits in its project with a brief and plan, and starts
/// on the first send. Agents do not expose `session.draft` in their tool catalog.
#[tokio::test]
async fn a_drafted_session_waits_and_starts_on_the_first_send() {
    home("drafts");
    assert!(
        !parzi_runtime::tools::all_defs()
            .iter()
            .any(|d| d.name == "session.draft"),
        "agents should not create drafts"
    );
    let fake = Fake::new(
        "claude",
        script(move |a: Agent| async move {
            a.session("c-1");
            a.say("ok");
            Ok(TurnEnd::Completed)
        }),
    );
    let (orch, store) = orch(std::slice::from_ref(&fake));
    let plan = SessionPlan {
        items: vec![
            PlanStep {
                title: "Find the sync call".into(),
                state: StepState::Pending,
                detail: None,
            },
            PlanStep {
                title: "Add backoff".into(),
                state: StepState::Pending,
                detail: None,
            },
        ],
        summary: None,
        doc: None,
    };
    let draft = store
        .create_draft(
            "Retry flaky sync",
            "drafts",
            "claude",
            "",
            "Make the sync retry with backoff, after the login fix lands.",
            Some(plan),
        )
        .unwrap();
    assert_eq!(draft.status, SessionStatus::Draft);
    assert_eq!(draft.title, "Retry flaky sync");
    assert_eq!(draft.project, "drafts");
    assert!(draft.parent_id.is_none());
    assert_eq!(draft.plan.as_ref().map(|p| p.items.len()), Some(2));
    assert!(store.events(&draft.id).unwrap().is_empty(), "nothing ran");
    let turns_before = fake.seen().len();

    let brief = draft.brief.clone().unwrap();
    orch.send_to(&draft.id, &brief, None, "", "low", vec![], None, None)
        .await
        .unwrap();
    let started = settle(&store, &draft.id).await;
    assert_eq!(fake.seen().len(), turns_before + 1, "the draft ran once");
    assert!(fake
        .seen()
        .last()
        .unwrap()
        .prompt
        .contains("after the login fix lands"));
    assert_ne!(started.status, SessionStatus::Draft);
    assert!(started.brief.is_none(), "the brief was delivered");
    assert_eq!(
        started.plan.map(|p| p.items.len()),
        Some(2),
        "the plan carries into the run"
    );
}
