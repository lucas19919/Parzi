use super::*;

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn the_connector_note_says_what_works_and_what_does_not() {
    let mut servers = HashMap::new();
    for name in ["draw", "notes", "broken", "off"] {
        servers.insert(
            name.to_string(),
            McpServerCfg {
                command: format!("{name}-mcp"),
                enabled: name != "off",
                ..McpServerCfg::default()
            },
        );
    }
    let m = McpManager::new(servers, 60);
    m.inner.remember(
        "draw",
        &[McpTool {
            server: "draw".into(),
            name: "render".into(),
            ..McpTool::default()
        }],
    );
    let key = crate::mcp_cache::key("broken", &m.inner.config_for("broken").unwrap());
    m.inner.failed.lock().unwrap().insert(
        "broken".into(),
        (
            key,
            Instant::now(),
            "initialize: server closed the pipe\nmore".into(),
        ),
    );
    let note = m.status_note().unwrap();
    assert!(note.contains("Working: draw (1 tools)."), "{note}");
    assert!(
        note.contains("- broken is not working: initialize: server closed the pipe\n"),
        "{note}"
    );
    assert!(note.contains("- notes is still starting"), "{note}");
    assert!(
        !note.contains("off"),
        "a connector that is off is not mentioned: {note}"
    );
    assert!(
        note.contains("Do not rebuild what it does by hand"),
        "{note}"
    );
    assert!(McpManager::new(HashMap::new(), 60).status_note().is_none());
}

#[test]
fn a_connector_reaches_the_internet_the_way_this_machine_does() {
    let parent = map(&[
        ("PATH", "/usr/bin"),
        ("HTTPS_PROXY", "http://proxy.corp:8080"),
        ("no_proxy", "localhost,.corp"),
        ("SSL_CERT_FILE", "/etc/corp/ca.pem"),
        ("NODE_EXTRA_CA_CERTS", "/etc/corp/ca.pem"),
        ("UV_INDEX_URL", "https://pypi.corp/simple"),
        ("OPENAI_API_KEY", "sk-secret"),
    ]);
    let env = child_env_from(&parent, &HashMap::new());
    for k in [
        "HTTPS_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
        "NODE_EXTRA_CA_CERTS",
        "UV_INDEX_URL",
    ] {
        assert_eq!(env.get(k), parent.get(k), "{k} reaches the connector");
    }
    assert!(
        !env.contains_key("OPENAI_API_KEY"),
        "keys still stay behind"
    );
}

#[test]
fn child_env_scrubs_parent_secrets_but_keeps_passthrough_and_cfg() {
    let parent = map(&[
        ("PATH", "/usr/bin:/bin"),
        ("HOME", "/home/u"),
        ("ANTHROPIC_API_KEY", "sk-ant-secret"),
        ("XAI_API_KEY", "x-secret"),
        ("SOME_RANDOM_VAR", "nope"),
    ]);
    let extra = map(&[("GITHUB_PERSONAL_ACCESS_TOKEN", "ghp-x")]);
    let env = child_env_from(&parent, &extra);
    assert_eq!(env.get("PATH").map(String::as_str), Some("/usr/bin:/bin"));
    assert_eq!(env.get("HOME").map(String::as_str), Some("/home/u"));
    assert_eq!(
        env.get("GITHUB_PERSONAL_ACCESS_TOKEN").map(String::as_str),
        Some("ghp-x")
    );
    assert!(!env.contains_key("ANTHROPIC_API_KEY"));
    assert!(!env.contains_key("XAI_API_KEY"));
    assert!(!env.contains_key("SOME_RANDOM_VAR"));
}

#[test]
fn child_env_passes_plumbing_never_secrets() {
    for k in [
        "PATH",
        "SYSTEMROOT",
        "TEMP",
        "HOME",
        "USERPROFILE",
        "PATHEXT",
    ] {
        assert!(CHILD_ENV_PASSTHROUGH.contains(&k), "{k} must pass");
    }
    for k in CHILD_ENV_PASSTHROUGH {
        let up = k.to_ascii_uppercase();
        assert!(
            !["KEY", "TOKEN", "SECRET", "PASS"]
                .iter()
                .any(|s| up.contains(s)),
            "{k} looks like a secret"
        );
    }
}

#[cfg(windows)]
#[test]
fn child_env_matches_windows_env_casing() {
    let parent = map(&[("SystemRoot", "C:\\Windows"), ("Path", "C:\\bin")]);
    let env = child_env_from(&parent, &HashMap::new());
    assert_eq!(
        env.get("SystemRoot").map(String::as_str),
        Some("C:\\Windows")
    );
    assert_eq!(env.get("Path").map(String::as_str), Some("C:\\bin"));
}

#[test]
fn a_listed_tool_keeps_its_schema_title_and_hints() {
    let t = McpTool::from_listing(
        "dd",
        &serde_json::json!({
            "name": "render",
            "description": " Draw it ",
            "inputSchema": {"type": "object", "properties": {"spec": {"type": "string"}}},
            "annotations": {"title": "Draw and audit", "readOnlyHint": false, "destructiveHint": true},
        }),
    );
    assert_eq!(t.qualified(), "dd.render");
    assert_eq!(t.title, "Draw and audit");
    assert_eq!(t.description, "Draw it");
    assert!(t.destructive && !t.read_only);
    assert_eq!(t.input_schema["properties"]["spec"]["type"], "string");
    let back: McpTool = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
    assert_eq!(back.input_schema, t.input_schema);
    assert_eq!(back.annotations, t.annotations);
}

#[test]
fn an_error_carries_the_last_of_stderr() {
    let tail = "starting\n\nTraceback (most recent call last):\n  File x\nKeyError: 'API_KEY'\n";
    let got = with_tail("initialize: it stopped before it answered", tail);
    let first = got.lines().next().unwrap();
    assert_eq!(
        first,
        "initialize: it stopped before it answered: KeyError: 'API_KEY'"
    );
    assert!(got.contains("Traceback"), "{got}");
    assert_eq!(with_tail("quiet", "  \n"), "quiet");
    let shown = conn_err("diagonaldiagrams", got).to_string();
    assert!(shown.starts_with("tool `diagonaldiagrams`: "), "{shown}");
}

#[test]
fn folders_read_as_file_uris() {
    assert_eq!(file_uri("/home/u/my app"), "file:///home/u/my%20app");
    assert_eq!(file_uri(r"C:\Repos\x"), "file:///C:/Repos/x");
}

#[test]
fn the_offered_version_is_one_parzi_accepts() {
    assert!(SUPPORTED.contains(&PROTOCOL_VERSION));
    assert!(!SUPPORTED.contains(&"2099-01-01"));
}
