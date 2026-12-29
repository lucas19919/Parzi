//! Every agent sees the pictures it asks for: with the tool's result where
//! that reaches its model, else in the message its next turn starts with.

mod common;

use common::*;
use parzi_providers::TurnEnd;
use serde_json::json;

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn picture(name: &str) -> String {
    let dir = home("look").join("pictures");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, PNG).unwrap();
    path.display().to_string()
}

#[tokio::test]
async fn an_agent_blind_to_tool_pictures_gets_them_in_the_next_message() {
    home("look");
    let (one, two) = (picture("one.png"), picture("two.png"));
    let sent = one.clone();
    let agent = Fake::new(
        "antigravity",
        script(move |a: Agent| {
            let (one, two) = (one.clone(), two.clone());
            async move {
                if a.spec.prompt.contains("what you asked to see") {
                    a.say("a cat");
                    return Ok(TurnEnd::Completed);
                }
                for path in [one, two] {
                    let (ok, said) = a.parzi("look", json!({ "path": path })).await;
                    assert!(ok && said.contains("next message"), "{said}");
                }
                Ok(TurnEnd::Completed)
            }
        }),
    );
    let (orch, store) = orch(std::slice::from_ref(&agent));
    let (meta, _rx) = orch
        .spawn(
            "t",
            "antigravity",
            "what is on it?",
            None,
            "",
            "low",
            vec![],
            None,
        )
        .await
        .unwrap();
    settle(&store, &meta.id).await;
    let turns = agent.seen();
    assert_eq!(turns.len(), 2, "one more turn, with the pictures");
    assert!(turns[0].images.is_empty());
    let names: Vec<_> = turns[1]
        .images
        .iter()
        .filter_map(|p| p.file_name())
        .collect();
    assert_eq!(names, ["one.png", "two.png"]);
    assert!(sent.ends_with("one.png"));
}

#[tokio::test]
async fn an_agent_that_sees_results_gets_the_picture_at_once() {
    home("look");
    let path = picture("now.png");
    let agent = Fake::new(
        "claude",
        script(move |a: Agent| {
            let path = path.clone();
            async move {
                let v = mcp(
                    &a.spec,
                    "tools/call",
                    json!({"name": "look", "arguments": {"path": path}}),
                )
                .await;
                let content = &v["result"]["content"];
                assert_eq!(content[1]["type"], "image", "{v}");
                assert_eq!(content[1]["mimeType"], "image/png");
                let (ok, said) = a.parzi("look", json!({"path": "nowhere.png"})).await;
                assert!(!ok && said.contains("no file"), "{said}");
                a.say("done");
                Ok(TurnEnd::Completed)
            }
        }),
    );
    let (orch, store) = orch(std::slice::from_ref(&agent));
    let (meta, _rx) = orch
        .spawn("t", "claude", "look", None, "", "low", vec![], None)
        .await
        .unwrap();
    let done = settle(&store, &meta.id).await;
    assert_eq!(done.status, parzi_core::store::SessionStatus::Done);
    assert_eq!(agent.seen().len(), 1);
}
