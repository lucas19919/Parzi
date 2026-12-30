use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::types::{PermissionDecision, PermissionRequest, ProviderEvent};

use super::args::{claude_md, effort};
use super::turn::permission_request;
use super::usage::{oauth_windows, usage_windows};

struct Gate(PermissionDecision);

#[async_trait::async_trait]
impl PermissionGate for Gate {
    async fn decide(&self, _r: PermissionRequest) -> PermissionDecision {
        self.0.clone()
    }
}

fn spec() -> TurnSpec {
    TurnSpec {
        cwd: std::env::temp_dir(),
        model: None,
        effort: None,
        instructions: None,
        resume: None,
        prompt: "hi".into(),
        images: vec![],
        compact: false,
        folders: vec![],
        tools: None,
    }
}

async fn fake_cli(io: tokio::io::DuplexStream, script: Vec<Value>) -> Vec<Value> {
    let (r, mut w) = tokio::io::split(io);
    let mut lines = BufReader::new(r).lines();
    let mut seen = vec![];
    let init: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let rid = init["request_id"].as_str().unwrap().to_string();
    seen.push(init);
    let ok = json!({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {}}});
    w.write_all(format!("{ok}\n").as_bytes()).await.unwrap();
    let prompt: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    // Like --replay-user-messages: echo the prompt, first unless the
    // script places it with an "_echo" step.
    let echo = json!({"type": "user", "isReplay": true, "message": prompt["message"].clone()});
    seen.push(prompt);
    let mut script = script;
    if !script.iter().any(|m| m["type"] == "_echo") {
        script.insert(0, json!({"type": "_echo"}));
    }
    for msg in script {
        let msg = if msg["type"] == "_echo" {
            echo.clone()
        } else {
            msg
        };
        let is_permission = msg["type"] == "control_request";
        w.write_all(format!("{msg}\n").as_bytes()).await.unwrap();
        if is_permission {
            seen.push(serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap());
        }
    }
    seen
}

async fn answer_init_with_key(io: tokio::io::DuplexStream) -> Option<String> {
    let (r, mut w) = tokio::io::split(io);
    let mut lines = BufReader::new(r).lines();
    let init: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let account = json!({"tokenSource": "none", "apiKeySource": "ANTHROPIC_API_KEY"});
    let ok = json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": init["request_id"], "response": {"account": account}}});
    w.write_all(format!("{ok}\n").as_bytes()).await.unwrap();
    lines.next_line().await.unwrap()
}

#[tokio::test]
async fn a_key_is_refused_on_a_subscription_before_the_prompt_goes_out() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cli = tokio::spawn(answer_init_with_key(theirs));
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let err = drive(
        r,
        w,
        &spec(),
        Billing::Subscription,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::Auth);
    assert!(err.message.contains("API key"), "{}", err.message);
    let next = cli.await.unwrap();
    assert!(
        !next.as_deref().unwrap_or("").contains("\"type\":\"user\""),
        "{next:?}"
    );
}

#[test]
fn every_window_in_a_rate_limit_event_is_read() {
    // Shape sent by Claude Code 2.1.316: the top level names only the
    // window nearest its threshold, the rest sit under unifiedWindows.
    let info = json!({"status": "allowed_warning", "resetsAt": 1_794_009_600u64, "rateLimitType": "seven_day", "utilization": 0.97,
    "unifiedWindows": {
        "five_hour": {"utilization": 0.01, "resetsAt": 1_793_805_000u64, "status": "allowed"},
        "seven_day": {"utilization": 0.97, "resetsAt": 1_794_009_600u64, "status": "allowed_warning"},
        "seven_day_opus": {"resetsAt": 1_794_009_600u64, "status": "rejected"}
    }});
    let got = usage_windows(&info);
    let find = |l: &str| got.iter().find(|(w, _)| w.label == l).cloned().unwrap();
    assert_eq!(got.len(), 3);
    assert!((find("Session").0.used_percent - 1.0).abs() < 1e-9);
    assert!((find("Weekly").0.used_percent - 97.0).abs() < 1e-9);
    let (opus, rejected) = find("Weekly Opus");
    assert!(rejected && (opus.used_percent - 100.0).abs() < 1e-9);
    assert_eq!(opus.models, ["opus"], "it limits Opus only");
    // An older CLI with only the top-level window still counts.
    let old = usage_windows(
        &json!({"status": "allowed", "rateLimitType": "five_hour", "utilization": 0.37}),
    );
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].0.label, "Session");
}

#[test]
fn the_handshake_decides_what_a_turn_would_bill() {
    let init = |account: Value| json!({"account": account});
    let keyed = || {
        let mut s = ProviderStatus::new(ID, State::Ready, "");
        s.account = Some("API key".into());
        s
    };

    let mut s = ProviderStatus::new(ID, State::Ready, "");
    s.account = Some("Claude Max".into());
    settle_login(&mut s, &init(json!({"apiKeySource": "ANTHROPIC_API_KEY"})));
    assert_eq!(s.account.as_deref(), Some("API key"));

    // A key only in settings.json, which turns skip, over a real login.
    let mut s = keyed();
    settle_login(
        &mut s,
        &init(json!({"tokenSource": "claude.ai", "subscriptionType": "max"})),
    );
    assert_eq!(s.account.as_deref(), Some("Claude Max"));
    assert_eq!(s.state, State::Ready);

    // The same key with no login behind it: a turn would have nothing.
    let mut s = keyed();
    settle_login(&mut s, &init(json!({"tokenSource": "none"})));
    assert_eq!(s.state, State::SignedOut);
}

#[tokio::test]
async fn a_turn_streams_every_tool_call_and_asks_the_gate() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let script = vec![
        json!({"type": "system", "subtype": "hook_started"}),
        json!({"type": "system", "subtype": "init", "session_id": "sess-1"}),
        json!({"type": "control_request", "request_id": "p1", "request": {"subtype": "can_use_tool", "tool_name": "Edit", "input": {"file_path": "a.txt"}, "tool_use_id": "t1"}}),
        json!({"type": "stream_event", "parent_tool_use_id": null, "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Grüße"}}}),
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m1", "content": [
            {"type": "text", "text": "Grüße"},
            {"type": "tool_use", "id": "t1", "name": "Edit", "input": {"file_path": "a.txt"}},
            {"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "ls"}}
        ], "usage": {"input_tokens": 10, "output_tokens": 5}}}),
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m1", "content": [], "usage": {"input_tokens": 10, "output_tokens": 5}}}),
        json!({"type": "user", "parent_tool_use_id": null, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"},
            {"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": "a.txt"}], "is_error": true}
        ]}}),
        json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "rateLimitType": "five_hour", "utilization": 0.37, "resetsAt": 1_800_000_000u64}}),
        json!({"type": "result", "subtype": "success", "is_error": false, "total_cost_usd": 0.01, "modelUsage": {"claude-opus-5": {"contextWindow": 200000}}}),
    ];
    let cli = tokio::spawn(fake_cli(theirs, script));
    let (r, w) = tokio::io::split(ours);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let end = drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    let seen = cli.await.unwrap();
    assert_eq!(seen[0]["request"]["subtype"], "initialize");
    assert_eq!(seen[1]["message"]["content"], "hi");
    assert_eq!(seen[2]["response"]["response"]["behavior"], "allow");
    assert_eq!(seen[2]["response"]["request_id"], "p1");
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    let started: Vec<_> = got
        .iter()
        .filter(|e| matches!(e, ProviderEvent::ToolStarted { .. }))
        .collect();
    assert_eq!(started.len(), 2, "both tool calls: {got:?}");
    assert!(got.contains(&ProviderEvent::Session {
        resume: json!({"session_id": "sess-1"})
    }));
    assert!(got.contains(&ProviderEvent::Message("Grüße".into())));
    assert!(got
        .iter()
        .any(|e| matches!(e, ProviderEvent::ToolFinished { id, ok: false, .. } if id == "t2")));
    let usage: Vec<_> = got
        .iter()
        .filter(|e| matches!(e, ProviderEvent::Usage { cost_usd: None, .. }))
        .collect();
    assert_eq!(usage.len(), 1, "one API call counted once");
    assert!(
        got.contains(&ProviderEvent::Usage {
            input: 0,
            output: 0,
            cost_usd: Some(0.01)
        }),
        "a turn on a key costs what the CLI says"
    );
    assert!(got.iter().any(|e| matches!(e, ProviderEvent::Limits(w) if w[0].label == "Session" && (w[0].used_percent - 37.0).abs() < 0.01)));
    assert!(got.contains(&ProviderEvent::Context {
        used: 15,
        limit: 200_000
    }));
}

#[tokio::test]
async fn a_turn_on_a_plan_costs_nothing() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let script = vec![
        json!({"type": "system", "subtype": "init", "session_id": "s", "apiKeySource": "none"}),
        json!({"type": "result", "subtype": "success", "is_error": false, "total_cost_usd": 0.0128}),
    ];
    let cli = tokio::spawn(fake_cli(theirs, script));
    let (r, w) = tokio::io::split(ours);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    cli.await.unwrap();
    drop(tx);
    while let Some(e) = rx.recv().await {
        assert!(
            !matches!(
                e,
                ProviderEvent::Usage {
                    cost_usd: Some(_),
                    ..
                }
            ),
            "{e:?}"
        );
    }
}

async fn run_script(script: Vec<Value>) -> (TurnEnd, Vec<ProviderEvent>) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cli = tokio::spawn(fake_cli(theirs, script));
    let (r, w) = tokio::io::split(ours);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let end = drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    cli.await.unwrap();
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    (end, got)
}

#[test]
fn the_plan_usage_reads_as_its_windows() {
    let v = json!({
        "five_hour": {"utilization": 37.0, "resets_at": "2026-11-22T14:00:00.000000+00:00"},
        "seven_day": {"utilization": 61, "resets_at": "2026-11-27T09:00:00+00:00"},
        "seven_day_opus": null,
        "seven_day_sonnet": {"utilization": 12.5},
    });
    let w = oauth_windows(&v);
    let labels: Vec<&str> = w.iter().map(|w| w.label.as_str()).collect();
    assert_eq!(labels, ["Session", "Weekly", "Weekly Sonnet"]);
    assert!((w[0].used_percent - 37.0).abs() < 1e-9);
    assert_eq!(w[0].resets_at, Some(1_795_356_000));
    assert!(w[2].resets_at.is_none());
    assert!(oauth_windows(&json!({"error": "nope"})).is_empty());
    let extra = oauth_windows(&json!({
        "five_hour": {"utilization": 5.0},
        "extra_usage": {"is_enabled": true, "utilization": 40.0},
    }));
    assert_eq!(
        extra.last().map(|w| w.label.as_str()),
        Some("Monthly extra")
    );
    assert_eq!(
        oauth_windows(&json!({"extra_usage": {"is_enabled": false, "utilization": 9.0}})).len(),
        0
    );
}

#[tokio::test]
async fn a_result_before_our_message_is_echoed_is_not_ours() {
    // On resume Claude first runs an empty turn for agents the last
    // process left behind, then answers us.
    let (end, got) = run_script(vec![
        json!({"type": "system", "subtype": "task_notification", "status": "stopped"}),
        json!({"type": "system", "subtype": "init", "session_id": "s"}),
        json!({"type": "result", "subtype": "success", "is_error": false, "result": ""}),
        json!({"type": "_echo"}),
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m1", "content": [{"type": "text", "text": "Here is the status"}]}}),
        json!({"type": "result", "subtype": "success", "is_error": false}),
    ])
    .await;
    assert_eq!(end, TurnEnd::Completed);
    assert!(
        got.contains(&ProviderEvent::Message("Here is the status".into())),
        "{got:?}"
    );
}

#[tokio::test]
async fn background_agents_keep_the_turn_open_until_claude_reports() {
    let agent = json!({"task_id": "a1", "task_type": "local_agent", "description": "Review"});
    let (end, got) = run_script(vec![
        json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [agent]}),
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m1", "content": [{"type": "text", "text": "LAUNCHED"}]}}),
        json!({"type": "result", "subtype": "success", "is_error": false, "total_cost_usd": 0.01}),
        json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}),
        json!({"type": "system", "subtype": "init", "session_id": "s"}),
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"id": "m2", "content": [{"type": "text", "text": "REPORTED"}]}}),
        json!({"type": "result", "subtype": "success", "is_error": false, "total_cost_usd": 0.03}),
    ])
    .await;
    assert_eq!(end, TurnEnd::Completed);
    assert!(got.contains(&ProviderEvent::Message("LAUNCHED".into())));
    assert!(
        got.contains(&ProviderEvent::Message("REPORTED".into())),
        "{got:?}"
    );
    let cost: f64 = got
        .iter()
        .filter_map(|e| match e {
            ProviderEvent::Usage {
                cost_usd: Some(c), ..
            } => Some(*c),
            _ => None,
        })
        .sum();
    assert!(
        (cost - 0.03).abs() < 1e-9,
        "cumulative cost counted once: {cost}"
    );
}

#[test]
fn the_effort_pill_speaks_claude() {
    assert_eq!(effort("extra"), "xhigh");
    assert_eq!(effort("ultra"), "max");
    assert_eq!(effort("high"), "high");
    assert_eq!(effort("max"), "max", "Claude's own word passes through");
}

#[tokio::test]
async fn a_failed_turn_says_what_the_vendor_said() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let script = vec![json!({
        "type": "result", "subtype": "success", "is_error": true,
        "result": "Invalid API key · Please run /login", "api_error_status": 401
    })];
    let cli = tokio::spawn(fake_cli(theirs, script));
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let err = drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::Auth);
    assert!(
        err.message.contains("Invalid API key") && err.message.contains("401"),
        "{err}"
    );
    cli.await.unwrap();
}

#[test]
fn edits_name_the_file_for_the_lease_gate() {
    let req = json!({"subtype": "can_use_tool", "tool_name": "Write", "input": {"file_path": "src/a.rs", "content": "x"}, "tool_use_id": "t9"});
    let (r, input) = permission_request(&req);
    assert_eq!(r.paths, vec!["src/a.rs".to_string()]);
    assert_eq!(input["content"], "x");
    let req = json!({"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "rm -rf target"}});
    let (r, _) = permission_request(&req);
    assert!(r.paths.is_empty());
    assert_eq!(r.title, "Run `rm -rf target`");
}

#[tokio::test]
async fn a_subagents_tools_and_tokens_count_but_its_words_do_not() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let script = vec![
        json!({"type": "system", "subtype": "init", "session_id": "s"}),
        json!({"type": "assistant", "parent_tool_use_id": "task-1", "message": {"id": "sub-1", "content": [
            {"type": "text", "text": "subagent musing"},
            {"type": "tool_use", "id": "t9", "name": "Bash", "input": {"command": "echo x > held.rs"}}
        ], "usage": {"input_tokens": 7, "output_tokens": 3}}}),
        json!({"type": "user", "parent_tool_use_id": "task-1", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t9", "content": "done"}
        ]}}),
        json!({"type": "result", "subtype": "success", "is_error": false}),
    ];
    let cli = tokio::spawn(fake_cli(theirs, script));
    let (r, w) = tokio::io::split(ours);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    cli.await.unwrap();
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    assert!(got
        .iter()
        .any(|e| matches!(e, ProviderEvent::ToolStarted { id, .. } if id == "t9")));
    assert!(got
        .iter()
        .any(|e| matches!(e, ProviderEvent::ToolFinished { id, .. } if id == "t9")));
    assert!(got.contains(&ProviderEvent::Usage {
        input: 7,
        output: 3,
        cost_usd: None
    }));
    assert!(
        !got.iter()
            .any(|e| matches!(e, ProviderEvent::Message(t) if t.contains("musing"))),
        "{got:?}"
    );
}

#[tokio::test]
async fn a_conversation_claude_no_longer_has_is_session_lost() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cli = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let _initialize = lines.next_line().await;
        let lost = json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
            "num_turns": 0, "errors": ["No conversation found with session ID: gone"]});
        w.write_all(format!("{lost}\n").as_bytes()).await.unwrap();
    });
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let mut s = spec();
    s.resume = Some(json!({"session_id": "gone"}));
    let err = drive(
        r,
        w,
        &s,
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::SessionLost);
    assert!(err.message.contains("No conversation found"), "{err}");
    cli.await.unwrap();
}

#[tokio::test]
async fn a_cli_that_dies_at_start_is_a_process_failure() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cli = tokio::spawn(async move {
        let (r, _w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let _initialize = lines.next_line().await;
    });
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let err = drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::Process, "{err}");
    cli.await.unwrap();
}

fn no_files() -> TurnFiles {
    TurnFiles {
        dir: std::env::temp_dir().join(format!("parzi-no-turn-{}", uuid::Uuid::new_v4())),
        instructions: None,
        mcp: None,
    }
}

#[test]
fn a_turn_starts_claude_with_nothing_pre_approved() {
    let args = turn_args(&spec(), &no_files()).unwrap();
    let has = |a: &str| args.iter().any(|x| x == a);
    let mode = args.iter().position(|x| x == "--permission-mode").unwrap();
    assert_eq!(args[mode + 1], "default");
    assert!(
        has("--setting-sources=") && has("--strict-mcp-config"),
        "{args:?}"
    );
}

#[test]
fn model_and_effort_ride_as_one_argument_and_cannot_pose_as_flags() {
    let s = TurnSpec {
        model: Some("opus[1m]".into()),
        effort: Some("extra".into()),
        ..spec()
    };
    let args = turn_args(&s, &no_files()).unwrap();
    assert!(args.contains(&"--model=opus[1m]".to_string()), "{args:?}");
    assert!(args.contains(&"--effort=xhigh".to_string()), "{args:?}");
    for bad in [
        "--dangerously-skip-permissions",
        "opus x",
        "opus\n",
        "a\u{7}",
    ] {
        let s = TurnSpec {
            model: Some(bad.into()),
            ..spec()
        };
        let err = turn_args(&s, &no_files()).unwrap_err();
        assert_eq!(err.class, ErrorClass::BadRequest, "{bad:?}");
    }
    let s = TurnSpec {
        effort: Some("-x".into()),
        ..spec()
    };
    assert!(turn_args(&s, &no_files()).is_err());
}

#[tokio::test]
async fn a_stop_during_startup_sends_no_prompt_and_closes_input() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let cli = tokio::spawn(async move {
        let (r, _w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let init: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(init["request"]["subtype"], "initialize");
        stop.cancel();
        let next = tokio::time::timeout(Duration::from_secs(2), lines.next_line()).await;
        assert!(
            matches!(next, Ok(Ok(None))),
            "input closes with no prompt: {next:?}"
        );
    });
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let end = drive(r, w, &spec(), Billing::ApiKey, gate, &tx, &cancel)
        .await
        .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    cli.await.unwrap();
}

#[tokio::test]
async fn a_failed_turn_still_closes_claudes_input() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cli = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let init: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let ok = json!({"type": "control_response", "response": {"subtype": "success", "request_id": init["request_id"], "response": {}}});
        w.write_all(format!("{ok}\n").as_bytes()).await.unwrap();
        let _prompt = lines.next_line().await.unwrap();
        let failed = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": "boom"});
        w.write_all(format!("{failed}\n").as_bytes()).await.unwrap();
        let next = tokio::time::timeout(Duration::from_secs(2), lines.next_line()).await;
        assert!(matches!(next, Ok(Ok(None))), "input stays open: {next:?}");
    });
    let (r, w) = tokio::io::split(ours);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let gate: Arc<dyn PermissionGate> = Arc::new(Gate(PermissionDecision::Allow));
    let err = drive(
        r,
        w,
        &spec(),
        Billing::ApiKey,
        gate,
        &tx,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(err.message.contains("boom"), "{err}");
    cli.await.unwrap();
}

#[tokio::test]
async fn a_control_that_times_out_leaves_no_waiter() {
    let (ours, _theirs) = tokio::io::duplex(1 << 16);
    let (r, w) = tokio::io::split(ours);
    let (link, _incoming) = Link::start(r, w);
    let err = link
        .control(json!({"subtype": "x"}), Duration::from_millis(20))
        .await
        .unwrap_err();
    assert_eq!(err.class, ErrorClass::Process);
    assert!(link.waiters.lock().unwrap().is_empty());
}

#[test]
fn models_come_with_their_effort_levels() {
    let init = json!({"models": [
        {"value": "default", "displayName": "Default (recommended)"},
        {"value": "opus[1m]", "displayName": "Opus (1M context)", "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]}
    ]});
    let m = models_from_init(&init);
    assert_eq!(m.len(), 2);
    assert!(m[0].is_default);
    assert_eq!(m[1].efforts.len(), 5);
}

#[test]
fn a_repo_s_claude_md_files_ride_along_outermost_first() {
    let root = std::env::temp_dir().join(format!("parzi-claudemd-{}", std::process::id()));
    let app = root.join("app");
    std::fs::create_dir_all(app.join(".claude")).unwrap();
    std::fs::write(root.join("CLAUDE.md"), "outer rule").unwrap();
    std::fs::write(app.join(".claude").join("CLAUDE.md"), "inner rule").unwrap();
    std::fs::write(app.join("CLAUDE.local.md"), "local rule").unwrap();
    std::fs::write(app.join("AGENTS.md"), "not for Claude").unwrap();
    let text = claude_md(&app).expect("the files are found");
    let at = |s: &str| {
        text.find(s)
            .unwrap_or_else(|| panic!("{s} missing: {text}"))
    };
    assert!(at("outer rule") < at("inner rule") && at("inner rule") < at("local rule"));
    assert!(!text.contains("not for Claude"));
    let spec = TurnSpec {
        instructions: Some("parzi brief".into()),
        cwd: app.clone(),
        tools: Some(crate::types::ToolServer {
            name: "parzi".into(),
            url: "http://127.0.0.1:1/mcp/t".into(),
            token: "t".into(),
            shell: true,
        }),
        ..spec()
    };
    let files = TurnFiles::write(&spec).unwrap();
    let written = std::fs::read_to_string(files.instructions.as_ref().unwrap()).unwrap();
    let scratch = files.dir.clone();
    drop(files);
    assert!(!scratch.exists(), "the turn's scratch outlived it");
    assert!(written.contains("parzi brief") && written.contains("outer rule"));
    assert!(written.starts_with("Parzi rules override"));
    assert!(
        written.contains("mcp__parzi__shell_exec"),
        "the rule names the tool Claude can call: {written}"
    );
    let no_shell = TurnSpec {
        tools: spec
            .tools
            .clone()
            .map(|t| crate::types::ToolServer { shell: false, ..t }),
        ..spec.clone()
    };
    let bare = TurnSpec {
        tools: None,
        ..spec.clone()
    };
    for other in [no_shell, bare] {
        let files = TurnFiles::write(&other).unwrap();
        let written = std::fs::read_to_string(files.instructions.as_ref().unwrap()).unwrap();
        assert!(
            !written.contains("shell_exec") && !written.contains("shell.exec"),
            "no shell rule without Parzi's shell: {written}"
        );
        drop(files);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn claude_s_own_shell_is_hidden_while_parzi_serves_the_shell() {
    let files = TurnFiles {
        dir: std::env::temp_dir().join(format!("parzi-no-turn-{}", uuid::Uuid::new_v4())),
        instructions: None,
        mcp: Some(std::env::temp_dir().join("mcp.json")),
    };
    let server = |shell| crate::types::ToolServer {
        name: "parzi".into(),
        url: "http://127.0.0.1:1/mcp/t".into(),
        token: "t".into(),
        shell,
    };
    let with = TurnSpec {
        tools: Some(server(true)),
        ..spec()
    };
    let args = turn_args(&with, &files).unwrap();
    let off = args
        .iter()
        .find_map(|a| a.strip_prefix("--disallowedTools="))
        .unwrap_or_else(|| panic!("no --disallowedTools: {args:?}"));
    let off: Vec<&str> = off.split(',').collect();
    for native in ["Bash", "PowerShell", "Monitor", "BashOutput"] {
        assert!(off.contains(&native), "{native} stays on: {off:?}");
    }
    assert!(
        !off.contains(&"KillShell"),
        "KillShell is TaskStop now, which also stops background agents"
    );
    let allowed = args.iter().position(|a| a == "--allowedTools").unwrap();
    assert_eq!(args[allowed + 1], "mcp__parzi");
    let without = TurnSpec {
        tools: Some(server(false)),
        ..spec()
    };
    let args = turn_args(&without, &files).unwrap();
    assert!(
        !args.iter().any(|a| a.starts_with("--disallowedTools")),
        "Claude keeps its shell when Parzi offers none: {args:?}"
    );
}
