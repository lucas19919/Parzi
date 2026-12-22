use super::location::note_path;
use super::note::{blocks, fields_for, list_line, parse, rewrite, split, Resolver};
use super::project::note_in_project_folder;
use super::search::unfold;
use super::*;
use crate::error::ParziError;

#[test]
fn new_projects_go_beside_the_others_never_into_parzis_own_folders() {
    // A drive path is only absolute on Windows.
    let top = if cfg!(windows) { "D:/" } else { "/" };
    let at = |rest: &str| format!("{top}{rest}");
    let own = at("Users/me/.parzi");
    let folders = [
        at("Repos/Parzi"),
        at("IsarWebsites"),
        at("Repos/sepia"),
        at("Users/me/.parzi/scratch/3bbf/strohmann"),
        at("Users/me/.parzi/scratch/aa11/x"),
        at("Users/me/.parzi/scratch/bb22/y"),
    ];
    let own = Path::new(&own);
    assert_eq!(
        root_of(&folders, Some(own)),
        Some(PathBuf::from(at("Repos")))
    );
    assert_eq!(root_of(&folders[3..], Some(own)), None);
    assert_eq!(root_of(&[top.to_string()], Some(own)), None);
}

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::at(dir.path().join("brain"));
    (dir, v)
}

fn summary_of(raw: &str) -> String {
    parse("n.md".into(), raw, 0, 0, &Resolver::new(&[]), "test-device")
        .meta
        .summary
}

#[test]
fn frontmatter_parses_and_rewrites_only_owned_keys() {
    let raw = "---\ntitle: \"Auth: notes\"\nprojects:\n  - parzi\n  - 'web'\ntags: [rust, \"a, b\"]\nfolder: C:\\code\\parzi\nsource: obsidian # imported\npinned: true\nextra:\n  nested: 1\n---\n# Heading\n\nBody [[x]]\n";
    let (front, body) = split(raw);
    let f = fields_for(&blocks(front.unwrap()), "pc");
    assert_eq!(f.title.as_deref(), Some("Auth: notes"));
    assert_eq!(f.projects, ["parzi", "web"]);
    assert_eq!(f.tags, ["rust", "a, b"]);
    assert_eq!(f.folder.as_deref(), Some("C:\\code\\parzi"));
    assert_eq!(f.source.as_deref(), Some("obsidian"));
    assert!(f.pinned);
    assert_eq!(body, "# Heading\n\nBody [[x]]\n");
    assert_eq!(rewrite(raw, &[]), raw);
    let one = vec!["parzi".to_string()];
    let moved = rewrite(
        raw,
        &[
            ("projects", list_line("projects", &one, true)),
            ("title", None),
        ],
    );
    assert!(moved.contains("projects:\n  - parzi\ntags: [rust"));
    assert!(moved.contains("extra:\n  nested: 1\n---\n"));
    assert!(!moved.contains("title:"));
    assert!(moved.ends_with("---\n# Heading\n\nBody [[x]]\n"));
    let fresh = rewrite(
        "plain body\n",
        &[("projects", list_line("projects", &one, false))],
    );
    assert_eq!(fresh, "---\nprojects: [parzi]\n---\nplain body\n");
    let crlf = "---\r\nkeep: me\r\n---\r\nbody\r\n";
    assert_eq!(
        rewrite(crlf, &[("pinned", Some("pinned: true".into()))]),
        "---\r\nkeep: me\r\npinned: true\r\n---\r\nbody\r\n"
    );
    let tricky = "say \"hi\": C:\\x, [y]";
    assert_eq!(yaml_unquote(&yaml_quote(tricky)), tricky);
    assert_eq!(yaml_quote("C:\\code\\parzi"), "C:\\code\\parzi");
    assert_eq!(split("no front\n---\nx"), (None, "no front\n---\nx"));
    assert_eq!(split("\u{feff}bom body"), (None, "bom body"));
    assert_eq!(
        rewrite(
            "\u{feff}bom body",
            &[("pinned", Some("pinned: true".into()))]
        ),
        "---\npinned: true\n---\nbom body"
    );
    assert_eq!(
        split("---\nunclosed: yes\n"),
        (None, "---\nunclosed: yes\n")
    );
}

#[test]
fn wikilinks_resolve_by_path_then_unique_stem() {
    let (_d, v) = vault();
    for p in ["a.md", "sub/B.md", "x/dup.md", "y/dup.md"] {
        v.write(p, "").unwrap();
    }
    let meta = v
        .write(
            "n.md",
            "[[sub/b]] [[b|alias]] [[A#part]] [[dup]] [[nope]] [[a.md]] ![[sub/B.md]] [[x/dup]]",
        )
        .unwrap();
    assert_eq!(meta.links, ["sub/B.md", "a.md", "x/dup.md"]);
    assert_eq!(meta.title, "n");
}

#[test]
fn each_device_keeps_its_own_project_folder() {
    let d = tempfile::tempdir().unwrap();
    let pc = Vault::at_device(d.path(), "pc-windows");
    let laptop = Vault::at_device(d.path(), "laptop-macos");
    let p = pc
        .project_upsert(Some("app"), "App", "C:\\src\\app")
        .unwrap();
    assert_eq!(p.folder, "C:\\src\\app");
    let seen = laptop.projects();
    assert_eq!((seen.len(), seen[0].folder.as_str()), (1, ""));
    assert_eq!(laptop.project_at("/Users/l/src/app"), None);
    laptop
        .project_upsert(Some("app"), "App", "/Users/l/src/app")
        .unwrap();
    assert_eq!(laptop.projects()[0].folder, "/Users/l/src/app");
    assert_eq!(
        pc.projects()[0].folder,
        "C:\\src\\app",
        "the PC keeps its folder"
    );
    let raw = pc.read("projects/app.md").unwrap();
    assert!(
        raw.contains("folder@pc-windows:") && raw.contains("folder@laptop-macos:"),
        "{raw}"
    );
    assert!(!raw.contains("\nfolder:"), "{raw}");
}

#[test]
fn a_project_holds_several_folders_and_each_routes_to_it() {
    let d = tempfile::tempdir().unwrap();
    let pc = Vault::at_device(d.path(), "pc-windows");
    let laptop = Vault::at_device(d.path(), "laptop-macos");
    pc.project_upsert(Some("app"), "App", "/src/app").unwrap();
    let p = pc
        .project_set_folders(
            "app",
            &[
                "/src/app".into(),
                "/src/api".into(),
                " ".into(),
                "/SRC/API".into(),
            ],
        )
        .unwrap();
    assert_eq!(p.folder, "/src/app", "the first is where it starts");
    assert_eq!(
        p.folders,
        ["/src/app", "/src/api"],
        "blank and repeated folders go"
    );
    assert_eq!(pc.project_at("/src/api/server").as_deref(), Some("app"));
    let ctx = pc.context(Path::new("/src/api"), None).unwrap();
    assert_eq!(ctx.project.map(|p| p.slug).as_deref(), Some("app"));
    assert!(
        laptop.projects()[0].folders.is_empty(),
        "another device has none of them"
    );
    // Back to one folder: the list goes, the first stays.
    let p = pc.project_set_folders("app", &["/src/api".into()]).unwrap();
    assert_eq!(p.folders, ["/src/api"]);
    assert!(!pc.read("projects/app.md").unwrap().contains("folders@"));
    assert!(
        pc.project_set_folders("app", &[]).is_err(),
        "a project keeps a folder"
    );
    // Its look: a colour and up to two characters, read back and cleared.
    let p = pc.project_look("app", Some("teal"), Some(" APX ")).unwrap();
    assert_eq!(
        (p.color.as_deref(), p.icon.as_deref()),
        (Some("teal"), Some("AP"))
    );
    assert!(pc.project_look("app", Some("red; x: y"), None).is_err());
    let p = pc.project_look("app", None, None).unwrap();
    assert_eq!((p.color, p.icon), (None, None));
    assert_eq!(p.folders, ["/src/api"], "the folders stay");
}

#[test]
fn a_plain_folder_is_claimed_by_the_device_that_has_it() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("projects")).unwrap();
    std::fs::write(
        d.path().join("projects").join("old.md"),
        "---\ntitle: Old\nfolder: C:\\old\n---\nbody\n",
    )
    .unwrap();
    let pc = Vault::at_device(d.path(), "pc-windows");
    assert_eq!(
        pc.projects()[0].folder,
        "C:\\old",
        "a plain folder still counts"
    );
    assert_eq!(pc.claim_plain_folders(), 1);
    assert_eq!(pc.claim_plain_folders(), 0, "claimed once");
    let raw = pc.read("projects/old.md").unwrap();
    assert!(
        raw.contains("folder@pc-windows:") && raw.ends_with("body\n"),
        "{raw}"
    );
    let other = Vault::at_device(d.path(), "server-linux");
    assert_eq!(other.projects()[0].folder, "", "not the server's folder");
}

#[test]
fn projects_collect_notes_by_frontmatter_and_by_link() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    let folder = folder.to_str().unwrap();
    let p = v.project_upsert(None, "Parzi App!", folder).unwrap();
    assert_eq!(
        (p.slug.as_str(), p.note.as_str()),
        ("parzi-app", "projects/parzi-app.md")
    );
    assert_eq!(
        (p.title.as_str(), p.folder.as_str()),
        ("Parzi App!", folder)
    );
    v.write("one.md", "---\nprojects: [parzi-app]\n---\nfirst")
        .unwrap();
    v.write("two.md", "see [[parzi-app]]").unwrap();
    v.write("three.md", "unrelated").unwrap();
    v.write("projects/loose.md", "no folder, so not a project")
        .unwrap();
    let all = v.projects();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].notes, ["one.md", "two.md"]);
    assert_eq!(
        v.map("three.md", "parzi-app", true).unwrap().projects,
        ["parzi-app"]
    );
    assert_eq!(
        v.read("three.md").unwrap(),
        "---\nprojects: [parzi-app]\n---\nunrelated"
    );
    assert_eq!(v.projects()[0].notes, ["one.md", "three.md", "two.md"]);
    v.write("projects/parzi-app/probe.md", "filed, not tagged")
        .unwrap();
    v.write("projects/parzi-app/nested/deep.md", "too deep to claim")
        .unwrap();
    assert_eq!(
        v.projects()[0].notes,
        [
            "one.md",
            "projects/parzi-app/probe.md",
            "three.md",
            "two.md"
        ]
    );
    v.map("one.md", "parzi-app", false).unwrap();
    assert_eq!(v.read("one.md").unwrap(), "---\n---\nfirst");
    assert_eq!(
        v.project_upsert(None, "Parzi App", "elsewhere")
            .unwrap()
            .slug,
        "parzi-app-2"
    );
    v.write(
        "projects/parzi-app.md",
        "---\ntitle: Old\nowner: lucas\nfolder: x\n---\nbody stays\n",
    )
    .unwrap();
    let updated = v
        .project_upsert(Some("parzi-app"), "Parzi", folder)
        .unwrap();
    assert_eq!(updated.title, "Parzi");
    let raw = v.read("projects/parzi-app.md").unwrap();
    assert!(
        raw.starts_with("---\ntitle: Parzi\nowner: lucas\nfolder@"),
        "{raw}"
    );
    assert!(!raw.contains("\nfolder: "), "{raw}");
    assert!(raw.ends_with("---\nbody stays\n"), "{raw}");
    assert!(v.project_upsert(Some("a/b"), "x", folder).is_err());
    assert!(v.project_upsert(None, "x", " ").is_err());
}

#[test]
fn non_ascii_note_names_do_not_split_inside_a_char() {
    let prefix = "projects/a/";
    let path = "Notizen/Größe.md";
    assert!(
        !path.is_char_boundary(prefix.len()),
        "fixture must straddle"
    );
    assert!(!note_in_project_folder(path, prefix));
    assert!(note_in_project_folder("projects/A/Größe.md", prefix));
    assert!(!note_in_project_folder("projects/a/", prefix));
    assert!(!note_in_project_folder("projects/a/sub/x.md", prefix));
    let (_d, v) = vault();
    v.project_upsert(Some("a"), "A", "C:\\code\\a").unwrap();
    v.write("Notizen/Größe.md", "x").unwrap();
    v.write("projects/a/Überblick.md", "y").unwrap();
    assert_eq!(v.projects()[0].notes, ["projects/a/Überblick.md"]);
}

#[test]
fn routing_and_context_pick_the_same_project() {
    let (d, v) = vault();
    let code = d.path().join("code");
    std::fs::create_dir_all(code.join("app").join("src")).unwrap();
    let shown = |p: &Path| p.to_str().unwrap().to_string();
    v.project_upsert(Some("beta"), "Beta", &shown(&code))
        .unwrap();
    v.project_upsert(Some("alpha"), "Alpha", &format!("{}/", shown(&code)))
        .unwrap();
    let app = code.join("app");
    v.project_upsert(Some("app"), "App", &shown(&app)).unwrap();
    v.write("n.md", "---\nprojects: [all]\n---\nx").unwrap();
    let both = |cwd: &Path| {
        let routed = v.project_at(&shown(cwd));
        let ctx = v.context(cwd, None).and_then(|c| c.project).map(|p| p.slug);
        assert_eq!(routed, ctx, "{}", cwd.display());
        routed
    };
    assert_eq!(
        both(&code).as_deref(),
        Some("alpha"),
        "equal folders: first slug"
    );
    assert_eq!(
        both(&app.join("src")).as_deref(),
        Some("app"),
        "deepest wins"
    );
    assert_eq!(both(d.path()), None);
    assert_eq!(v.project_at("  "), None);
    if cfg!(windows) {
        let upper = PathBuf::from(shown(&app.join("src")).to_uppercase());
        assert_eq!(both(&upper).as_deref(), Some("app"));
    }
    v.project_archive("app", true).unwrap();
    assert_eq!(
        both(&app).as_deref(),
        Some("alpha"),
        "archived projects stop routing"
    );
}

#[test]
fn notes_over_the_cap_are_refused_not_truncated() {
    let (_d, v) = vault();
    let big = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
    let err = v.write("big.md", &big).unwrap_err();
    assert!(matches!(err, ParziError::Validation(_)), "{err}");
    let full = v.root().join("huge.md");
    std::fs::create_dir_all(v.root()).unwrap();
    std::fs::write(&full, format!("# Huge\n\n{big}")).unwrap();
    let meta = v.list().into_iter().find(|m| m.path == "huge.md").unwrap();
    assert_eq!(meta.title, "Huge", "an oversized note still lists");
    assert!(matches!(v.read("huge.md"), Err(ParziError::Validation(_))));
    assert!(v.set_pinned("huge.md", true).is_err());
    assert_eq!(
        std::fs::metadata(&full).unwrap().len(),
        big.len() as u64 + 8
    );
}

#[test]
fn non_utf8_notes_read_leniently_and_keep_their_bytes_on_edit() {
    let (_d, v) = vault();
    let full = v.root().join("latin.md");
    std::fs::create_dir_all(v.root()).unwrap();
    std::fs::write(&full, b"---\ntitle: Old\n---\nK\xe4se\n").unwrap();
    assert_eq!(
        v.read("latin.md").unwrap(),
        "---\ntitle: Old\n---\nK\u{fffd}se\n"
    );
    assert!(v.set_pinned("latin.md", true).unwrap().pinned);
    assert_eq!(
        std::fs::read(&full).unwrap(),
        b"---\ntitle: Old\npinned: true\n---\nK\xe4se\n"
    );
    std::fs::write(&full, b"---\ntitle: K\xe4se\n---\nbody\n").unwrap();
    assert!(matches!(
        v.set_pinned("latin.md", true),
        Err(ParziError::Validation(_))
    ));
    assert_eq!(
        v.read("latin.md").unwrap(),
        "---\ntitle: K\u{fffd}se\n---\nbody\n"
    );
}

#[test]
fn project_ops_never_reach_plain_notes() {
    let (_d, v) = vault();
    v.write("projects/sub/note.md", "plain").unwrap();
    v.write("projects/plain.md", "no folder").unwrap();
    for slug in ["sub/note", "sub\\note", "all", " ", "../x"] {
        assert!(v.project_delete(slug).is_err(), "{slug:?}");
        assert!(v.project_archive(slug, true).is_err(), "{slug:?}");
    }
    assert!(matches!(
        v.project_delete("plain"),
        Err(ParziError::Validation(_))
    ));
    assert!(v.project_archive("plain", true).is_err());
    assert_eq!(v.read("projects/sub/note.md").unwrap(), "plain");
    assert_eq!(v.read("projects/plain.md").unwrap(), "no folder");
}

#[test]
fn long_titles_clip_and_the_on_demand_list_fits_the_cap() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    std::fs::create_dir_all(&folder).unwrap();
    v.project_upsert(Some("demo"), "Demo", folder.to_str().unwrap())
        .unwrap();
    let title = "T".repeat(500);
    let body = "word ".repeat(100);
    for i in 0..50 {
        v.write(
            &format!("n{i:02}.md"),
            &format!("---\ntitle: {title}\nprojects: [demo]\n---\n{body}"),
        )
        .unwrap();
    }
    let ctx = v.context(&folder, None).unwrap();
    let first = v.list().into_iter().find(|m| m.path == "n00.md").unwrap();
    assert_eq!(first.title.chars().count(), TITLE_MAX);
    assert!(first.title.ends_with('…'));
    assert_eq!(ctx.listed.len(), 50);
    assert!(ctx.chars <= CONTEXT_CAP, "{}", ctx.chars);
    let shown = ctx.text.matches("\n- n").count();
    assert!(shown < 50, "{shown}");
    assert!(ctx
        .text
        .ends_with(&format!("\n- …and {} more (brain_search)", 50 - shown)));
}

#[test]
fn projects_archive_and_delete() {
    let (_d, v) = vault();
    let folder = "C:\\code\\demo";
    v.project_upsert(Some("demo"), "Demo", folder).unwrap();
    assert_eq!(v.projects().len(), 1);
    v.project_archive("demo", true).unwrap();
    assert!(v.projects().is_empty(), "archived projects leave the list");
    assert!(v.read("projects/demo.md").is_ok(), "the note stays on disk");
    v.project_archive("demo", false).unwrap();
    assert_eq!(v.projects().len(), 1, "unarchive brings it back");
    assert!(v.project_archive("missing", true).is_err());
    let rel = v.project_delete("demo").unwrap();
    assert_eq!(rel, "projects/demo.md");
    assert!(v.projects().is_empty());
    assert!(v.project_delete("demo").is_err(), "deleting twice fails");
}

#[test]
fn context_pins_in_full_and_lists_the_rest_with_a_summary() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    v.write(
        "projects/demo.md",
        &format!(
            "---\ntitle: Demo\nfolder: {}\n---\nRust CLI. Run `cargo xtask` before a commit.\n",
            folder.display()
        ),
    )
    .unwrap();
    v.write(
        "notes/style.md",
        "---\nprojects: [demo]\npinned: true\n---\n# Code style\n\nNo comments; match the file around you.\n",
    )
    .unwrap();
    v.write(
        "notes/release.md",
        "---\nprojects: [demo]\n---\n# Release\n\n- Bump the **version**, then tag it.\n\n1. Build\n2. Upload\n",
    )
    .unwrap();
    v.write(
        "notes/me.md",
        "---\ntitle: About me\nprojects: [all]\npinned: true\n---\nI like short answers.\n",
    )
    .unwrap();
    v.write(
        "notes/machines.md",
        "---\nprojects: [all]\ndescription: Which machines and shells I use\n---\nLong inventory…\n",
    )
    .unwrap();
    v.write("notes/other.md", "Unrelated.").unwrap();
    let ctx = v.context(&folder.join("src"), None).unwrap();
    assert_eq!(ctx.project.as_ref().map(|p| p.slug.as_str()), Some("demo"));
    assert_eq!(ctx.attached, ["notes/style.md", "notes/me.md"]);
    assert_eq!(ctx.listed, ["notes/release.md", "notes/machines.md"]);
    assert!(ctx.overflow.is_empty());
    assert_eq!(
        ctx.text,
        format!(
            "# The user's notes (Parzi brain)\n\
             Pinned notes are included in full. On-demand notes are listed with a one-line summary; read one with brain_read when the task needs it.\n\
             \n\
             ## Project: Demo\n\
             Folder: {}\n\
             \n\
             Rust CLI. Run `cargo xtask` before a commit.\n\
             \n\
             ## Code style (notes/style.md)\n\
             \n\
             # Code style\n\
             \n\
             No comments; match the file around you.\n\
             \n\
             ## About me (notes/me.md)\n\
             \n\
             I like short answers.\n\
             \n\
             ## On demand\n\
             - notes/release.md — Release: Bump the version, then tag it.\n\
             - notes/machines.md — machines: Which machines and shells I use",
            folder.display()
        )
    );
    assert_eq!(ctx.chars, ctx.text.chars().count());
    assert_eq!(ctx.tokens, ctx.chars.div_ceil(4));
}

#[test]
fn context_without_a_project_carries_only_notes_for_every_session() {
    let (d, v) = vault();
    assert!(v.context(Path::new(""), None).is_none());
    v.write("notes/plain.md", "nothing global").unwrap();
    assert!(v.context(Path::new(""), None).is_none());
    assert!(v.context(d.path(), None).is_none());
    v.write(
        "notes/me.md",
        "---\nprojects: [all]\npinned: true\n---\nI prefer short answers.",
    )
    .unwrap();
    v.write(
        "notes/tools.md",
        "---\nprojects: [ALL]\ndescription: Which CLIs are installed\n---\nlong body",
    )
    .unwrap();
    let ctx = v.context(Path::new(""), None).unwrap();
    assert!(ctx.project.is_none());
    assert_eq!(ctx.attached, ["notes/me.md"]);
    assert_eq!(ctx.listed, ["notes/tools.md"]);
    assert_eq!(
        ctx.text,
        format!(
            "{CONTEXT_HEAD}\n\n## me (notes/me.md)\n\nI prefer short answers.\n\n## On demand\n- notes/tools.md — tools: Which CLIs are installed"
        )
    );
    assert_eq!(v.context(d.path(), None).unwrap(), ctx);
    assert_eq!(v.context(Path::new("  "), None).unwrap(), ctx);
}

#[test]
fn pinned_notes_that_do_not_fit_move_to_on_demand() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    std::fs::create_dir_all(&folder).unwrap();
    v.project_upsert(Some("demo"), "Demo", folder.to_str().unwrap())
        .unwrap();
    let big = "x".repeat(5_000);
    for name in ["a", "b", "c"] {
        v.write(
            &format!("{name}.md"),
            &format!("---\nprojects: [demo]\npinned: true\n---\n{big}"),
        )
        .unwrap();
    }
    v.write("d.md", "---\nprojects: [demo]\npinned: true\n---\nsmall")
        .unwrap();
    v.write("e.md", "---\nprojects: [demo]\n---\nnot pinned")
        .unwrap();
    let ctx = v.context(&folder, None).unwrap();
    assert_eq!(ctx.attached, ["a.md", "b.md", "d.md"]);
    assert_eq!(ctx.listed, ["c.md", "e.md"]);
    assert_eq!(ctx.overflow, ["c.md"]);
    assert!(ctx.chars <= CONTEXT_CAP, "{}", ctx.chars);
    assert!(ctx.text.ends_with(&format!(
        "\n\n## On demand\n- c.md — c (pinned, too long to include in full): {}…\n- e.md — e: not pinned",
        "x".repeat(SUMMARY_MAX - 1)
    )));
    for i in 0..50 {
        v.write(&format!("more/n{i:02}.md"), "[[demo]]").unwrap();
    }
    let ctx = v.context(&folder, None).unwrap();
    assert_eq!(ctx.listed.len(), 52);
    assert!(ctx.chars <= CONTEXT_CAP, "{}", ctx.chars);
    let shown = ctx.text.matches("\n- more/").count();
    assert!((40..50).contains(&shown), "{shown}");
    assert!(ctx
        .text
        .ends_with(&format!("\n- …and {} more (brain_search)", 50 - shown)));
    let report = v.overflow();
    assert_eq!(report.len(), 1, "{report:?}");
    assert_eq!(report["c.md"], ["demo"]);
}

#[test]
fn project_pins_come_first_and_the_cap_holds_to_the_last_char() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    std::fs::create_dir_all(&folder).unwrap();
    v.project_upsert(Some("demo"), "Demo", folder.to_str().unwrap())
        .unwrap();
    let big = "y".repeat(CONTEXT_CAP - 1_000);
    v.write(
        "aaa.md",
        &format!("---\nprojects: [all]\npinned: true\n---\n{big}"),
    )
    .unwrap();
    v.write(
        "zzz.md",
        &format!(
            "---\nprojects: [demo]\npinned: true\n---\n{}",
            "z".repeat(2_000)
        ),
    )
    .unwrap();
    let ctx = v.context(&folder, None).unwrap();
    assert_eq!(ctx.attached, ["zzz.md"]);
    assert_eq!(ctx.overflow, ["aaa.md"]);
    assert!(ctx.text.contains("\n- aaa.md — aaa (pinned, too long"));
    let bare = v.context(d.path(), None).unwrap();
    assert_eq!(bare.attached, ["aaa.md"]);
    assert!(bare.overflow.is_empty());
    assert_eq!(v.overflow()["aaa.md"], ["demo"]);

    for pad in [0, 1, 7, 30, 60, 200] {
        let (d, v) = vault();
        let folder = d.path().join("code");
        std::fs::create_dir_all(&folder).unwrap();
        v.project_upsert(Some("demo"), "Demo", folder.to_str().unwrap())
            .unwrap();
        let used = v.context(&folder, None).unwrap().chars;
        let section = "\n\n## p (p.md)\n\n".chars().count();
        let fill = CONTEXT_CAP - used - section - pad;
        v.write(
            "p.md",
            &format!(
                "---\nprojects: [demo]\npinned: true\n---\n{}",
                "p".repeat(fill)
            ),
        )
        .unwrap();
        for i in 0..80 {
            v.write(&format!("n/{i:02}.md"), "---\nprojects: [demo]\n---\nshort")
                .unwrap();
        }
        let ctx = v.context(&folder, None).unwrap();
        assert!(ctx.chars <= CONTEXT_CAP, "pad {pad}: {}", ctx.chars);
        assert!(ctx.text.contains("\n\n## On demand"), "pad {pad}");
        assert!(ctx.text.ends_with(" more (brain_search)"), "pad {pad}");
        assert_eq!(ctx.listed.len() + ctx.attached.len(), 81, "pad {pad}");
    }
}

#[test]
fn everywhere_and_project_notes_merge_once_in_the_deepest_project() {
    let (d, v) = vault();
    let outer = d.path().join("code");
    let inner = outer.join("inner");
    std::fs::create_dir_all(inner.join("src")).unwrap();
    v.project_upsert(Some("outer"), "Outer", outer.to_str().unwrap())
        .unwrap();
    v.project_upsert(Some("inner"), "Inner", inner.to_str().unwrap())
        .unwrap();
    v.write(
        "both.md",
        "---\ntitle: Both\nprojects: [inner, all]\npinned: true\n---\nshared rule",
    )
    .unwrap();
    v.write(
        "global.md",
        "---\ntitle: Zeta global\nprojects: [all]\npinned: true\n---\nglobal rule",
    )
    .unwrap();
    v.write(
        "local.md",
        "---\ntitle: Alpha local\npinned: true\n---\nsee [[inner]]",
    )
    .unwrap();
    v.write("outer.md", "---\nprojects: [outer]\n---\nouter only")
        .unwrap();
    let ctx = v.context(&inner.join("src"), None).unwrap();
    assert_eq!(ctx.project.as_ref().unwrap().slug, "inner");
    assert_eq!(ctx.attached, ["local.md", "both.md", "global.md"]);
    assert!(ctx.listed.is_empty());
    assert_eq!(ctx.text.matches("(both.md)").count(), 1);
    assert!(!ctx.text.contains("## On demand"));
    let top = v.context(&outer, None).unwrap();
    assert_eq!(top.project.as_ref().unwrap().slug, "outer");
    assert_eq!(top.attached, ["both.md", "global.md"]);
    assert_eq!(top.listed, ["outer.md"]);
    assert!(Vault::at(d.path().join("missing"))
        .context(&inner, None)
        .is_none());
}

#[test]
fn a_session_s_own_project_wins_over_its_folder() {
    let (d, v) = vault();
    let app = d.path().join("app");
    std::fs::create_dir_all(&app).unwrap();
    v.project_upsert(Some("app"), "App", app.to_str().unwrap())
        .unwrap();
    v.project_upsert(
        Some("site"),
        "Site",
        d.path().join("site").to_str().unwrap(),
    )
    .unwrap();
    let by_folder = v.context(&app, None).unwrap();
    assert_eq!(by_folder.project.as_ref().unwrap().slug, "app");
    let named = v.context(&app, Some("site")).unwrap();
    assert_eq!(named.project.as_ref().unwrap().slug, "site");
    let gone = v.context(&app, Some("archived")).unwrap();
    assert_eq!(
        gone.project.as_ref().unwrap().slug,
        "app",
        "falls back to the folder"
    );
}

#[test]
fn all_is_reserved_for_every_session() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    let f = folder.to_str().unwrap();
    assert!(matches!(
        v.project_upsert(Some("all"), "x", f),
        Err(ParziError::Validation(_))
    ));
    assert!(v.project_upsert(Some(" ALL "), "x", f).is_err());
    assert_eq!(v.project_upsert(None, "All", f).unwrap().slug, "all-2");
    v.write("projects/all.md", &format!("---\nfolder: {f}\n---\n"))
        .unwrap();
    v.write("projects/ALL.md", &format!("---\nfolder: {f}\n---\n"))
        .unwrap();
    let slugs: Vec<String> = v.projects().into_iter().map(|p| p.slug).collect();
    assert_eq!(slugs, ["all-2"]);
    v.write("n.md", "x").unwrap();
    assert!(v.map("n.md", EVERYWHERE, true).unwrap().everywhere());
    assert!(!v.map("n.md", "All", false).unwrap().everywhere());
}

#[test]
fn summaries_prefer_the_description_then_the_first_prose_line() {
    assert_eq!(
        summary_of("---\ndescription: Short and   sweet\n---\n# H\n\nBody line"),
        "Short and sweet"
    );
    assert_eq!(
        summary_of("---\ndescription: >-\n  Folded\n  text\nother: x\n---\nBody"),
        "Folded text"
    );
    assert_eq!(
        summary_of("---\ndescription: \"\"\n---\nBody wins"),
        "Body wins"
    );
    assert_eq!(
        summary_of(
            "# Heading\n\n```rust\nlet x = 1;\n```\n\n- **Bold** item with `__init__` and [[target|alias]], [[page#part]] and [a link](http://x)\n"
        ),
        "Bold item with __init__ and alias, page and a link"
    );
    assert_eq!(summary_of("> quoted *step*   here"), "quoted step here");
    assert_eq!(summary_of("## Steps\n\n1. First step\n"), "First step");
    assert_eq!(summary_of("- [ ] open task"), "open task");
    assert_eq!(summary_of("---\n\n***\n\n2 * 3 = 6"), "2 * 3 = 6");
    assert_eq!(summary_of("\u{feff}plain start"), "plain start");
    assert_eq!(summary_of("# Only a heading\n\n```\ncode\n```"), "");
    let long = summary_of(&"word ".repeat(60));
    assert_eq!(long.chars().count(), SUMMARY_MAX);
    assert!(long.ends_with("word…"), "{long}");
    let wide = summary_of(&"é".repeat(300));
    assert_eq!(wide, format!("{}…", "é".repeat(SUMMARY_MAX - 1)));
}

#[test]
fn pinning_round_trips_and_keeps_other_keys_and_line_endings() {
    let (_d, v) = vault();
    let raw = "---\r\ntitle: Keep\r\ntags: [a, b]\r\n---\r\nBody\r\n";
    v.write("n.md", raw).unwrap();
    assert!(v.set_pinned("n.md", true).unwrap().pinned);
    let pinned = "---\r\ntitle: Keep\r\ntags: [a, b]\r\npinned: true\r\n---\r\nBody\r\n";
    assert_eq!(v.read("n.md").unwrap(), pinned);
    assert!(v.set_pinned("n.md", true).unwrap().pinned);
    assert_eq!(v.read("n.md").unwrap(), pinned);
    let off = v.set_pinned("n.md", false).unwrap();
    assert!(!off.pinned);
    assert_eq!((off.title.as_str(), off.tags.len()), ("Keep", 2));
    assert_eq!(v.read("n.md").unwrap(), raw);
    v.write("plain.md", "just text\n").unwrap();
    assert!(v.set_pinned("plain.md", true).unwrap().pinned);
    assert_eq!(
        v.read("plain.md").unwrap(),
        "---\npinned: true\n---\njust text\n"
    );
    v.write("f.md", "---\npinned: false\nx: 1\n---\nb").unwrap();
    v.set_pinned("f.md", false).unwrap();
    assert_eq!(v.read("f.md").unwrap(), "---\nx: 1\n---\nb");
    v.write("t.md", "---\npinned: no\n---\nb").unwrap();
    v.set_pinned("t.md", true).unwrap();
    assert_eq!(v.read("t.md").unwrap(), "---\npinned: true\n---\nb");
    assert!(v.set_pinned("../out.md", true).is_err());
    assert!(v.set_pinned("missing.md", true).is_err());
}

#[test]
fn search_puts_title_hits_first() {
    let (_d, v) = vault();
    v.write("one.md", &format!("{}needle in the body", "x ".repeat(100)))
        .unwrap();
    v.write("two.md", "# The Needle\nnothing here").unwrap();
    v.write("three.md", "nothing").unwrap();
    let hits = v.search("NEEDLE");
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(paths, ["two.md", "one.md"]);
    assert_eq!(hits[0].title, "The Needle");
    assert!(hits[1].snippet.starts_with('…') && hits[1].snippet.ends_with("needle in the body"));
    assert!(v.search("  ").is_empty());
    assert!(Vault::at("/no/such/vault").search("x").is_empty());
}

#[test]
fn search_needs_every_word_and_ranks_title_words_then_hits() {
    let (_d, v) = vault();
    v.write("apart.md", "Run xtask first, then cargo build.")
        .unwrap();
    v.write("half.md", "cargo only").unwrap();
    v.write("titled.md", "# Cargo notes\nuse xtask").unwrap();
    v.write("both.md", "---\ntitle: Cargo xtask\n---\nbody")
        .unwrap();
    v.write("many.md", "xtask cargo xtask cargo xtask").unwrap();
    let paths = |q: &str| -> Vec<String> { v.search(q).into_iter().map(|h| h.path).collect() };
    let ranked = ["both.md", "titled.md", "many.md", "apart.md"];
    assert_eq!(paths("cargo  XTASK"), ranked);
    assert_eq!(
        paths("xtask cargo cargo"),
        ranked,
        "order and repeats do not matter"
    );
    assert!(paths("cargo nope").is_empty());
    assert_eq!(
        paths("cargo"),
        ["titled.md", "both.md", "many.md", "apart.md", "half.md"]
    );
    let hit = v.search("build then").remove(0);
    assert_eq!(hit.path, "apart.md");
    assert_eq!(hit.snippet, "Run xtask first, then cargo build.");
    for i in 0..25 {
        v.write(&format!("many/{i:02}.md"), "cargo xtask").unwrap();
    }
    assert_eq!(v.search("cargo xtask").len(), MAX_HITS);
    let wide = "İ".repeat(80);
    let hay = format!("{wide} needle");
    let at = unfold(&hay, hay.to_lowercase().find("needle").unwrap());
    assert_eq!(&hay[at..], "needle");
}

#[test]
fn conflict_copies_are_named_by_the_sync() {
    for (copy, original) in [
        ("notes/a.conflict-pc.md", Some("notes/a.md")),
        ("a.conflict-laptop-macos-2.md", Some("a.md")),
        ("a.MD.conflict-pc.md", Some("a.MD")),
        ("a.conflict-pc.MD", Some("a.md")),
        ("a.conflict-.md", None),
        ("a.conflict-PC.md", None),
        ("notes/.conflict-pc.md", None),
        ("a.conflicts-pc.md", None),
        ("a.md", None),
    ] {
        assert_eq!(conflict_original(copy).as_deref(), original, "{copy}");
    }
}

#[test]
fn conflict_copies_stay_out_of_context_and_search_until_settled() {
    let (d, v) = vault();
    let folder = d.path().join("code");
    std::fs::create_dir_all(&folder).unwrap();
    let f = folder.to_str().unwrap();
    v.project_upsert(Some("demo"), "Demo", f).unwrap();
    let home = v.read("projects/demo.md").unwrap();
    v.write("projects/demo.conflict-laptop-macos.md", &home)
        .unwrap();
    v.write(
        "notes/rule.md",
        "---\nprojects: [demo]\npinned: true\n---\nuse tabs",
    )
    .unwrap();
    v.write(
        "notes/rule.conflict-laptop-macos.md",
        "---\nprojects: [demo]\npinned: true\n---\nuse spaces",
    )
    .unwrap();
    v.write("notes/me.md", "---\nprojects: [all]\n---\nshort answers")
        .unwrap();
    v.write(
        "notes/me.conflict-pc-2.md",
        "---\nprojects: [all]\n---\nlong answers",
    )
    .unwrap();
    v.write("orphan.conflict-pc.md", "use the only copy")
        .unwrap();

    let of = |p: &str| {
        v.list()
            .into_iter()
            .find(|m| m.path == p)
            .unwrap()
            .conflict_of
    };
    assert_eq!(
        of("notes/rule.conflict-laptop-macos.md").as_deref(),
        Some("notes/rule.md")
    );
    assert_eq!(
        of("notes/me.conflict-pc-2.md").as_deref(),
        Some("notes/me.md")
    );
    assert_eq!(
        of("orphan.conflict-pc.md"),
        None,
        "no original: a plain note"
    );
    assert_eq!(of("notes/rule.md"), None);
    let projects = v.projects();
    assert_eq!(projects.len(), 1, "a copy of a project note is no project");
    assert_eq!(
        projects[0].notes,
        ["notes/rule.conflict-laptop-macos.md", "notes/rule.md"],
        "the view still files the copy with its project"
    );
    assert_eq!(v.project_at(f).as_deref(), Some("demo"));

    let ctx = v.context(&folder, None).unwrap();
    assert_eq!(ctx.attached, ["notes/rule.md"]);
    assert_eq!(ctx.listed, ["notes/me.md"]);
    assert!(!ctx.text.contains("conflict"), "{}", ctx.text);
    assert!(!ctx.text.contains("spaces") && !ctx.text.contains("long answers"));
    let found: Vec<String> = v.search("use").into_iter().map(|h| h.path).collect();
    assert_eq!(found, ["notes/rule.md", "orphan.conflict-pc.md"]);

    assert!(
        v.resolve_conflict("notes/me.md", true).is_err(),
        "not a copy"
    );
    assert_eq!(
        v.resolve_conflict("notes/me.conflict-pc-2.md", false)
            .unwrap(),
        "notes/me.md"
    );
    assert!(v.read("notes/me.conflict-pc-2.md").is_err());
    assert!(v.read("notes/me.md").unwrap().ends_with("short answers"));
    assert_eq!(
        v.resolve_conflict("notes/rule.conflict-laptop-macos.md", true)
            .unwrap(),
        "notes/rule.md"
    );
    assert!(v.read("notes/rule.md").unwrap().ends_with("use spaces"));
    assert!(v.read("notes/rule.conflict-laptop-macos.md").is_err());
    v.resolve_conflict("projects/demo.conflict-laptop-macos.md", false)
        .unwrap();
    assert!(v.resolve_conflict("orphan.conflict-pc.md", false).is_err());
    assert!(v.read("orphan.conflict-pc.md").is_ok());
    assert_eq!(
        v.resolve_conflict("orphan.conflict-pc.md", true).unwrap(),
        "orphan.md"
    );
    assert_eq!(v.read("orphan.md").unwrap(), "use the only copy");
    let left: Vec<String> = v.list().into_iter().map(|m| m.path).collect();
    assert_eq!(
        left,
        [
            "notes/me.md",
            "notes/rule.md",
            "orphan.md",
            "projects/demo.md"
        ]
    );
}

#[test]
fn note_paths_stay_inside_the_vault() {
    for bad in [
        "../x.md",
        "a/../../x.md",
        "/abs.md",
        "C:\\x.md",
        "C:x.md",
        "notes.txt",
        ".obsidian/app.md",
        "a/.hidden.md",
        "",
        "dir/",
        ".md",
    ] {
        assert!(note_path(bad).is_err(), "{bad:?}");
    }
    assert_eq!(note_path("a\\b.md").unwrap(), "a/b.md");
    assert_eq!(note_path("./a//b.MD").unwrap(), "a/b.MD");
    let (d, v) = vault();
    assert!(v.write("../escape.md", "x").is_err());
    assert!(!d.path().join("escape.md").exists());
    assert!(v.delete("../escape.md").is_err());
    let meta = v.write("deep/new/note.md", "# Hi").unwrap();
    assert_eq!(
        (meta.path.as_str(), meta.title.as_str()),
        ("deep/new/note.md", "Hi")
    );
    std::fs::create_dir_all(v.root().join(".obsidian")).unwrap();
    std::fs::write(v.root().join(".obsidian/hidden.md"), "x").unwrap();
    let listed: Vec<String> = v.list().into_iter().map(|m| m.path).collect();
    assert_eq!(listed, ["deep/new/note.md"]);
    v.delete("deep/new/note.md").unwrap();
    assert!(v.list().is_empty());
    assert_eq!(v.resolve(" ").unwrap(), v.root());
    assert!(v.resolve("deep/new/note").is_err());
    assert_eq!(
        v.resolve("deep\\new/note.md").unwrap(),
        v.root().join("deep").join("new").join("note.md")
    );
    assert!(v.resolve("../x.md").is_err());
    assert!(v.resolve("C:\\x.md").is_err());
    assert!(inside(d.path(), &d.path().join("brain")));
    assert!(inside(&d.path().join("brain"), &d.path().join("brain")));
    assert!(!inside(&d.path().join("brain"), d.path()));
    assert!(!inside(&d.path().join("bra"), &d.path().join("brain")));
    assert!(!inside(Path::new(""), d.path()));
}
