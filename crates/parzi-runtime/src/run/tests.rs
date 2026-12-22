use super::*;
use serde_json::json;

fn tally() -> RunTally {
    RunTally::new("s1", RunCause::Send, r"D:\Repos\app")
}

#[test]
fn edits_from_claude_and_codex_are_named_once() {
    let mut t = tally();
    t.tool_started("1", "Edit", &json!({"file_path": r"D:\Repos\app\src\a.rs"}));
    t.tool_started(
        "2",
        "Write",
        &json!({"file_path": "D:/Repos/app/README.md"}),
    );
    t.tool_started("3", "MultiEdit", &json!({"file_path": "src/a.rs"}));
    t.tool_started("4", "NotebookEdit", &json!({"notebook_path": "nb/x.ipynb"}));
    t.tool_started("5", "edit", &json!({"paths": ["src/b.rs", "./src/c.rs"]}));
    t.tool_started("6", "Read", &json!({"file_path": "src/z.rs"}));
    t.tool_started("7", "Write", &json!({"file_path": "C:/elsewhere/y.txt"}));
    t.tool_started(
        "8",
        "Run create_file?",
        &json!({"TargetFile": "D:/Repos/app/notes.txt", "CodeContent": "hello"}),
    );
    t.tool_started(
        "9",
        "Running edit_file",
        &json!({"target_file": "src/d.rs"}),
    );
    assert_eq!(
        t.edits(),
        [
            "src/a.rs",
            "README.md",
            "nb/x.ipynb",
            "src/b.rs",
            "src/c.rs",
            "C:/elsewhere/y.txt",
            "notes.txt",
            "src/d.rs"
        ]
    );
}

#[test]
fn checks_are_the_builds_and_tests_and_how_they_went() {
    for cmd in [
        "cargo test -p parzi-core",
        "cd ui && npm run check",
        "npm test",
        "pnpm build",
        "PARZI_HOME=/tmp cargo clippy --workspace",
        "python -m pytest tests/",
        "npx tsc --noEmit",
        "go test ./...",
        "make",
        "./gradlew build",
        "dotnet test",
        "uv run pytest",
    ] {
        assert!(is_check(cmd), "{cmd}");
    }
    for cmd in [
        "ls -la",
        "git status",
        "npm install",
        "cargo run",
        "echo test",
        "cat Makefile",
        "pnpm add -D vitest",
        "npm i @testing-library/react",
        "yarn add jest",
        "make clean",
        "make install",
        "npm run dev",
        "cargo add serde --features test-util",
        "go run ./cmd/test",
    ] {
        assert!(!is_check(cmd), "{cmd}");
    }
    for cmd in [
        "npm t",
        "npm run test:unit",
        "npm --prefix ui run build",
        "yarn lint",
        "pnpm -C ui typecheck",
        "make test",
        "make -j8",
        "cargo +nightly fmt --check",
        "pnpm exec vitest run",
    ] {
        assert!(is_check(cmd), "{cmd}");
    }
    let mut t = tally();
    t.tool_started("1", "shell.exec", &json!({"cmd": "cargo  test\n"}));
    t.tool_started("2", "shell", &json!({"command": ["npm", "test"]}));
    t.tool_started("3", "Bash", &json!({"command": "ls"}));
    t.tool_finished("2", false);
    t.tool_finished("1", true);
    t.tool_finished("3", true);
    assert_eq!(
        t.checks,
        [
            Check {
                cmd: "npm test".into(),
                ok: false
            },
            Check {
                cmd: "cargo test".into(),
                ok: true
            },
        ]
    );
}

#[test]
fn usage_adds_up_and_cost_stays_unknown_until_reported() {
    let mut t = tally();
    t.usage(None);
    assert_eq!(t.cost, None);
    t.usage(Some(0.25));
    t.usage(Some(0.25));
    assert_eq!(t.cost, Some(0.5));
}
