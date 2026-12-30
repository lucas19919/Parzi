#[test]
fn each_window_is_named_by_its_length() {
    let w = windows(&json!({
        "primary": {"usedPercent": 10, "windowDurationMins": 300},
        "secondary": {"usedPercent": 40, "windowDurationMins": 43_200},
    }));
    let labels: Vec<&str> = w.iter().map(|w| w.label.as_str()).collect();
    assert_eq!(labels, ["Session", "Monthly"]);
    let weekly = windows(&json!({"primary": {"usedPercent": 3, "windowDurationMins": 10_080}}));
    assert_eq!(weekly[0].label, "Weekly");
}

use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::turn::turn_error;

#[test]
fn the_effort_pill_speaks_codex() {
    assert_eq!(effort("ultra"), "xhigh");
    assert_eq!(effort("extra"), "xhigh");
    assert_eq!(
        effort("minimal"),
        "minimal",
        "Codex's own word passes through"
    );
}

#[test]
fn parzis_tools_get_time_for_the_calls_that_wait_on_a_person() {
    let server = crate::types::ToolServer {
        name: "parzi".into(),
        url: "http://127.0.0.1:1/mcp/t".into(),
        token: "t".into(),
        shell: true,
    };
    let cfg = tools_config(&server);
    let entry = &cfg["mcp_servers"]["parzi"];
    assert_eq!(entry["url"], "http://127.0.0.1:1/mcp/t");
    let tool = entry["tool_timeout_sec"].as_f64().unwrap();
    assert!(
        tool >= 900.0 + 600.0,
        "an approval wait and the longest shell.exec fit in one call: {tool}"
    );
    let startup = entry["startup_timeout_sec"].as_f64().unwrap();
    assert!((10.0..=120.0).contains(&startup), "{startup}");
    assert_eq!(
        entry.as_object().unwrap().len(),
        3,
        "nothing else rides along: {entry}"
    );
}

struct Gate(PermissionDecision, std::sync::Mutex<Vec<PermissionRequest>>);

#[async_trait::async_trait]
impl PermissionGate for Gate {
    async fn decide(&self, r: PermissionRequest) -> PermissionDecision {
        self.1.lock().unwrap().push(r);
        self.0.clone()
    }
}

fn spec() -> TurnSpec {
    TurnSpec {
        cwd: std::env::temp_dir(),
        model: Some("gpt-5.5".into()),
        effort: Some("high".into()),
        instructions: Some("be brief".into()),
        resume: None,
        prompt: "hi".into(),
        images: vec![],
        compact: false,
        folders: vec![],
        tools: None,
    }
}

async fn send(w: &mut (impl AsyncWriteExt + Unpin), v: Value) {
    w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
}

async fn read(
    lines: &mut tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
) -> Value {
    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
}

#[tokio::test]
async fn a_turn_maps_items_asks_for_edits_and_ends() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let start = read(&mut lines).await;
        assert_eq!(start["method"], "thread/start");
        assert_eq!(start["params"]["approvalPolicy"], "untrusted");
        assert_eq!(start["params"]["developerInstructions"], "be brief");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": start["id"], "result": {"thread": {"id": "th1"}}}),
        )
        .await;
        let turn = read(&mut lines).await;
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(turn["params"]["effort"], "high");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": turn["id"], "result": {"turn": {"id": "tu1"}}}),
        )
        .await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/started", "params": {"threadId": "th1", "item": {"type": "fileChange", "id": "f1", "changes": [{"path": "src/a.rs"}]}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "id": 77, "method": "item/fileChange/requestApproval", "params": {"threadId": "th1", "turnId": "tu1", "itemId": "f1"}})).await;
        let approval = read(&mut lines).await;
        assert_eq!(approval["id"], 77);
        assert_eq!(approval["result"]["decision"], "accept");
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/completed", "params": {"threadId": "th1", "item": {"type": "fileChange", "id": "f1", "status": "completed", "changes": [{"path": "src/a.rs"}]}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/started", "params": {"threadId": "th1", "item": {"type": "commandExecution", "id": "c1", "command": "cargo test"}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/completed", "params": {"threadId": "th1", "item": {"type": "commandExecution", "id": "c1", "status": "completed", "exitCode": 1, "aggregatedOutput": "1 failed"}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/agentMessage/delta", "params": {"threadId": "th1", "delta": "Do"}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "item/completed", "params": {"threadId": "th1", "item": {"type": "agentMessage", "id": "m1", "text": "Done."}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "thread/tokenUsage/updated", "params": {"threadId": "th1", "tokenUsage": {"last": {"inputTokens": 100, "outputTokens": 20}, "modelContextWindow": 272000}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "account/rateLimits/updated", "params": {"rateLimits": {"primary": {"usedPercent": 12, "windowDurationMins": 300, "resetsAt": 1_800_000_000u64}, "secondary": {"usedPercent": 40, "windowDurationMins": 10080}}}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "turn/completed", "params": {"threadId": "th1", "turn": {"id": "tu1", "status": "completed"}}})).await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let end = drive(
        &peer,
        &mut incoming,
        &spec(),
        gate.clone(),
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    server.await.unwrap();
    let asked = gate.1.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].paths,
        vec!["src/a.rs".to_string()],
        "lease gate sees the file"
    );
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    assert!(got.contains(&ProviderEvent::Session {
        resume: json!({"thread_id": "th1"})
    }));
    assert!(got.contains(&ProviderEvent::Message("Done.".into())));
    assert!(got.iter().any(|e| matches!(e, ProviderEvent::ToolFinished { id, ok: false, output, .. } if id == "c1" && output == "1 failed")));
    assert!(got.contains(&ProviderEvent::Context {
        used: 120,
        limit: 272_000
    }));
    let limits = got
        .iter()
        .find_map(|e| match e {
            ProviderEvent::Limits(w) => Some(w.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (limits[0].label.as_str(), limits[1].label.as_str()),
        ("Session", "Weekly")
    );
}

#[tokio::test]
async fn a_failed_turn_is_classed_by_codex_error_info() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let start: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": start["id"], "result": {"thread": {"id": "th1"}}}),
        )
        .await;
        let turn: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": turn["id"], "result": {"turn": {"id": "tu1"}}}),
        )
        .await;
        send(&mut w, json!({"jsonrpc": "2.0", "method": "turn/completed", "params": {"threadId": "th1", "turn": {"id": "tu1", "status": "failed", "error": {"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"}}}})).await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let err = drive(
        &peer,
        &mut incoming,
        &spec(),
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::RateLimit);
    assert_eq!(err.message, "You've hit your usage limit.");
    server.await.unwrap();
}

async fn resume_fails_with(message: &'static str) -> ProviderError {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let resume = read(&mut lines).await;
        assert_eq!(resume["method"], "thread/resume");
        send(&mut w, json!({"jsonrpc": "2.0", "id": resume["id"], "error": {"code": -32600, "message": message}})).await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut s = spec();
    s.resume = Some(json!({"thread_id": "th0"}));
    let err = drive(
        &peer,
        &mut incoming,
        &s,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    server.await.unwrap();
    err
}

#[tokio::test]
async fn only_a_missing_thread_is_a_lost_conversation() {
    let lost = resume_fails_with("no rollout found for thread id th0").await;
    assert_eq!(lost.class, ErrorClass::SessionLost);
    let other = resume_fails_with("config.toml is malformed").await;
    assert_ne!(other.class, ErrorClass::SessionLost);
    assert!(other.message.contains("malformed"), "{other}");
}

#[tokio::test]
async fn a_stop_while_the_thread_starts_sends_no_turn() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let server = tokio::spawn(async move {
        let (r, _w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let start = read(&mut lines).await;
        assert_eq!(start["method"], "thread/start");
        stop.cancel();
        let next = tokio::time::timeout(Duration::from_millis(300), lines.next_line()).await;
        assert!(next.is_err(), "nothing follows a stop: {next:?}");
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let end = drive(&peer, &mut incoming, &spec(), gate, &tx, &cancel)
        .await
        .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    server.await.unwrap();
}

#[test]
fn error_info_with_data_is_still_classed() {
    let e = turn_error(
        &json!({"message": "stream dropped", "codexErrorInfo": {"responseStreamConnectionFailed": {"httpStatusCode": 502}}}),
    );
    assert_eq!(e.class, ErrorClass::Overloaded);
    let e = turn_error(&json!({"message": "401", "codexErrorInfo": "unauthorized"}));
    assert_eq!(e.class, ErrorClass::Auth);
}
