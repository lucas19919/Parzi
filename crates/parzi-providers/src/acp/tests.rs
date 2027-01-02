use super::*;
use crate::types::ToolServer;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

use crate::billing::AgentEnv;
use crate::jsonrpc::RpcError;
use crate::types::{ModelInfo, PermissionDecision, PermissionRequest, ProviderEvent};

use super::agents::nowhere;
use super::log_watch::{last_log_line, logged_error, LoggedFailure, LOG_STUCK_AFTER};
use super::pool::LIVE;
use super::probes::{cursor_read, gemini_auth_type, grok_read, opencode_read};
use super::turn::{option_for, POST_USAGE_SETTLE};
use super::updates::tool_ok;

fn listed(id: &str, name: &str, default: bool) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        name: name.into(),
        is_default: default,
        efforts: default_efforts(),
        ..Default::default()
    }
}

#[test]
fn a_model_listed_per_effort_shows_once_with_its_efforts() {
    let shown = collapse_variants(vec![
        listed("gemini-4-neon-high", "Gemini 4 Neon (High)", false),
        listed("gemini-4-neon-xhigh", "Gemini 4 Neon (XHigh)", false),
        listed("gemini-4-neon-medium", "Gemini 4 Neon (Medium)", true),
        listed("gemini-4-neon-low", "Gemini 4 Neon (Low)", false),
        listed("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)", false),
        listed("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)", false),
        listed("solo-high", "Solo (High)", false),
        listed("grok-4.7", "Grok 4.7", false),
    ]);
    let rows: Vec<(&str, &str, Vec<&str>, bool)> = shown
        .iter()
        .map(|m| {
            (
                m.id.as_str(),
                m.name.as_str(),
                m.efforts.iter().map(String::as_str).collect(),
                m.variants,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "gemini-4-neon",
                "Gemini 4 Neon",
                vec!["low", "medium", "high", "xhigh"],
                true
            ),
            (
                "gemini-3.8-flash",
                "Gemini 3.8 Flash",
                vec!["low", "high"],
                true
            ),
            // A single variant, or a model with no effort in its name, stays as listed.
            (
                "solo-high",
                "Solo (High)",
                default_efforts().iter().map(String::as_str).collect(),
                false
            ),
            (
                "grok-4.7",
                "Grok 4.7",
                default_efforts().iter().map(String::as_str).collect(),
                false
            ),
        ]
    );
    assert!(
        shown[0].is_default,
        "the default variant makes its family the default"
    );
    // Collapsing twice (a cached list) changes nothing.
    assert_eq!(collapse_variants(shown.clone()), shown);
}

#[test]
fn a_family_runs_the_variant_for_the_chosen_effort() {
    let shown = collapse_variants(vec![
        listed("gemini-4-neon-high", "Gemini 4 Neon (High)", false),
        listed("gemini-4-neon-medium", "Gemini 4 Neon (Medium)", false),
        listed("gemini-4-neon-low", "Gemini 4 Neon (Low)", false),
        listed("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)", false),
        listed("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)", false),
    ]);
    let pick = |id: &str, effort: Option<&str>| variant_for(&shown, id, effort);
    assert_eq!(
        pick("gemini-4-neon", Some("high")).as_deref(),
        Some("gemini-4-neon-high")
    );
    assert_eq!(
        pick("gemini-4-neon", Some("max")).as_deref(),
        Some("gemini-4-neon-medium"),
        "an effort it lacks runs medium"
    );
    assert_eq!(
        pick("gemini-4-neon", None).as_deref(),
        Some("gemini-4-neon-medium")
    );
    assert_eq!(
        pick("gemini-3.8-flash", None).as_deref(),
        Some("gemini-3.8-flash-low"),
        "no medium: its lowest"
    );
    // A saved variant id, or any other model, runs as it is.
    assert_eq!(pick("gemini-4-neon-high", Some("low")), None);
    assert_eq!(pick("grok-4.7", Some("high")), None);
}

struct Gate(PermissionDecision, std::sync::Mutex<Vec<PermissionRequest>>);

#[test]
fn untyped_vendor_failures_are_sniffed() {
    let rate = ProviderError::sniffed(
        ErrorClass::Unknown,
        "OpenCode: Internal error: Rate limit exceeded. {\"errorName\":\"APIError\"}",
    );
    assert_eq!(rate.class, ErrorClass::RateLimit);
    let plain = ProviderError::sniffed(ErrorClass::Unknown, "something odd happened");
    assert_eq!(plain.class, ErrorClass::Unknown);
    let kept = ProviderError::sniffed(ErrorClass::Auth, "Rate limit exceeded");
    assert_eq!(kept.class, ErrorClass::Auth);
}

#[async_trait::async_trait]
impl PermissionGate for Gate {
    async fn decide(&self, r: PermissionRequest) -> PermissionDecision {
        self.1.lock().unwrap().push(r);
        self.0.clone()
    }
}

fn spec(resume: Option<Value>) -> TurnSpec {
    TurnSpec {
        cwd: std::env::temp_dir(),
        model: Some("opencode/big-pickle".into()),
        effort: None,
        instructions: Some("stay in scope".into()),
        resume,
        prompt: "hi".into(),
        images: vec![],
        compact: false,
        folders: vec![],
        tools: Some(ToolServer {
            name: "parzi".into(),
            url: "http://127.0.0.1:1/mcp/t".into(),
            token: "t".into(),
            shell: true,
        }),
    }
}

async fn read(
    lines: &mut tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
) -> Value {
    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
}

async fn send(w: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>, v: Value) {
    w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
}

fn init() -> Value {
    json!({"protocolVersion": 1, "agentCapabilities": {
        "loadSession": true,
        "mcpCapabilities": {"http": true},
        "promptCapabilities": {"image": true},
        "sessionCapabilities": {"resume": {}}
    }})
}

#[tokio::test]
async fn grok_says_its_context_and_cost_under_meta() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        for (input, cached) in [(8000, 0), (9000, 8800)] {
            send(&mut w, json!({"jsonrpc": "2.0", "method": "_x.ai/session_notification", "params": {"sessionId": "S0", "update": {
                "sessionUpdate": "response_completed", "usage": {"input_tokens": input, "cache_read_input_tokens": cached, "output_tokens": 196}
            }}})).await;
        }
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn", "_meta": {"usage": {
                "inputTokens": 17803, "outputTokens": 193, "totalTokens": 35000, "costUsdTicks": 116511200
            }}}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut spec = spec(Some(json!({"session_id": "S0"})));
    spec.model = Some("grok-4.7".into());
    let session = json!({"sessionId": "S0", "models": {"currentModelId": "grok-4.7", "availableModels": [
        {"modelId": "grok-4.7", "_meta": {"totalContextTokens": 256000}}
    ]}});
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("grok").unwrap(),
        &spec,
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session,
            model: Some("grok-4.7".into()),
            commands: vec![],
        }),
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    server.await.unwrap();
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    assert!(got.contains(&ProviderEvent::Context {
        used: 17996,
        limit: 256_000
    }));
    assert!(got.iter().any(|e| matches!(e, ProviderEvent::Usage { input: 17803, output: 193, cost_usd: Some(c) } if (c - 0.011_651_12).abs() < 1e-9)));
}

#[tokio::test]
async fn grok_keeps_the_turn_until_its_background_subagent_reports() {
    // Recorded from grok 1.0.70: the prompt is answered at LAUNCHED, the
    // subagent then asks for a permission, finishes, and wakes Grok.
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        let note = |sid: &str, update: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": update}});
        send(&mut w, note("S0", json!({"sessionUpdate": "subagent_spawned", "subagent_id": "A1", "parent_prompt_id": "P1"}))).await;
        send(&mut w, note("S0", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "LAUNCHED"}}))).await;
        send(&mut w, note("S0", json!({"sessionUpdate": "turn_completed", "prompt_id": "P1", "usage": {"inputTokens": 100, "outputTokens": 5}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                "sessionId": "A1", "toolCall": {"toolCallId": "t1", "title": "Run ls"},
                "options": [{"optionId": "ok", "kind": "allow_once", "name": "Allow"}]
            }}),
        )
        .await;
        let answered = read(&mut lines).await;
        assert_eq!(
            answered["id"], 7,
            "the subagent's ask is answered after the prompt: {answered}"
        );
        send(&mut w, note("A1", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "subagent words"}}))).await;
        send(&mut w, note("S0", json!({"sessionUpdate": "subagent_finished", "subagent_id": "A1", "will_wake": true}))).await;
        send(&mut w, note("S0", json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "REPORTED"}}))).await;
        send(
            &mut w,
            note(
                "S0",
                json!({"sessionUpdate": "turn_completed", "prompt_id": "subagent-completed-A1",
            "usage": {"inputTokens": 200, "outputTokens": 7, "costUsdTicks": 30_000_000}}),
            ),
        )
        .await;
        // Hold the line open: the turn must end on the wake turn, not on a close.
        let _ = tokio::time::timeout(Duration::from_secs(2), lines.next_line()).await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let spec = spec(Some(json!({"session_id": "S0"})));
    let started = std::time::Instant::now();
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("grok").unwrap(),
        &spec,
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({"sessionId": "S0"}),
            model: None,
            commands: vec![],
        }),
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "ended on the wake turn, not the close"
    );
    server.await.unwrap();
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    assert!(
        got.contains(&ProviderEvent::Message("LAUNCHED".into())),
        "{got:?}"
    );
    assert!(
        got.contains(&ProviderEvent::Message("REPORTED".into())),
        "{got:?}"
    );
    assert!(!got
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m.contains("subagent words"))));
    assert!(got.iter().any(|e| matches!(e, ProviderEvent::Usage { input: 200, output: 7, cost_usd: Some(c) } if (c - 0.003).abs() < 1e-9)), "{got:?}");
    assert!(
        !got.iter()
            .any(|e| matches!(e, ProviderEvent::Usage { input: 100, .. })),
        "the first turn is counted once, by its answer"
    );
}

#[tokio::test]
async fn a_live_session_goes_straight_to_the_prompt() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["sessionId"], "S0");
        let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert_eq!(text, "hi", "a live session has its instructions already");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut opened = Opened::default();
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({"sessionId": "S0"}),
            model: Some("opencode/big-pickle".into()),
            commands: vec![],
        }),
        &mut opened,
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    assert_eq!(opened.sid, "S0", "kept for the next turn");
    server.await.unwrap();
}

#[tokio::test]
async fn a_closed_prompt_ends_interrupted_and_another_peer_still_answers() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        drop(w);
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("OpenCode", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({"sessionId": "S0"}),
            model: Some("opencode/big-pickle".into()),
            commands: vec![],
        }),
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    drop(tx);
    let mut notices = vec![];
    while let Some(e) = rx.recv().await {
        if let ProviderEvent::Notice(text) = e {
            notices.push(text);
        }
    }
    assert!(
        notices
            .iter()
            .any(|t| t.contains("exited before it answered")),
        "{notices:?}"
    );
    server.await.unwrap();

    let (client_io, server_io) = tokio::io::duplex(1024);
    let (cr, cw) = tokio::io::split(client_io);
    let (other, _incoming) = Peer::start("Other", cr, cw);
    let (sr, mut sw) = tokio::io::split(server_io);
    let other_server = tokio::spawn(async move {
        let mut lines = BufReader::new(sr).lines();
        let req: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let answer = json!({"jsonrpc": "2.0", "id": req["id"], "result": {"ok": true}});
        sw.write_all(format!("{answer}\n").as_bytes())
            .await
            .unwrap();
    });
    let result = other.request("ping", json!({})).await.unwrap();
    assert_eq!(result["ok"], true);
    other_server.await.unwrap();
}

#[tokio::test]
async fn a_new_session_gets_parzi_tools_instructions_and_a_gate() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let new = read(&mut lines).await;
        assert_eq!(new["method"], "session/new");
        assert_eq!(new["params"]["mcpServers"][0]["type"], "http");
        assert_eq!(new["params"]["mcpServers"][0]["name"], "parzi");
        send(&mut w, json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1", "configOptions": [{"id": "model", "type": "select"}]}})).await;
        let model = read(&mut lines).await;
        assert_eq!(model["method"], "session/set_config_option");
        assert_eq!(model["params"]["value"], "opencode/big-pickle");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": model["id"], "result": {}}),
        )
        .await;
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("<instructions>\nstay in scope"), "{text}");
        let update = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S1", "update": u}});
        send(&mut w, update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "plan"}}))).await;
        send(&mut w, update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Edit"}}))).await;
        send(&mut w, update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ing"}}))).await;
        send(&mut w, update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Edit a.rs", "kind": "edit", "status": "pending", "rawInput": {"path": "a.rs"}}))).await;
        send(&mut w, json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {
            "sessionId": "S1",
            "toolCall": {"toolCallId": "c1", "title": "Edit a.rs", "kind": "edit", "locations": [{"path": "a.rs"}]},
            "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
        }})).await;
        let answer = read(&mut lines).await;
        assert_eq!(answer["id"], 9);
        assert_eq!(answer["result"]["outcome"]["optionId"], "no");
        send(&mut w, update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed", "content": [{"type": "content", "content": {"type": "text", "text": "denied"}}]}))).await;
        send(&mut w, update(json!({"sessionUpdate": "usage_update", "used": 900, "size": 200000, "cost": {"amount": 0.02, "currency": "USD"}}))).await;
        send(&mut w, update(json!({"sessionUpdate": "usage_update", "used": 950, "size": 200000, "cost": {"amount": 0.05, "currency": "USD"}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Deny("lease held".into()),
        std::sync::Mutex::new(vec![]),
    ));
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &spec(None),
        gate.clone(),
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    server.await.unwrap();
    assert_eq!(gate.1.lock().unwrap()[0].paths, vec!["a.rs".to_string()]);
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    assert!(got.contains(&ProviderEvent::Session {
        resume: json!({"session_id": "S1"})
    }));
    assert!(got.contains(&ProviderEvent::Reasoning("plan".into())));
    assert!(got.contains(&ProviderEvent::Message("Editing".into())));
    assert!(got.iter().any(|e| matches!(e, ProviderEvent::ToolFinished { id, ok: false, output, .. } if id == "c1" && output == "denied")));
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
        (cost - 0.05).abs() < 1e-9,
        "a new session bills from zero: {cost}"
    );
    assert!(got.contains(&ProviderEvent::Session {
        resume: json!({"session_id": "S1", "cost": 0.05})
    }));
}

#[tokio::test]
async fn a_resumed_session_skips_the_instructions() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let resume = read(&mut lines).await;
        assert_eq!(resume["method"], "session/resume");
        assert_eq!(resume["params"]["sessionId"], "S0");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": resume["id"], "result": {}}),
        )
        .await;
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["params"]["sessionId"], "S0");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "hi");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "cancelled"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut s = spec(Some(json!({"session_id": "S0"})));
    s.model = None;
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &s,
        gate,
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    server.await.unwrap();
}

#[tokio::test]
async fn an_agent_without_resume_loads_its_session_and_the_replay_is_dropped() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let load = read(&mut lines).await;
        assert_eq!(load["method"], "session/load");
        assert_eq!(load["params"]["sessionId"], "S0");
        let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        send(&mut w, note(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old question"}}))).await;
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old answer"}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": load["id"], "result": {}}),
        )
        .await;
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["params"]["sessionId"], "S0");
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "new answer"}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut s = spec(Some(json!({"session_id": "S0"})));
    s.model = None;
    let load_only = json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}});
    let end = drive(
        &peer,
        &mut incoming,
        &load_only,
        agent("opencode").unwrap(),
        &s,
        gate,
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    let mut said = String::new();
    while let Ok(e) = rx.try_recv() {
        if let ProviderEvent::TextDelta(t) | ProviderEvent::Message(t) = e {
            said.push_str(&t);
        }
    }
    assert!(said.contains("new answer"), "{said}");
    assert!(
        !said.contains("old answer"),
        "the replay is not said again: {said}"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn auth_required_names_the_way_in() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let new = read(&mut lines).await;
        send(&mut w, json!({"jsonrpc": "2.0", "id": new["id"], "error": {"code": -32000, "message": "Authentication required"}})).await;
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
        &init(),
        agent("grok").unwrap(),
        &spec(None),
        gate,
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.class, ErrorClass::Auth);
    assert!(err.message.contains("Grok"), "{err}");
    server.await.unwrap();
}

async fn resume_fails_with(code: i64, message: &'static str) -> ProviderError {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let resume = read(&mut lines).await;
        assert_eq!(resume["method"], "session/resume");
        send(&mut w, json!({"jsonrpc": "2.0", "id": resume["id"], "error": {"code": code, "message": message}})).await;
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
        &init(),
        agent("opencode").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        gate,
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap_err();
    server.await.unwrap();
    err
}

#[tokio::test]
async fn only_a_missing_session_is_a_lost_conversation() {
    let lost = resume_fails_with(-32603, "Session S0 not found").await;
    assert_eq!(lost.class, ErrorClass::SessionLost);
    let coded = resume_fails_with(RpcError::NOT_FOUND, "Resource").await;
    assert_eq!(coded.class, ErrorClass::SessionLost);
    let other = resume_fails_with(-32603, "Internal error: disk full").await;
    assert_ne!(other.class, ErrorClass::SessionLost);
    assert!(other.message.contains("disk full"), "{other}");
}

struct Undecided;

#[async_trait::async_trait]
impl PermissionGate for Undecided {
    async fn decide(&self, _r: PermissionRequest) -> PermissionDecision {
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_stop_answers_a_pending_permission_as_cancelled() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let new = read(&mut lines).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1"}}),
        )
        .await;
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        send(&mut w, json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
            "sessionId": "S1",
            "toolCall": {"toolCallId": "c1", "title": "Run ls", "kind": "execute"},
            "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
        }}))
        .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop.cancel();
        assert_eq!(read(&mut lines).await["method"], "session/cancel");
        let answer = read(&mut lines).await;
        assert_eq!(answer["id"], 5);
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "cancelled"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut s = spec(None);
    s.model = None;
    let mut opened = Opened::default();
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &s,
        Arc::new(Undecided),
        &tx,
        &cancel,
        None,
        &mut opened,
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    assert!(
        opened.stop_answered,
        "an answered stop keeps the agent for the next turn"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn a_stop_while_the_session_opens_sends_no_prompt() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let server = tokio::spawn(async move {
        let (r, _w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        assert_eq!(read(&mut lines).await["method"], "session/new");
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
    let mut opened = Opened::default();
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("opencode").unwrap(),
        &spec(None),
        gate,
        &tx,
        &cancel,
        None,
        &mut opened,
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    assert!(
        !opened.stop_answered,
        "a stop before the prompt leaves the agent mid-request"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn what_the_agent_asks_while_the_session_opens_is_answered() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let new = read(&mut lines).await;
        assert_eq!(new["method"], "session/new");
        send(&mut w, json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
            "sessionId": "S1",
            "toolCall": {"toolCallId": "c0", "title": "Edit a.rs", "kind": "edit", "locations": [{"path": "a.rs"}]},
            "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
        }}))
        .await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": 8, "method": "fs/read_text_file", "params": {}}),
        )
        .await;
        let mut answers = vec![];
        for _ in 0..2 {
            let a = tokio::time::timeout(Duration::from_secs(5), read(&mut lines))
                .await
                .expect("answered while the session opens, not left hanging");
            answers.push(a);
        }
        answers.sort_by_key(|a| a["id"].as_i64());
        assert_eq!(answers[0]["result"]["outcome"]["optionId"], "yes");
        assert_eq!(answers[1]["error"]["code"], -32601);
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "S1"}}),
        )
        .await;
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut s = spec(None);
    s.model = None;
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent("antigravity").unwrap(),
        &s,
        gate.clone(),
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap();
    assert_eq!(end, TurnEnd::Completed);
    server.await.unwrap();
    assert_eq!(gate.1.lock().unwrap().len(), 1, "the gate decided it");
}

#[test]
fn opencode_counts_each_provider_once() {
    let opencode = agent("opencode").unwrap();
    let out = "anthropic/claude-sonnet-4-5\nopenai/gpt-5\nanthropic/claude-opus-4-1\n";
    let s = opencode_read(out, opencode);
    assert_eq!(s.state, State::Ready);
    assert_eq!(s.models.len(), 3);
    assert_eq!(s.account.as_deref(), Some("2 providers connected"));
    assert_eq!(opencode_read("", opencode).state, State::SignedOut);
}

#[tokio::test]
#[ignore = "needs OpenCode installed and signed in"]
async fn opencode_live_lists_models_with_image_support() {
    let opencode = agent("opencode").unwrap();
    let program = process::resolve("opencode").expect("opencode on PATH");
    let s = opencode_status(&program, opencode, &AgentEnv::default()).await;
    assert_eq!(s.state, State::Ready, "{}", s.hint);
    for m in &s.models {
        println!("{} images={:?}", m.id, m.images);
    }
    assert!(
        s.models.iter().all(|m| m.images.is_some()),
        "verbose gives every model's input kinds"
    );
}

#[test]
fn opencode_verbose_says_which_models_see_images() {
    let opencode = agent("opencode").unwrap();
    let out = concat!(
        "opencode/beam-free\n{\n",
        "  \"id\": \"beam-free\",\n",
        "  \"api\": {\"npm\": \"@ai-sdk/openai-compatible\"},\n",
        "  \"capabilities\": {\"input\": {\"text\": true, \"image\": false}}\n}\n",
        "anthropic/claude-sonnet-4-5\n{\n",
        "  \"capabilities\": {\"input\": {\"image\": true}}\n}\n",
    );
    let s = opencode_read(out, opencode);
    let seen: Vec<_> = s.models.iter().map(|m| (m.id.as_str(), m.images)).collect();
    assert_eq!(
        seen,
        [
            ("opencode/beam-free", Some(false)),
            ("anthropic/claude-sonnet-4-5", Some(true))
        ]
    );
}

#[test]
fn grok_models_output_reads_sign_in_and_models() {
    let grok = agent("grok").unwrap();
    let out = "You are logged in with grok.com.\n\nDefault model: grok-4.6\n\nAvailable models:\n  * grok-4.6 (default)\n  - grok-4.5\n";
    let s = grok_read(out, grok);
    assert_eq!(s.state, State::Ready);
    let ids: Vec<(&str, bool)> = s
        .models
        .iter()
        .map(|m| (m.id.as_str(), m.is_default))
        .collect();
    assert_eq!(ids, vec![("grok-4.6", true), ("grok-4.5", false)]);

    let refreshed = format!("Token expired, not logged in; refreshing…\n{out}");
    assert_eq!(
        grok_read(&refreshed, grok).state,
        State::Ready,
        "a refresh on the way is not a sign-out"
    );
    assert_eq!(
        grok_read("You are not logged in. Run `grok login`.\n", grok).state,
        State::SignedOut
    );
    let odd = grok_read("error: network unreachable\n", grok);
    assert_eq!(odd.state, State::Error);
    assert!(odd.hint.contains("network unreachable"), "{}", odd.hint);
}

#[test]
fn a_permission_prompt_ended_after_its_call_ran_is_no_failure() {
    assert!(tool_ok("completed", ""));
    assert!(tool_ok(
        "failed",
        "Tool call was approved but never executed."
    ));
    assert!(!tool_ok("failed", "denied"));
    assert!(!tool_ok("in_progress", ""));
}

#[test]
fn cursor_status_reads_its_json() {
    let cursor = agent("cursor").unwrap();
    let out = "{\n  \"status\": \"unauthenticated\",\n  \"isAuthenticated\": false,\n  \"message\": \"Not logged in\"\n}\n";
    assert_eq!(cursor_read(out, cursor).state, State::SignedOut);
    let signed =
        r#"{"status":"authenticated","isAuthenticated":true,"userInfo":{"email":"a@b.c"}}"#;
    let s = cursor_read(&format!("update available\n{signed}\n"), cursor);
    assert_eq!(s.state, State::Ready);
    assert_eq!(s.account.as_deref(), Some("a@b.c"));
    assert_eq!(cursor_read("boom", cursor).state, State::Error);
}

#[test]
fn models_come_from_the_session_or_its_model_option() {
    let listed = json!({"models": {
        "availableModels": [
            {"modelId": "gemini-3.8-flash-high", "name": "Gemini 3.8 Flash (High)"},
            {"modelId": "gemini-pro-agent", "name": "Gemini 3.1 Pro (High)"}
        ],
        "currentModelId": "gemini-pro-agent"
    }});
    let got = session_models(&listed);
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].name, "Gemini 3.1 Pro (High)");
    assert!(got[1].is_default && !got[0].is_default);

    let option = json!({"configOptions": [
        {"id": "mode", "options": [{"value": "yolo"}]},
        {"id": "model", "currentValue": "b", "options": [{"value": "a", "name": "A"}, {"value": "b"}]}
    ]});
    let got = session_models(&option);
    assert_eq!(
        got.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["A", "b"]
    );
    assert!(got[1].is_default);
    assert!(session_models(&json!({"sessionId": "S"})).is_empty());
}

#[test]
fn a_missing_model_cache_is_not_stale() {
    // Nothing on disk: the empty list already learns through the warm
    // path, so there is nothing for the staleness check to schedule.
    assert!(!cache_stale("no-such-agent-for-staleness-test"));
}

#[test]
fn an_older_server_counts_as_outdated() {
    assert!(setup::version_key("1.3.0") < setup::version_key(setup::ANTIGRAVITY_VERSION));
    assert_eq!(setup::ANTIGRAVITY_VERSION, "1.4.0");
}

#[test]
fn antigravity_sign_in_is_the_auth_type_it_saved() {
    assert_eq!(
        gemini_auth_type(&json!({"auth": {"type": "oauth-personal"}})).as_deref(),
        Some("oauth-personal")
    );
    assert_eq!(
        gemini_auth_type(&json!({"security": {"auth": {"selectedType": "gemini-api-key"}}}))
            .as_deref(),
        Some("gemini-api-key")
    );
    assert_eq!(gemini_auth_type(&json!({"auth": {"type": ""}})), None);
    assert_eq!(gemini_auth_type(&json!({})), None);
}

#[test]
fn an_allow_is_one_action_and_never_a_standing_grant() {
    let always = json!({"optionId": "always", "kind": "allow_always", "name": "Always"});
    let once = json!({"optionId": "once", "kind": "allow_once", "name": "Once"});
    let no = json!({"optionId": "no", "kind": "reject_once", "name": "No"});
    let all = [always.clone(), once, no.clone()];
    assert_eq!(
        option_for(&all, &PermissionDecision::Allow).as_deref(),
        Some("once")
    );
    assert_eq!(
        option_for(&all, &PermissionDecision::Deny("no".into())).as_deref(),
        Some("no")
    );
    let standing_only = [always.clone(), no];
    assert_eq!(
        option_for(&standing_only, &PermissionDecision::Allow).as_deref(),
        Some("no")
    );
    assert_eq!(option_for(&[always], &PermissionDecision::Allow), None);
}

async fn live_turn<F, Fut>(
    agent_id: &str,
    spec: TurnSpec,
    commands: Vec<String>,
    gate: Arc<Gate>,
    other_end: F,
) -> (Result<TurnEnd, ProviderError>, Vec<ProviderEvent>)
where
    F: FnOnce(
            tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
            tokio::io::WriteHalf<tokio::io::DuplexStream>,
        ) -> Fut
        + Send
        + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, w) = tokio::io::split(theirs);
        other_end(BufReader::new(r).lines(), w).await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let end = drive(
        &peer,
        &mut incoming,
        &init(),
        agent(agent_id).unwrap(),
        &spec,
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({"sessionId": "S0"}),
            model: spec.model.clone(),
            commands,
        }),
        &mut Opened::default(),
    )
    .await;
    server.abort();
    drop(tx);
    let mut got = vec![];
    while let Some(e) = rx.recv().await {
        got.push(e);
    }
    (end, got)
}

fn gate() -> Arc<Gate> {
    Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ))
}

#[tokio::test]
async fn grok_compacts_when_asked_and_says_how_much() {
    let mut spec = spec(Some(json!({"session_id": "S0"})));
    spec.model = None;
    spec.compact = true;
    spec.prompt = "the API shape".into();
    let (end, got) = live_turn("grok", spec, vec![], gate(), |mut lines, mut w| async move {
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact the API shape");
        send(&mut w, json!({"jsonrpc": "2.0", "method": "_x.ai/session_notification", "params": {"sessionId": "S0", "update": {
            "sessionUpdate": "auto_compact_completed", "tokens_before": 90000, "tokens_after": 12000
        }}})).await;
        send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})).await;
    })
    .await;
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    assert!(got.contains(&ProviderEvent::Compacted {
        before: Some(90_000),
        after: Some(12_000)
    }));
}

#[tokio::test]
async fn an_agent_that_lists_no_compact_cannot_be_asked_to() {
    let mut spec = spec(Some(json!({"session_id": "S0"})));
    spec.compact = true;
    let (end, _) = live_turn(
        "cursor",
        spec.clone(),
        vec!["review".into()],
        gate(),
        |_l, _w| async {},
    )
    .await;
    assert_eq!(end.unwrap_err().class, ErrorClass::Unsupported);
    let (end, _) = live_turn(
        "cursor",
        spec,
        vec!["compact".into()],
        gate(),
        |mut lines, mut w| async move {
            let prompt = read(&mut lines).await;
            assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact hi");
            send(
                &mut w,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
        },
    )
    .await;
    assert_eq!(end.unwrap(), TurnEnd::Completed);
}

#[tokio::test]
async fn a_permission_ask_names_the_tool_the_call_started_as() {
    let gate = gate();
    let (end, _) = live_turn("grok", spec(Some(json!({"session_id": "S0"}))), vec![], gate.clone(), |mut lines, mut w| async move {
        let prompt = read(&mut lines).await;
        let update = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        send(&mut w, update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "image_gen", "kind": "other", "rawInput": {"prompt": "an apple"}}))).await;
        send(&mut w, json!({"jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
            "sessionId": "S0",
            "toolCall": {"toolCallId": "c1", "title": "An apple on white", "kind": "other", "rawInput": {"prompt": "an apple"}},
            "options": [{"optionId": "yes", "kind": "allow_once"}]
        }})).await;
        let answer = read(&mut lines).await;
        assert_eq!(answer["result"]["outcome"]["optionId"], "yes");
        send(&mut w, json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})).await;
    })
    .await;
    assert_eq!(end.unwrap(), TurnEnd::Completed);
    let asked = gate.1.lock().unwrap();
    assert_eq!(asked[0].tool, "other");
    assert_eq!(asked[0].name, "image_gen");
}

const STREAM_ERROR: &str = r#"timestamp=2026-10-31T13:00:42.545Z level=ERROR run=0c1778f0 message="stream error" providerID=opencode modelID=big-pickle session.id=S0 small=false agent=build mode=primary error.error="AI_APICallError: Free usage limit reached. Subscribe to keep going: https://opencode.ai/go""#;
const TITLE_ERROR: &str = r#"timestamp=2026-10-31T13:00:43.000Z level=ERROR run=0c1778f0 message="stream error" providerID=opencode modelID=nano session.id=S0 small=true agent=title mode=primary error.error="AI_APICallError: Insufficient account funds""#;
const MOVED_ON: &str =
    "timestamp=2026-10-31T13:00:50.000Z level=INFO run=0c1778f0 message=loop session.id=S0 step=2";

fn log_with(name: &str, lines: &[&str]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("parzi-oc-{name}-{}.log", std::process::id()));
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

#[test]
fn a_logged_error_reads_as_what_went_wrong() {
    assert_eq!(
        logged_error(STREAM_ERROR).unwrap(),
        "Free usage limit reached. Subscribe to keep going: https://opencode.ai/go"
    );
    assert_eq!(logged_error(MOVED_ON), None);
    let bare = r#"level=ERROR message="stream error" session.id=S0 small=false"#;
    assert!(logged_error(bare).unwrap().contains("not saying why"));
}

#[test]
fn only_the_session_s_own_work_counts_in_the_log() {
    let path = log_with("own", &[STREAM_ERROR, TITLE_ERROR]);
    assert_eq!(last_log_line(&path, "S0").as_deref(), Some(STREAM_ERROR));
    assert_eq!(last_log_line(&path, "other"), None);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(last_log_line(&path, "S0"), None, "no log, no opinion");
}

#[tokio::test]
async fn an_error_it_recovers_from_is_not_a_failure() {
    let path = log_with("recovers", &[STREAM_ERROR]);
    let mut watch = LoggedFailure::new(path.clone(), "S0");
    assert_eq!(
        watch.check().await,
        None,
        "first sight only starts the clock"
    );
    std::fs::write(&path, format!("{STREAM_ERROR}\n{MOVED_ON}\n")).unwrap();
    tokio::time::sleep(LOG_STUCK_AFTER * 2).await;
    assert_eq!(watch.check().await, None);
    assert!(watch.seen.is_none(), "moving on clears the clock");
    std::fs::remove_file(&path).unwrap();
}

fn silent_log() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("parzi-oc-silent-{}.log", std::process::id())))
}

#[tokio::test]
async fn post_usage_stall_flushes_reply_and_marks_connection_stalled() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "All done."}}))).await;
        send(
            &mut w,
            note(json!({"sessionUpdate": "usage_update", "used": 289000, "size": 1000000})),
        )
        .await;
        // Never answer session/prompt; wait for cancel notification.
        let cancel = read(&mut lines).await;
        assert_eq!(cancel["method"], "session/cancel");
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut opened = Opened::default();
    let res = drive(
        &peer,
        &mut incoming,
        &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        agent("antigravity").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        )),
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({}),
            model: None,
            commands: vec![],
        }),
        &mut opened,
    )
    .await;
    assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
    assert!(
        opened.stalled,
        "stalled turn must not park connection for reuse"
    );
    let mut got = vec![];
    while let Ok(e) = rx.try_recv() {
        got.push(e);
    }
    assert!(
        got.iter()
            .any(|e| matches!(e, ProviderEvent::Message(m) if m == "All done.")),
        "reply should be flushed: {got:?}"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn a_read_left_open_does_not_hold_a_written_reply() {
    // Antigravity reports its view_file calls finished only when the prompt ends. When it then
    // wedges after the reply, the open read must not keep the turn alive until the idle cap.
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        send(&mut w, note(json!({"sessionUpdate": "tool_call", "toolCallId": "v1", "title": "Running view_file", "status": "in_progress"}))).await;
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "The file says hello."}}))).await;
        send(
            &mut w,
            note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200_000})),
        )
        .await;
        let cancel = read(&mut lines).await;
        assert_eq!(cancel["method"], "session/cancel");
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut opened = Opened::default();
    let res = tokio::time::timeout(
        POST_USAGE_SETTLE * 20,
        drive(
            &peer,
            &mut incoming,
            &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
            agent("antigravity").unwrap(),
            &spec(Some(json!({"session_id": "S0"}))),
            Arc::new(Gate(
                PermissionDecision::Allow,
                std::sync::Mutex::new(vec![]),
            )),
            &tx,
            &CancellationToken::new(),
            Some(Reused {
                sid: "S0".into(),
                session: json!({}),
                model: None,
                commands: vec![],
            }),
            &mut opened,
        ),
    )
    .await
    .expect("the turn should settle, not wait for the idle cap");
    assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
    assert!(opened.stalled);
    server.await.unwrap();
}

#[tokio::test]
async fn post_usage_settle_waits_while_tool_is_still_running() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Running check."}}))).await;
        send(&mut w, note(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "shell", "status": "in_progress"}))).await;
        send(
            &mut w,
            note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200000})),
        )
        .await;
        tokio::time::sleep(POST_USAGE_SETTLE + Duration::from_millis(80)).await;
        send(&mut w, note(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "rawOutput": "ok"}))).await;
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Finished."}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut opened = Opened::default();
    let res = drive(
        &peer,
        &mut incoming,
        &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        agent("antigravity").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        )),
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({}),
            model: None,
            commands: vec![],
        }),
        &mut opened,
    )
    .await;
    assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
    assert!(!opened.stalled, "open tool must prevent premature settle");
    let mut got = vec![];
    while let Ok(e) = rx.try_recv() {
        got.push(e);
    }
    assert!(got
        .iter()
        .any(|e| matches!(e, ProviderEvent::Message(m) if m == "Finished.")));
    server.await.unwrap();
}

/// Antigravity goes quiet while its subagents or background commands run. That silence is not a
/// wedge.
async fn quiet_while_working(lead: Vec<Value>) -> (Result<TurnEnd, ProviderError>, Opened) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        let note = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S0", "update": u}});
        for u in lead {
            send(&mut w, note(u)).await;
        }
        send(
            &mut w,
            note(json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200000})),
        )
        .await;
        tokio::time::sleep(POST_USAGE_SETTLE * 3).await;
        send(&mut w, note(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Both are done."}}))).await;
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut opened = Opened::default();
    let res = drive(
        &peer,
        &mut incoming,
        &json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        agent("antigravity").unwrap(),
        &spec(Some(json!({"session_id": "S0"}))),
        Arc::new(Gate(
            PermissionDecision::Allow,
            std::sync::Mutex::new(vec![]),
        )),
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({}),
            model: None,
            commands: vec![],
        }),
        &mut opened,
    )
    .await;
    server.await.unwrap();
    (res, opened)
}

#[tokio::test]
async fn waiting_on_its_own_subagents_is_not_a_wedge() {
    let (res, opened) = quiet_while_working(vec![
        json!({"sessionUpdate": "tool_call", "toolCallId": "s1", "title": "Run invoke_subagent?", "kind": "other", "status": "pending",
               "rawInput": {"Subagents": [{"Prompt": "a"}, {"Prompt": "b"}]}}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "s1", "status": "completed", "rawOutput": "Launch subagents"}),
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Started two subagents; waiting for both."}}),
    ])
    .await;
    assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
    assert!(
        !opened.stalled,
        "the turn waits for the subagents instead of killing them"
    );
}

#[tokio::test]
async fn a_command_running_in_the_background_holds_the_turn() {
    let (res, opened) = quiet_while_working(vec![
        json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "scripts/test.sh e2e", "kind": "execute", "status": "pending",
               "rawInput": {"CommandLine": "scripts/test.sh e2e", "WaitMsBeforeAsync": 5000}}),
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Updated the tests; running them now."}}),
    ])
    .await;
    assert!(matches!(res, Ok(TurnEnd::Completed)), "{res:?}");
    assert!(
        !opened.stalled,
        "narrating while a command runs does not end the turn"
    );
}

#[tokio::test]
async fn an_agent_silent_after_a_logged_error_ends_the_turn_with_that_error() {
    std::fs::write(silent_log().unwrap(), format!("{STREAM_ERROR}\n")).unwrap();
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    // It takes the prompt and never answers, as OpenCode does on a used-up quota.
    let server = tokio::spawn(async move {
        let (r, w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let prompt = read(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        let _ = lines.next_line().await;
        drop(w);
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut opencode = agent("opencode").unwrap();
    opencode.error_log = silent_log;
    let spec = spec(Some(json!({"session_id": "S0"})));
    let failed = drive(
        &peer,
        &mut incoming,
        &init(),
        opencode,
        &spec,
        gate,
        &tx,
        &CancellationToken::new(),
        Some(Reused {
            sid: "S0".into(),
            session: json!({"sessionId": "S0"}),
            model: None,
            commands: vec![],
        }),
        &mut Opened::default(),
    )
    .await
    .unwrap_err();
    assert!(
        failed
            .message
            .starts_with("OpenCode stopped: Free usage limit reached"),
        "{}",
        failed.message
    );
    drop(peer);
    server.abort();
    std::fs::remove_file(silent_log().unwrap()).unwrap();
}

#[tokio::test]
async fn a_model_it_will_not_switch_to_stops_the_turn_before_the_prompt() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (r, mut w) = tokio::io::split(theirs);
        let mut lines = BufReader::new(r).lines();
        let new = read(&mut lines).await;
        assert_eq!(new["method"], "session/new");
        send(
            &mut w,
            json!({"jsonrpc": "2.0", "id": new["id"], "result": {
                "sessionId": "S1",
                "configOptions": [{"id": "model", "currentValue": "opencode/big-pickle"}],
            }}),
        )
        .await;
        let set = read(&mut lines).await;
        assert_eq!(set["method"], "session/set_config_option");
        send(&mut w, json!({"jsonrpc": "2.0", "id": set["id"], "error": {"code": -32602, "message": "unknown model"}})).await;
        // The turn ends here: nothing more arrives, and certainly no prompt.
        let more = tokio::time::timeout(Duration::from_millis(200), lines.next_line()).await;
        assert!(more.map_or(true, |line| line.unwrap_or(None).is_none()));
    });
    let (r, w) = tokio::io::split(ours);
    let (peer, mut incoming) = Peer::start("Test", r, w);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut spec = spec(None);
    spec.model = Some("opencode-go/muse".into());
    let mut opencode = agent("opencode").unwrap();
    opencode.error_log = nowhere;
    let failed = drive(
        &peer,
        &mut incoming,
        &init(),
        opencode,
        &spec,
        gate,
        &tx,
        &CancellationToken::new(),
        None,
        &mut Opened::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(failed.class, ErrorClass::BadRequest);
    assert!(
        failed
            .message
            .contains("would not switch to opencode-go/muse, so nothing ran"),
        "{}",
        failed.message
    );
    drop(peer);
    drop(incoming);
    server.await.unwrap();
}

#[tokio::test]
#[ignore = "needs OpenCode installed with its free model out of quota"]
async fn opencode_live_says_why_a_used_up_model_went_silent() {
    let provider = Acp::new(agent("opencode").unwrap(), "", Billing::ApiKey);
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Allow,
        std::sync::Mutex::new(vec![]),
    ));
    let mut spec = spec(None);
    spec.prompt = "Reply with the single word: ok".into();
    spec.cwd = std::env::temp_dir();
    let failed = provider
        .run_turn(spec, gate, tx, CancellationToken::new())
        .await
        .unwrap_err();
    println!("{:?}: {}", failed.class, failed.message);
    assert!(
        failed.message.starts_with("OpenCode stopped: "),
        "{}",
        failed.message
    );
}

/// Times a message to an agent that is not running, from its unpacked copy.
/// Set PARZI_HOME to an empty folder and AGY to the program.
#[tokio::test]
#[ignore = "needs Antigravity installed and signed in"]
async fn antigravity_live_starts_from_an_unpacked_copy() {
    let program = std::env::var("AGY").expect("AGY names the program");
    let provider = Acp::new(
        agent("antigravity").unwrap(),
        &program,
        Billing::Subscription,
    );
    let program = provider.program().unwrap();
    unpacked::unpack(&provider, &program).await.unwrap();
    assert!(unpacked::env("antigravity", &program).is_some());
    let mut sid = None;
    for what in ["new conversation", "resumed", "still running"] {
        let mut spec = spec(sid.as_ref().map(|s: &String| json!({"session_id": s})));
        spec.model = None;
        spec.tools = None;
        spec.cwd = std::env::temp_dir();
        spec.prompt = "Reply with the single word: ok".into();
        if what == "resumed" {
            drop_parked();
        }
        let gate = Arc::new(Gate(
            PermissionDecision::Deny("no tools in this check".into()),
            std::sync::Mutex::new(vec![]),
        ));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let began = std::time::Instant::now();
        let turn = provider.run_turn(spec, gate, tx, CancellationToken::new());
        let watch = async {
            let (mut opened, mut words) = (None, None);
            while let Some(e) = rx.recv().await {
                match e {
                    ProviderEvent::Session { resume } => {
                        opened = Some(began.elapsed());
                        sid = resume["session_id"].as_str().map(str::to_string);
                    }
                    ProviderEvent::TextDelta(_) if words.is_none() => words = Some(began.elapsed()),
                    _ => {}
                }
            }
            (opened, words)
        };
        let (end, (opened, words)) = tokio::join!(turn, watch);
        println!(
            "{what}: open {opened:?}, first words {words:?}, done {:?}",
            began.elapsed()
        );
        assert_eq!(end.unwrap(), TurnEnd::Completed);
    }
    drop_parked();
}

#[tokio::test]
#[ignore = "needs Antigravity installed and signed in"]
async fn antigravity_live_keeps_the_agent_after_a_stop() {
    let provider = Acp::new(agent("antigravity").unwrap(), "", Billing::Subscription);
    let gate = Arc::new(Gate(
        PermissionDecision::Deny("no tools in this check".into()),
        std::sync::Mutex::new(vec![]),
    ));
    let mut first = spec(None);
    first.model = None;
    first.tools = None;
    first.cwd = std::env::temp_dir();
    first.prompt = "Write a 2000-word essay about rivers. No tools.".into();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let watch = tokio::spawn(async move {
        let mut sid = None;
        let mut text = 0;
        while let Some(e) = rx.recv().await {
            match e {
                ProviderEvent::Session { resume } => {
                    sid = resume["session_id"].as_str().map(str::to_string);
                }
                ProviderEvent::TextDelta(_) => {
                    text += 1;
                    if text == 3 {
                        stop.cancel();
                    }
                }
                _ => {}
            }
        }
        sid
    });
    let end = provider
        .run_turn(first, gate.clone(), tx, cancel)
        .await
        .unwrap();
    assert_eq!(end, TurnEnd::Interrupted);
    let sid = watch.await.unwrap().expect("a session id");
    let program = provider.program().unwrap();
    assert!(
        LIVE.lock()
            .unwrap()
            .iter()
            .any(|l| l.program == program && l.sid == sid),
        "the stopped agent is kept for the next turn"
    );
    let mut next = spec(Some(json!({"session_id": sid})));
    next.model = None;
    next.tools = None;
    next.cwd = std::env::temp_dir();
    next.prompt = "Reply with the single word: ok".into();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let t = std::time::Instant::now();
    let end = provider
        .run_turn(next, gate, tx, CancellationToken::new())
        .await
        .unwrap();
    let mut reply = String::new();
    while let Ok(e) = rx.try_recv() {
        if let ProviderEvent::TextDelta(piece) = e {
            reply.push_str(&piece);
        }
    }
    println!("next turn {end:?} in {:?}: {reply:?}", t.elapsed());
    assert_eq!(end, TurnEnd::Completed);
    // What the next message cost before: a new agent loading the conversation.
    drop_parked();
    let mut cold = spec(Some(json!({"session_id": sid})));
    cold.model = None;
    cold.tools = None;
    cold.prompt = "Reply with the single word: ok".into();
    let (tx, _rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Gate(
        PermissionDecision::Deny("no tools in this check".into()),
        std::sync::Mutex::new(vec![]),
    ));
    let t = std::time::Instant::now();
    let end = provider
        .run_turn(cold, gate, tx, CancellationToken::new())
        .await
        .unwrap();
    println!("same turn on a new agent {end:?} in {:?}", t.elapsed());
    drop_parked();
}

/// Runs one turn on a small agent in Node that quits on `dies_on` the first `deaths` times it is
/// started.
async fn turn_on_dying_agent(
    name: &str,
    dies_on: &str,
    deaths: usize,
) -> (Result<TurnEnd, ProviderError>, usize, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("parzi-acp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (script, starts) = (dir.join("agent.js"), dir.join("starts"));
    std::fs::write(&starts, "").unwrap();
    std::fs::write(
        &script,
        r#"
const fs = require("fs");
const [starts, diesOn, deaths] = process.argv.slice(2);
fs.appendFileSync(starts, "x");
const doomed = fs.readFileSync(starts, "utf8").length <= Number(deaths);
const answers = {
  initialize: { protocolVersion: 1, agentCapabilities: {} },
  "session/new": { sessionId: "S1" },
  "session/prompt": { stopReason: "end_turn" },
};
require("readline").createInterface({ input: process.stdin }).on("line", (line) => {
  const m = JSON.parse(line);
  if (doomed && m.method === diesOn) process.exit(1);
  if (m.id !== undefined && answers[m.method]) {
    console.log(JSON.stringify({ jsonrpc: "2.0", id: m.id, result: answers[m.method] }));
  }
});
"#,
    )
    .unwrap();
    let args = [
        script.display().to_string(),
        starts.display().to_string(),
        dies_on.to_string(),
        deaths.to_string(),
    ];
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut spec = spec(None);
    spec.model = None;
    spec.tools = None;
    let end = Acp::custom("node", &args, name)
        .run_turn(spec, gate(), tx, CancellationToken::new())
        .await;
    let mut notes = vec![];
    while let Ok(e) = rx.try_recv() {
        if let ProviderEvent::Notice(text) = e {
            notes.push(text);
        }
    }
    let started = std::fs::read_to_string(&starts).unwrap().len();
    std::fs::remove_dir_all(&dir).unwrap();
    (end, started, notes)
}

#[tokio::test]
async fn an_agent_stuck_before_the_message_is_started_over_once() {
    let (end, started, notes) = turn_on_dying_agent("Shaky", "session/new", 1).await;
    assert!(matches!(end, Ok(TurnEnd::Completed)), "{end:?}");
    assert_eq!(started, 2);
    assert_eq!(notes, ["Shaky got stuck while starting. Trying once more."]);

    let (end, started, _) = turn_on_dying_agent("Broken", "session/new", 9).await;
    assert_eq!(end.unwrap_err().class, ErrorClass::Process);
    assert_eq!(started, 2);
}

#[tokio::test]
async fn an_agent_that_has_the_message_is_never_started_over() {
    let (end, started, _) = turn_on_dying_agent("Late", "session/prompt", 1).await;
    assert!(!matches!(end, Ok(TurnEnd::Completed)), "{end:?}");
    assert_eq!(started, 1);
}

#[tokio::test]
async fn an_agent_that_quits_while_starting_is_started_once_more() {
    let (end, started, notes) = turn_on_dying_agent("Busy", "initialize", 1).await;
    assert!(matches!(end, Ok(TurnEnd::Completed)), "{end:?}");
    assert_eq!((started, notes.len()), (2, 0));

    let (end, started, _) = turn_on_dying_agent("Gone", "initialize", 9).await;
    assert_eq!(end.unwrap_err().class, ErrorClass::Process);
    assert_eq!(started, 2);
}
