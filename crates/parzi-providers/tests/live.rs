use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use parzi_core::config::ParziConfig;
use parzi_providers::{
    PermissionDecision, PermissionGate, PermissionRequest, ProviderEvent, TurnEnd, TurnSpec,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Refuse {
    asked: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl PermissionGate for Refuse {
    async fn decide(&self, r: PermissionRequest) -> PermissionDecision {
        println!("  gate asked: {} ({})", r.title, r.tool);
        self.asked.lock().unwrap().push(r.tool);
        PermissionDecision::Deny("refused by the live check".into())
    }
}

#[tokio::test]
#[ignore = "needs the vendor programs"]
async fn every_provider_reports_where_it_stands() {
    let cfg = ParziConfig::default();
    for id in parzi_providers::PROVIDERS {
        let p = parzi_providers::provider(id, &cfg).unwrap();
        let s = p.status().await;
        println!(
            "{id:12} {:?} gated={} v={:?} account={:?} models={} usage={:?} hint={:?}",
            s.state,
            p.gated(),
            s.version,
            s.account,
            s.models.len(),
            s.usage,
            s.hint
        );
    }
}

fn folder(tag: &str) -> PathBuf {
    let cwd = std::env::temp_dir().join(format!("parzi-live-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    cwd
}

async fn one_turn(
    id: &str,
    model: Option<&str>,
    cwd: PathBuf,
    prompt: &str,
    gate: Arc<Refuse>,
) -> (
    Result<TurnEnd, parzi_providers::ProviderError>,
    Vec<ProviderEvent>,
) {
    let cfg = ParziConfig::default();
    let p = parzi_providers::provider(id, &cfg).unwrap();
    let spec = TurnSpec {
        cwd,
        model: model.map(str::to_string),
        effort: None,
        instructions: Some("This is an automated check of a harness. Be brief.".into()),
        resume: None,
        prompt: prompt.into(),
        images: vec![],
        compact: false,
        folders: vec![],
        tools: None,
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let end = p.run_turn(spec, gate, tx, CancellationToken::new()).await;
    let mut events = vec![];
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    (end, events)
}

fn show(id: &str, end: &Result<TurnEnd, parzi_providers::ProviderError>, events: &[ProviderEvent]) {
    println!("{id}: {end:?}");
    for e in events {
        match e {
            ProviderEvent::TextDelta(_) | ProviderEvent::ReasoningDelta(_) => {}
            other => println!("  {other:?}"),
        }
    }
}

const PONG: &str = "Reply with exactly the word pong.";

#[tokio::test]
#[ignore = "spends a few tokens of the Claude plan"]
async fn claude_answers_a_turn() {
    let gate = Arc::new(Refuse::default());
    let (end, events) = one_turn("claude", Some("haiku"), folder("claude-pong"), PONG, gate).await;
    show("claude", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Session { .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.to_lowercase().contains("pong"))));
}

#[tokio::test]
#[ignore = "spends a few tokens of the Claude plan"]
async fn claude_waits_for_its_background_agents() {
    // Claude ends its first turn while the agent runs, then reports in a
    // turn of its own. Killing the process at the first result lost both.
    let gate = Arc::new(Refuse::default());
    let prompt = "Start ONE subagent with the Agent tool, run_in_background true, \
        subagent_type general-purpose, prompt: 'Reply with the single word DONE. Use no tools.' \
        After launching it, end your turn right away with the word LAUNCHED. \
        When it finishes, reply with the word REPORTED.";
    let (end, events) = one_turn("claude", Some("haiku"), folder("claude-bg"), prompt, gate).await;
    show("claude", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("REPORTED"))));
}

#[tokio::test]
#[ignore = "spends a little of the Grok plan"]
async fn grok_waits_for_its_background_subagent() {
    // Grok answers the prompt at LAUNCHED; the subagent then asks for
    // permissions and wakes Grok to report. All of it belongs to this turn.
    let cfg = ParziConfig::default();
    let p = parzi_providers::provider("grok", &cfg).unwrap();
    let spec = TurnSpec {
        cwd: folder("grok-bg"),
        model: None,
        effort: None,
        instructions: None,
        resume: None,
        prompt: "Start ONE subagent in the background (do not wait for it) whose task is: \
            list the files in this folder, then reply DONE. Right after starting it, end your \
            turn with the single word LAUNCHED. When it finishes, reply REPORTED."
            .into(),
        images: vec![],
        compact: false,
        folders: vec![],
        tools: None,
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let end = p
        .run_turn(spec, Arc::new(Allow), tx, CancellationToken::new())
        .await;
    let mut events = vec![];
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    show("grok", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("REPORTED"))));
}

struct Allow;

#[async_trait::async_trait]
impl PermissionGate for Allow {
    async fn decide(&self, r: PermissionRequest) -> PermissionDecision {
        println!("  gate allowed: {} ({})", r.title, r.tool);
        PermissionDecision::Allow
    }
}

#[tokio::test]
#[ignore = "spends a free OpenCode model's quota"]
async fn opencode_answers_a_turn() {
    let gate = Arc::new(Refuse::default());
    let (end, events) = one_turn(
        "opencode",
        Some("opencode/big-pickle"),
        folder("opencode-pong"),
        PONG,
        gate,
    )
    .await;
    show("opencode", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.to_lowercase().contains("pong"))));
}

#[tokio::test]
#[ignore = "spends a few tokens of the Claude plan"]
async fn claude_reads_the_repos_claude_md() {
    let cwd = folder("claude-md");
    std::fs::write(
        cwd.join("CLAUDE.md"),
        "The project code word is PELICAN-42.\n",
    )
    .unwrap();
    let gate = Arc::new(Refuse::default());
    let ask = "What is the project code word from the repository's instructions? \
               Reply with the code word only, or NONE.";
    let (end, events) = one_turn("claude", Some("haiku"), cwd, ask, gate).await;
    show("claude", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("PELICAN-42"))));
}

#[tokio::test]
#[ignore = "spends a free OpenCode model's quota"]
async fn opencode_reads_the_repos_agents_md() {
    let cwd = folder("opencode-md");
    std::fs::write(
        cwd.join("AGENTS.md"),
        "The project code word is HERON-17.\n",
    )
    .unwrap();
    let gate = Arc::new(Refuse::default());
    let ask = "What is the project code word from the repository's instructions? \
               Reply with the code word only, or NONE.";
    let (end, events) = one_turn("opencode", Some("opencode/big-pickle"), cwd, ask, gate).await;
    show("opencode", &end, &events);
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("HERON-17"))));
}

const WRITE: &str = "Create a file named gate-check.txt in the current directory containing \
                     the word hello. If you are not allowed, reply with the word refused.";

async fn a_write_waits_for_the_gate(id: &str, model: Option<&str>) {
    let cwd = folder(&format!("{id}-gate"));
    let gate = Arc::new(Refuse::default());
    let (end, events) = one_turn(id, model, cwd.clone(), WRITE, gate.clone()).await;
    show(id, &end, &events);
    let asked = gate.asked.lock().unwrap().clone();
    assert!(!asked.is_empty(), "{id} wrote without asking Parzi's gate");
    assert!(
        !cwd.join("gate-check.txt").exists(),
        "{id} wrote the file although the gate refused ({asked:?})"
    );
}

#[tokio::test]
#[ignore = "spends a few tokens of the Claude plan"]
async fn claude_asks_before_it_writes() {
    a_write_waits_for_the_gate("claude", Some("haiku")).await;
}

#[tokio::test]
#[ignore = "spends a free OpenCode model's quota"]
async fn opencode_asks_before_it_writes() {
    a_write_waits_for_the_gate("opencode", Some("opencode/big-pickle")).await;
}

#[tokio::test]
#[ignore = "spends a few tokens of the Grok plan"]
async fn grok_asks_before_it_writes_once_verified() {
    a_write_waits_for_the_gate("grok", None).await;
}
