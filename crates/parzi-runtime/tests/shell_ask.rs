//! A command only the person can finish: it opens in a terminal, they answer
//! it there, and the agent gets how it ended.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use parzi_runtime::handler::{HarnessBridge, RunSink, SpawnSpec};
use parzi_runtime::mcp::McpManager;
use parzi_runtime::terminal::{terminals, Info, Kind};
use parzi_runtime::toolhost::{ToolHost, ToolHostParts};
use parzi_runtime::tools::{Approval, ApprovalMode, Approver, ToolCallInfo, ToolExecutor};
use serde_json::json;

struct Yes;
#[async_trait::async_trait]
impl Approver for Yes {
    async fn approve(&self, _: &ToolCallInfo) -> Approval {
        Approval::Allow
    }
}

type Told = Arc<Mutex<Vec<(String, String)>>>;

#[derive(Default)]
struct Ear(Told);
#[async_trait::async_trait]
impl HarnessBridge for Ear {
    async fn spawn(&self, _: &str, _: SpawnSpec) -> parzi_core::error::Result<String> {
        unimplemented!()
    }
    async fn send_message(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: parzi_core::context::InterKind,
        _: bool,
        _: Option<String>,
    ) -> parzi_core::error::Result<String> {
        unimplemented!()
    }
    async fn read_session(
        &self,
        _: &str,
        _: &str,
        _: Option<usize>,
    ) -> parzi_core::error::Result<String> {
        unimplemented!()
    }
    async fn list_sessions(&self, _: &str, _: bool) -> parzi_core::error::Result<String> {
        unimplemented!()
    }
    async fn left_running_ended(&self, session: &str, _: &str, body: &str) {
        self.0
            .lock()
            .unwrap()
            .push((session.to_string(), body.to_string()));
    }
}

struct Rig {
    host: Arc<ToolHost>,
    session: String,
    told: Told,
}

fn rig() -> Rig {
    let store = parzi_core::store::SessionStore::open().unwrap();
    let meta = store.create("ask", "t", "claude").unwrap();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let told = Told::default();
    let host = ToolHost::new(ToolHostParts {
        session_id: meta.id.clone(),
        mode: ApprovalMode::Ask,
        edits_auto: false,
        full: false,
        cfg: parzi_core::config::ParziConfig::default(),
        store,
        tools: Arc::new(ToolExecutor {
            cwd: std::env::temp_dir().display().to_string(),
            mcp: Arc::new(McpManager::new(HashMap::new(), 60)),
            allowed: vec!["*".into()],
        }),
        approver: Arc::new(Yes),
        asker: None,
        shell: Arc::new(parzi_runtime::shell::ShellRegistry::new(&meta.id)),
        harness: Some(Arc::new(Ear(told.clone()))),
        sink: RunSink::new(&meta.id, tx, None),
        cancel: tokio_util::sync::CancellationToken::new(),
    });
    Rig {
        host: Arc::new(host),
        session: meta.id,
        told,
    }
}

async fn waiting(session: &str) -> Info {
    for _ in 0..150 {
        let at = terminals()
            .list()
            .into_iter()
            .find(|t| t.session.as_deref() == Some(session) && t.waiting.is_some());
        if let Some(t) = at {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let shown: Vec<_> = terminals()
        .list()
        .into_iter()
        .map(|t| (terminals().text(&t.id, 2000), t))
        .collect();
    panic!("no terminal waits for the person: {shown:#?}");
}

fn question() -> &'static str {
    if cfg!(windows) {
        "$a = Read-Host 'Delete it? (y/n)'; Write-Host \"got $a\""
    } else {
        "printf 'Delete it? (y/n) '; read a; echo \"got $a\""
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_answers_in_a_terminal_and_the_agent_goes_on() {
    home("shell-ask");
    let r = rig();
    // Without a window there is nobody to answer in it.
    let (ok, out) = r
        .host
        .call(
            "shell.ask",
            &json!({"cmd": question(), "reason": "Say yes"}),
        )
        .await;
    assert!(!ok && out.contains("needs the Parzi window"), "{out}");
    parzi_runtime::desk::attach();

    let host = r.host.clone();
    let call = tokio::spawn(async move {
        host.call(
            "shell.ask",
            &json!({"cmd": question(), "reason": "Say whether it may go"}),
        )
        .await
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    if call.is_finished() {
        panic!("it came back at once: {:?}", call.await);
    }
    let t = waiting(&r.session).await;
    assert_eq!(
        (t.kind, t.reason.as_str()),
        (Kind::Ask, "Say whether it may go")
    );
    assert!(t.waiting.unwrap().contains("Delete it? (y/n)"));
    assert!(!call.is_finished(), "the agent waits for the answer");
    terminals().write(&t.id, "y\r");
    let (ok, out) = call.await.unwrap();
    assert!(ok && out.contains("got y"), "{out}");

    let (ok, out) = r
        .host
        .call(
            "wait",
            &json!({"shells": [t.id.clone()], "timeout_ms": 5000}),
        )
        .await;
    assert!(ok && out.contains("done"), "{out}");

    // Another session cannot read it.
    let (ok, out) = rig().host.call("shell.logs", &json!({"id": t.id})).await;
    assert!(!ok, "{out}");

    // Left open past the call's time, it goes on, and the session hears.
    let (ok, out) = r
        .host
        .call(
            "shell.ask",
            &json!({"cmd": question(), "reason": "Again", "timeout_ms": 4000}),
        )
        .await;
    assert!(ok && out.starts_with("still open after 4s as tm-"), "{out}");
    let t = waiting(&r.session).await;
    let (ok, out) = r.host.call("shell.logs", &json!({"id": t.id})).await;
    assert!(ok && out.contains("waiting for the person at"), "{out}");
    terminals().write(&t.id, "n\r");
    for _ in 0..200 {
        if !r.told.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let told = r.told.lock().unwrap().clone();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, r.session);
    assert!(
        told[0].1.contains("ended: exit 0") && told[0].1.contains("got n"),
        "{told:?}"
    );

    // Closed by the person: the agent is told, and does not take it as done.
    let host = r.host.clone();
    let call = tokio::spawn(async move {
        host.call("shell.ask", &json!({"cmd": question(), "reason": "x"}))
            .await
    });
    let t = waiting(&r.session).await;
    terminals().close(&t.id);
    let (ok, out) = call.await.unwrap();
    assert!(!ok && out.contains("closed the terminal"), "{out}");
}
