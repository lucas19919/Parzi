use super::*;
use parzi_core::brain::yaml_quote;

use super::scan::merge_folders;

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp() -> TempDir {
    let p = std::env::temp_dir().join(format!("parzi-onboard-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&p).unwrap();
    TempDir(p)
}

fn put(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn abs(rel: &str) -> String {
    if cfg!(windows) {
        format!("C:\\{}", rel.replace('/', "\\"))
    } else {
        format!("/{rel}")
    }
}

fn env_in(t: &TempDir) -> Env {
    Env {
        home: t.0.join("home"),
        parzi: t.0.join("home").join(".parzi"),
        temp: t.0.join("scratch"),
    }
}

fn fixture(t: &TempDir) -> Env {
    let env = env_in(t);
    let h = &env.home;
    let alpha = abs("work/alpha");
    let projects = serde_json::json!({
        "projects": {
            alpha.clone(): {"secretish": 1},
            abs("work/beta"): {},
            h.to_string_lossy(): {},
            h.join(".parzi").join("x").to_string_lossy(): {}
        },
        "oauthAccount": {"token": "x"}
    });
    put(&h.join(".claude.json"), &projects.to_string());
    put(&sub(h, ".claude/.credentials.json"), "{}");
    put(
        &sub(h, ".claude/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Runs the demo\n---\n\n# Demo\n",
    );
    put(&sub(h, ".claude/skills/empty/notes.txt"), "x");
    let dir = claude_encode(&alpha);
    let line = serde_json::json!({"type": "user", "cwd": alpha}).to_string();
    put(
        &sub(h, &format!(".claude/projects/{dir}/s.jsonl")),
        &format!("{{\"type\":\"queue-operation\"}}\n{line}\n"),
    );
    put(
        &sub(h, &format!(".claude/projects/{dir}/memory/MEMORY.md")),
        "---\nname: m\n---\nremember alpha\n",
    );
    put(
        &sub(
            h,
            &format!(
                ".claude/projects/{}/memory/MEMORY.md",
                claude_encode(&abs("work/beta"))
            ),
        ),
        "beta notes",
    );
    put(&sub(h, ".claude/projects/C--lost/memory/MEMORY.md"), "lost");
    put(&sub(h, ".codex/auth.json"), "{}");
    put(&sub(h, ".codex/AGENTS.md"), "codex rules");
    put(&sub(h, ".codex/skills/.system/sys/SKILL.md"), "system");
    put(&sub(h, ".codex/skills/my-token-thing.md"), "x");
    let meta = serde_json::json!({"type": "session_meta", "payload": {"cwd": format!("{}/", abs("work/alpha").to_uppercase())}});
    put(
        &sub(
            h,
            ".codex/sessions/2026/01/02/rollout-2026-01-02T00-00-00-a.jsonl",
        ),
        &format!("{meta}\n{{}}\n"),
    );
    let gamma = abs("work/gamma");
    let enc: String = gamma
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    fs::create_dir_all(sub(h, &format!(".grok/sessions/{enc}/s1"))).unwrap();
    put(&sub(h, ".grok/memory-v2/global/MEMORY.md"), "grok global");
    put(
        &sub(h, ".grok/memory-v2/workspaces/gamma-1234abcd/MEMORY.md"),
        "g",
    );
    put(
        &sub(h, ".grok/memory-v2/workspaces/zeta-0000ffff/MEMORY.md"),
        "z",
    );
    fs::create_dir_all(h.join(".cursor")).unwrap();
    env
}

#[test]
fn slugs_are_lowercase_dashed_and_unique() {
    assert_eq!(slugify("My Project_v2!"), "my-project-v2");
    assert_eq!(slugify("--__--"), "project");
    assert_eq!(slugify("isarwebsites.de"), "isarwebsites-de");
    let used: HashSet<String> = ["alpha", "alpha-2"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(unique_slug("alpha", &used), "alpha-3");
    assert_eq!(unique_slug("beta", &used), "beta");
    assert_eq!(safe_name("../evil name.md"), "-evil-name.md");
    assert_eq!(safe_name("..."), "note");
}

#[test]
fn paths_normalize_for_both_platforms() {
    assert_eq!(
        norm_with("c:/Users/x/Proj/", true).as_deref(),
        Some(r"C:\Users\x\Proj")
    );
    assert_eq!(norm_with(r"\\?\C:\a\\b\", true).as_deref(), Some(r"C:\a\b"));
    assert_eq!(
        norm_with(r"\\?\UNC\srv\share\p", true).as_deref(),
        Some(r"\\srv\share\p")
    );
    assert_eq!(norm_with("C:/", true).as_deref(), Some("C:\\"));
    assert_eq!(norm_with("relative/x", true), None);
    assert_eq!(norm_with("C:", true), None);
    assert_eq!(
        norm_with("/home//me/p/", false).as_deref(),
        Some("/home/me/p")
    );
    assert_eq!(norm_with("/", false).as_deref(), Some("/"));
    assert_eq!(norm_with("me/p", false), None);
}

#[test]
fn folders_dedupe_and_drop_home_temp_hidden() {
    let t = tmp();
    let env = env_in(&t);
    let parzi = env.parzi.join("scratch").to_string_lossy().into_owned();
    let tmpd = env.temp.join("x").to_string_lossy().into_owned();
    let home = env.home.to_string_lossy().into_owned();
    let hidden = abs("work/.lanes/x");
    let a = abs("work/alpha");
    let a2 = format!("{}/", a.to_uppercase());
    let hits = vec![
        hit(&a, "codex", Some(5)),
        hit(&a2, "claude", Some(9)),
        hit(&a, "claude", None),
        hit(&abs("work/beta"), "grok", None),
        hit(&home, "claude", Some(99)),
        hit(&parzi, "claude", Some(99)),
        hit(&tmpd, "claude", Some(99)),
        hit(&hidden, "grok", Some(99)),
        hit(&abs(""), "opencode", Some(99)),
        hit("relative", "claude", Some(99)),
    ];
    let out = merge_folders(&env, hits);
    let paths: Vec<&str> = out.iter().map(|f| f.path.as_str()).collect();
    if cfg!(windows) {
        assert_eq!(paths, [a.as_str(), abs("work/beta").as_str()]);
        assert_eq!(out[0].sources, ["claude", "codex"]);
        assert_eq!(out[0].last_used, Some(9));
    } else {
        assert_eq!(paths.len(), 3);
    }
    assert_eq!(out.last().unwrap().last_used, None);
    assert!(!out[0].exists);
    assert_eq!(out[0].name, last_segment(&out[0].path));
}

#[test]
fn credential_files_are_denied() {
    for p in [
        ".claude/.credentials.json",
        ".codex/auth.json",
        ".codex/cap_sid",
        ".codex/.sandbox-secrets/a.md",
        ".gemini/oauth_creds.json",
        ".gemini/jetski-standalone-oauth-token",
        "Default/Login Data",
        "Default/Web Data",
        "Default/Cookies",
        ".codex/state_5.sqlite",
        "x/id.key",
    ] {
        assert!(is_secret(Path::new(p)), "{p}");
    }
    for p in [
        ".claude/skills/demo/SKILL.md",
        ".claude/CLAUDE.md",
        ".claude.json",
    ] {
        assert!(!is_secret(Path::new(p)), "{p}");
    }
    assert!(read_capped(Path::new("auth.json"), NOTE_CAP).is_err());
}

#[test]
fn frontmatter_is_stripped_and_read() {
    assert_eq!(
        strip_frontmatter("---\nname: x\n---\n\n# Body\n"),
        "# Body\n"
    );
    assert_eq!(
        strip_frontmatter("\u{feff}---\r\na: b\r\n---\r\nBody"),
        "Body"
    );
    assert_eq!(strip_frontmatter("---- rule\ntext"), "---- rule\ntext");
    assert_eq!(strip_frontmatter("---\nunclosed"), "---\nunclosed");
    assert_eq!(strip_frontmatter("# plain"), "# plain");
    let doc = "---\ntitle: A\nfolder: \"C:\\a\"\n---\n";
    assert_eq!(front_field(doc, "folder").as_deref(), Some("C:\\a"));
    assert_eq!(front_field(doc, "missing"), None);
    assert_eq!(yaml_quote("alpha memory"), "alpha memory");
    assert_eq!(yaml_quote(r"C:\work\alpha"), r"C:\work\alpha");
    let odd = r#"a #1, "b" \c"#;
    assert_eq!(yaml_unquote(&yaml_quote(odd)), odd);
    assert_eq!(yaml_unquote("plain # note"), "plain");
}

#[test]
fn misc_parsers() {
    assert_eq!(
        percent_decode("C%3A%5CStrohmann").as_deref(),
        Some("C:\\Strohmann")
    );
    assert_eq!(percent_decode("bad%zz"), None);
    assert_eq!(strip_hash("parzi-508be940"), "parzi");
    assert_eq!(strip_hash("website-redesign-aa6be69d"), "website-redesign");
    assert_eq!(strip_hash("plain"), "plain");
    assert_eq!(
        claude_encode(r"C:\Users\lucas\Desktop\Parzi"),
        "C--Users-lucas-Desktop-Parzi"
    );
}

#[test]
fn scan_finds_notes_and_folders() {
    let t = tmp();
    let env = fixture(&t);
    let (tools, folders) = local_scan(&env);
    let ids: Vec<&str> = tools.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        ["claude", "codex", "grok", "cursor", "opencode", "gemini"]
    );
    let claude = &tools[0];
    assert!(claude.found);
    let srcs: Vec<String> = tools
        .iter()
        .flat_map(|t| {
            t.notes
                .iter()
                .map(|n| tilde(Path::new(&n.source), &env.home))
        })
        .collect();
    assert!(srcs
        .iter()
        .all(|s| !s.contains("credentials") && !s.contains("auth.json") && !s.contains("token")));
    assert!(srcs.iter().all(|s| !s.contains(".system")));
    assert!(srcs.contains(&"~/.claude/skills/demo/SKILL.md".to_string()));
    let mem = claude
        .notes
        .iter()
        .find(|n| {
            n.kind == "memory" && n.project_folder.as_deref() == Some(abs("work/alpha").as_str())
        })
        .expect("alpha memory");
    assert_eq!(mem.title, "alpha memory");
    assert!(claude
        .notes
        .iter()
        .any(|n| n.project_folder.as_deref() == Some(abs("work/beta").as_str())));
    let grok = &tools[2];
    let g = grok
        .notes
        .iter()
        .find(|n| n.source.contains("gamma-1234abcd"))
        .unwrap();
    assert_eq!(
        g.project_folder.as_deref(),
        Some(abs("work/gamma").as_str())
    );
    assert!(tools[3].found && tools[3].notes.is_empty());
    assert!(!tools[5].found);
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&abs("work/alpha").as_str()));
    assert!(paths.contains(&abs("work/gamma").as_str()));
    assert!(!paths.iter().any(|p| p.contains(".parzi")));
    if cfg!(windows) {
        let a = folders
            .iter()
            .find(|f| f.path == abs("work/alpha"))
            .unwrap();
        assert_eq!(a.sources, ["claude", "codex"]);
        assert!(a.last_used.is_some());
    }
}

#[test]
fn import_writes_vault_layout_idempotently() {
    let t = tmp();
    let env = fixture(&t);
    let (tools, _) = local_scan(&env);
    let find = |part: &str| {
        tools
            .iter()
            .flat_map(|t| &t.notes)
            .find(|n| n.source.replace('\\', "/").contains(part))
            .unwrap()
            .source
            .clone()
    };
    let notes = vec![
        find(".claude/skills/demo/SKILL.md"),
        find(&format!(
            "{}/memory/MEMORY.md",
            claude_encode(&abs("work/alpha"))
        )),
        find(&format!(
            "{}/memory/MEMORY.md",
            claude_encode(&abs("work/beta"))
        )),
        find("C--lost/memory"),
        find(".codex/AGENTS.md"),
        find(".grok/memory-v2/global/MEMORY.md"),
        find("zeta-0000ffff"),
        env.home
            .join(".codex")
            .join("auth.json")
            .to_string_lossy()
            .into_owned(),
    ];
    let vault = env.parzi.join("brain");
    put(
        &vault.join("projects").join("alpha.md"),
        "---\ntitle: alpha\nfolder: /elsewhere/alpha\n---\n",
    );
    put(
        &vault.join("projects").join("mine.md"),
        "---\ntitle: mine\nfolder: ~/proj\n---\n",
    );
    let folders = vec![
        abs("work/alpha"),
        format!("{}/", abs("work/alpha")),
        env.home.join("proj").to_string_lossy().into_owned(),
        "relative".into(),
    ];
    for _ in 0..2 {
        let r = import_with(&env, &notes, &folders);
        assert_eq!(r.notes, 7);
        assert_eq!(r.projects, 2);
        assert_eq!(r.skipped.len(), 2, "{:?}", r.skipped);
        assert!(r.skipped[0].starts_with("relative: "), "{:?}", r.skipped);
        assert!(r.skipped[1].starts_with("auth.json: "), "{:?}", r.skipped);
    }
    let projects = files_with(&vault.join("projects"), "md");
    assert_eq!(projects.len(), 3);
    let p = fs::read_to_string(vault.join("projects").join("alpha-2.md")).unwrap();
    assert_eq!(
        p,
        format!(
            "---\ntitle: alpha\nfolder: {}\n---\n\n# alpha\n",
            abs("work/alpha")
        )
    );
    let skill = fs::read_to_string(sub(&vault, "imported/claude/skills/demo.md")).unwrap();
    assert_eq!(
        skill,
        "---\ntitle: demo\nsource: claude:~/.claude/skills/demo/SKILL.md\ndescription: Runs the demo\n---\n\n# Demo\n"
    );
    let mem = fs::read_to_string(sub(&vault, "imported/claude/memory/alpha-2/MEMORY.md")).unwrap();
    assert!(mem.starts_with("---\ntitle: alpha memory\nsource: claude:~/.claude/projects/"));
    assert!(mem.contains("projects: [alpha-2]\n---\n\nremember alpha\n"));
    let beta = fs::read_to_string(sub(&vault, "imported/claude/memory/beta/MEMORY.md")).unwrap();
    assert!(!beta.contains("projects:"));
    assert!(sub(&vault, "imported/claude/memory/c-lost/MEMORY.md").is_file());
    assert!(sub(&vault, "imported/codex/AGENTS.md").is_file());
    assert!(sub(&vault, "imported/grok/memory/global/MEMORY.md").is_file());
    assert!(sub(&vault, "imported/grok/memory/zeta-0000ffff/MEMORY.md").is_file());
}
