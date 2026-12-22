use super::*;

#[test]
fn lexical_normalize_floors_at_root() {
    let norm = |s: &str| normalize_lexical(Path::new(s));
    #[cfg(windows)]
    {
        assert_eq!(norm("C:\\proj\\a\\..\\b"), PathBuf::from("C:\\proj\\b"));
        assert_eq!(norm("C:\\..\\x"), PathBuf::from("C:\\x"));
    }
    assert_eq!(norm("/proj/a/../b"), PathBuf::from("/proj/b"));
    assert_eq!(norm("/../x"), PathBuf::from("/x"));
    assert_eq!(norm("/a/./b"), PathBuf::from("/a/b"));
}

#[test]
fn resolve_path_accepts_any_non_empty_path() {
    assert!(resolve_path("").is_err());
    assert!(resolve_path("   ").is_err());
    #[cfg(windows)]
    assert_eq!(
        resolve_path("  D:\\Repos\\Parzi\\a\\..\\b.txt  ").unwrap(),
        PathBuf::from("D:\\Repos\\Parzi\\b.txt")
    );
    assert_eq!(
        resolve_path("/tmp/foo/../bar.md").unwrap(),
        PathBuf::from("/tmp/bar.md")
    );
}

#[test]
fn remote_or_device_recognizes_unc_and_nt_paths() {
    for bad in [
        r"\\attacker\s\a.png",
        "//attacker/s/a.png",
        r"\/attacker\s",
        r"/\attacker\s",
        r"\\?\C:\x.png",
        r"\\?\UNC\attacker\s\a.png",
        r"\\.\PhysicalDrive0",
        r"\??\UNC\attacker\s\a.png",
        r"  \\attacker\s",
    ] {
        assert!(remote_or_device(bad), "{bad}");
    }
    assert!(!remote_or_device(r"C:\proj\a.png"));
    assert!(!remote_or_device("/home/me/a.png"));
    assert!(!remote_or_device("a/b.png"));
}

#[test]
fn network_paths_are_never_opened_but_any_local_one_is() {
    for bad in [
        r"\\attacker\s\a.png",
        "//attacker/s/a.txt",
        r"\\?\UNC\attacker\s",
    ] {
        assert!(resolve_path(bad).is_err(), "{bad}");
    }
    assert!(resolve_path(r"C:\anywhere\a.txt").is_ok());
    assert!(resolve_path("/anywhere/a.txt").is_ok());
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("parzi-files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn list_dir_reads_one_folder_folders_first_and_stays_inside() {
    let dir = temp_dir("tree");
    std::fs::create_dir_all(dir.join("src/lib")).unwrap();
    std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
    std::fs::create_dir_all(dir.join(".github")).unwrap();
    std::fs::write(dir.join("README.md"), "").unwrap();
    std::fs::write(dir.join("b.txt"), "").unwrap();
    std::fs::write(dir.join("src/main.ts"), "").unwrap();
    let root = dir.to_string_lossy().to_string();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let names = |rel: &str| {
        rt.block_on(list_dir(root.clone(), rel.into())).map(|v| {
            v.into_iter()
                .map(|e| format!("{}{}", e.name, if e.dir { "/" } else { "" }))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        names("").unwrap(),
        [".github/", "src/", "b.txt", "README.md"]
    );
    assert_eq!(names("src").unwrap(), ["lib/", "main.ts"]);
    assert!(names("../").is_err() || names("..").is_err());
    assert!(names("src/../..").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_args_resolves_local_files_and_skips_flags_and_network() {
    let dir = temp_dir("args");
    let md = dir.join("note.md");
    std::fs::write(&md, "# Hi").unwrap();
    // file:///C:/… on Windows, file:///var/… on Unix, where the path
    // brings its own leading slash (four would make it a network path).
    let p = md.to_string_lossy().replace('\\', "/");
    let uri = format!("file://{}{p}", if p.starts_with('/') { "" } else { "/" });
    let args = vec![
        "--devtools".into(),
        "note.md".into(),
        uri,
        r"\\server\share\a.md".into(),
        "missing.md".into(),
    ];
    let got = file_args(&args, Some(&dir));
    let expected = normalize_lexical(&md).to_string_lossy().into_owned();
    assert_eq!(got, vec![expected.clone(), expected]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_local_link_handles_relative_workspace_root_extensionless_and_dirs() {
    let root = temp_dir("links");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("docs").join("sub")).unwrap();
    std::fs::create_dir_all(root.join("guides")).unwrap();
    let readme = root.join("README.md");
    let sibling = root.join("docs").join("sub").join("sibling.md");
    let guide = root.join("docs").join("guide.md");
    let v2 = root.join("docs").join("v2.0.md");
    let dir_readme = root.join("guides").join("README.md");
    for f in [&readme, &sibling, &guide, &v2, &dir_readme] {
        std::fs::write(f, "# Doc").unwrap();
    }
    let sub = root.join("docs").join("sub");
    let sub_s = sub.to_string_lossy();
    let root_s = root.to_string_lossy();

    // Sibling relative link
    assert_eq!(
        resolve_local_link_sync("./sibling.md", &sub_s, "").unwrap(),
        Some(normalize_lexical(&sibling).to_string_lossy().into_owned())
    );
    // Parent relative link
    assert_eq!(
        resolve_local_link_sync("../../README.md", &sub_s, "").unwrap(),
        Some(normalize_lexical(&readme).to_string_lossy().into_owned())
    );
    // Repo-root-relative without workspace_dir (discovered via .git)
    assert_eq!(
        resolve_local_link_sync("docs/guide.md", &sub_s, "").unwrap(),
        Some(normalize_lexical(&guide).to_string_lossy().into_owned())
    );
    // Leading-slash root-relative link
    assert_eq!(
        resolve_local_link_sync("/docs/guide.md", &sub_s, &root_s).unwrap(),
        Some(normalize_lexical(&guide).to_string_lossy().into_owned())
    );
    // Extensionless and dotted-name extensionless markdown links
    assert_eq!(
        resolve_local_link_sync("../guide", &sub_s, "").unwrap(),
        Some(normalize_lexical(&guide).to_string_lossy().into_owned())
    );
    assert_eq!(
        resolve_local_link_sync("../v2.0", &sub_s, "").unwrap(),
        Some(normalize_lexical(&v2).to_string_lossy().into_owned())
    );
    // Directory link -> README.md
    assert_eq!(
        resolve_local_link_sync("guides", &sub_s, &root_s).unwrap(),
        Some(
            normalize_lexical(&dir_readme)
                .to_string_lossy()
                .into_owned()
        )
    );
    // Network path refused
    assert!(resolve_local_link_sync(r"\\attacker\share\x.md", &sub_s, "").is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn read_text_handles_utf8_and_utf16_boms() {
    let dir = temp_dir("bom");
    let u8p = dir.join("u8.md");
    std::fs::write(&u8p, "\u{FEFF}# Hello").unwrap();
    assert_eq!(read_text(&u8p).unwrap(), "# Hello");

    let u16p = dir.join("u16.md");
    let mut bytes = vec![0xFFu8, 0xFE];
    for u in "# World".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&u16p, bytes).unwrap();
    assert_eq!(read_text(&u16p).unwrap(), "# World");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_stamp_tracks_changes_and_rejects_network_paths() {
    let dir = temp_dir("stamp");
    let p = dir.join("doc.md");
    let ps = p.to_string_lossy().into_owned();
    assert_eq!(file_stamp_sync(&ps).unwrap(), None);
    std::fs::write(&p, "# v1").unwrap();
    let s1 = file_stamp_sync(&ps).unwrap();
    assert!(s1.is_some());
    std::fs::write(&p, "# v2 with more text").unwrap();
    let s2 = file_stamp_sync(&ps).unwrap();
    assert_ne!(s1, s2);
    assert!(file_stamp_sync(r"\\attacker\share\doc.md").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
