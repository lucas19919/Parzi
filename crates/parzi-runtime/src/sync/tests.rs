use super::*;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).into(), (*b).into()))
        .collect()
}

fn act(steps: &[(String, Act)], path: &str) -> Act {
    steps
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, a)| *a)
        .unwrap()
}

#[test]
fn three_way_plan_moves_each_change_the_right_way() {
    let base = map(&[
        ("same", "1"),
        ("mine", "1"),
        ("theirs", "1"),
        ("both", "1"),
        ("gone-there", "1"),
        ("gone-here", "1"),
        ("edit-vs-gone", "1"),
    ]);
    let here = map(&[
        ("same", "1"),
        ("mine", "2"),
        ("theirs", "1"),
        ("both", "2"),
        ("gone-there", "1"),
        ("edit-vs-gone", "2"),
        ("new-here", "9"),
    ]);
    let there = map(&[
        ("same", "1"),
        ("mine", "1"),
        ("theirs", "3"),
        ("both", "3"),
        ("gone-here", "1"),
        ("new-there", "8"),
    ]);
    let s = plan(&here, &there, &base);
    assert_eq!(act(&s, "same"), Act::Keep);
    assert_eq!(act(&s, "mine"), Act::Push);
    assert_eq!(act(&s, "theirs"), Act::Pull);
    assert_eq!(act(&s, "both"), Act::Conflict);
    assert_eq!(act(&s, "gone-there"), Act::DeleteHere);
    assert_eq!(act(&s, "gone-here"), Act::DeleteThere);
    assert_eq!(act(&s, "edit-vs-gone"), Act::Push, "an edit beats a delete");
    assert_eq!(act(&s, "new-here"), Act::Push);
    assert_eq!(act(&s, "new-there"), Act::Pull);
}

#[test]
fn first_sync_merges_and_marks_differences_as_conflicts() {
    let s = plan(
        &map(&[("a", "1"), ("b", "2")]),
        &map(&[("a", "1"), ("b", "3"), ("c", "4")]),
        &BTreeMap::new(),
    );
    assert_eq!(act(&s, "a"), Act::Keep);
    assert_eq!(act(&s, "b"), Act::Conflict);
    assert_eq!(act(&s, "c"), Act::Pull);
}

#[test]
fn conflict_copies_never_overwrite() {
    let taken = |p: &str| p == "n/a.conflict-pc.md";
    assert_eq!(
        conflict_path("n/a.md", "pc", &taken),
        "n/a.conflict-pc-2.md"
    );
    assert_eq!(conflict_path("b.md", "pc", &|_| false), "b.conflict-pc.md");
}

#[test]
fn settings_go_to_the_newer_side_and_home_wins_at_first_contact() {
    assert_eq!(
        settings_direction(5, 0, None),
        Some(true),
        "empty server: push"
    );
    assert_eq!(
        settings_direction(5, 7, None),
        Some(false),
        "server set: pull"
    );
    assert_eq!(settings_direction(5, 7, Some((7, 5))), None);
    assert_eq!(settings_direction(6, 7, Some((7, 5))), Some(true));
    assert_eq!(settings_direction(5, 8, Some((7, 5))), Some(false));
    assert_eq!(
        settings_direction(9, 8, Some((7, 5))),
        Some(true),
        "both: newer wins"
    );
    assert_eq!(settings_direction(6, 8, Some((7, 5))), Some(false));
}

type Hook = Box<dyn FnOnce() + Send>;

struct Server {
    vault: Vault,
    hooks: std::sync::Mutex<Vec<(&'static str, Hook)>>,
}

impl Server {
    fn new(root: &Path) -> Self {
        Self {
            vault: Vault::at(root),
            hooks: std::sync::Mutex::default(),
        }
    }

    fn on(&self, op: &'static str, f: impl FnOnce() + Send + 'static) {
        self.hooks.lock().unwrap().push((op, Box::new(f)));
    }
}

#[async_trait::async_trait]
impl NoteServer for Server {
    async fn call(&self, op: &str, body: Value) -> Result<Value, String> {
        let hook = {
            let mut hooks = self.hooks.lock().unwrap();
            hooks
                .iter()
                .position(|(o, _)| *o == op)
                .map(|at| hooks.remove(at).1)
        };
        if let Some(h) = hook {
            h();
        }
        Ok(match op {
            "brain.manifest" => crate::hub::brain_manifest_at(&self.vault),
            "brain.read" => crate::hub::brain_read_at(&self.vault, &body),
            "brain.apply" => crate::hub::brain_apply_at(&self.vault, &body),
            _ => return Err(format!("unknown op `{op}`")),
        })
    }
}

fn put(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn get(root: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(path)).ok()
}

#[tokio::test]
async fn an_edit_made_during_a_sync_survives_the_next_one() {
    let (h, t) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (here, there) = (h.path().to_path_buf(), t.path().to_path_buf());
    put(&here, "a.md", "v1");
    put(&here, "c.md", "same");
    put(&there, "c.md", "same");
    put(&there, "projects/p/plan.md", "theirs");
    let server = Server::new(&there);
    let (a, c) = (here.join("a.md"), here.join("c.md"));
    server.on("brain.apply", move || {
        std::fs::write(&a, "v2").unwrap();
        std::fs::write(&c, "edited").unwrap();
    });
    let vault = Vault::at(&here);
    let (report, agreed) = sync_notes(&vault, &server, &BTreeMap::new()).await.unwrap();
    assert_eq!((report.pushed, report.pulled), (1, 1));
    assert_eq!(report.changed, ["projects/p/plan.md"]);
    assert_eq!(
        agreed["a.md"],
        fnv(b"v1"),
        "what was sent, not what is there now"
    );
    assert_eq!(agreed["c.md"], fnv(b"same"));
    assert_eq!(get(&there, "a.md").as_deref(), Some("v1"));

    let (report, agreed) = sync_notes(&vault, &server, &agreed).await.unwrap();
    assert_eq!(report.pushed, 2, "both edits go out");
    assert_eq!(report.pulled, 0, "nothing comes back over them");
    assert_eq!(get(&there, "a.md").as_deref(), Some("v2"));
    assert_eq!(get(&there, "c.md").as_deref(), Some("edited"));
    assert_eq!(get(&here, "c.md").as_deref(), Some("edited"));
    assert_eq!(agreed["c.md"], fnv(b"edited"));
}

#[tokio::test]
async fn a_pull_never_lands_on_an_edit_made_meanwhile() {
    let (h, t) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (here, there) = (h.path().to_path_buf(), t.path().to_path_buf());
    put(&here, "n.md", "orig");
    put(&there, "n.md", "server edit");
    let base = BTreeMap::from([("n.md".to_string(), fnv(b"orig"))]);
    let server = Server::new(&there);
    let n = here.join("n.md");
    server.on("brain.read", move || {
        std::fs::write(&n, "local edit").unwrap()
    });
    let vault = Vault::at(&here);
    let (report, agreed) = sync_notes(&vault, &server, &base).await.unwrap();
    assert_eq!(report.pulled, 0);
    assert_eq!(get(&here, "n.md").as_deref(), Some("local edit"));
    assert_eq!(agreed["n.md"], fnv(b"orig"), "planned again next time");
    let (report, _) = sync_notes(&vault, &server, &agreed).await.unwrap();
    assert_eq!(report.conflicts, 1, "both changed: both kept");
    assert_eq!(get(&here, "n.md").as_deref(), Some("server edit"));
    let device = parzi_core::device::id();
    let aside = format!("n.conflict-{device}.md");
    assert_eq!(get(&here, &aside).as_deref(), Some("local edit"));
    assert_eq!(get(&there, &aside).as_deref(), Some("local edit"));
}

#[tokio::test]
async fn the_server_refuses_a_note_that_changed_since_it_was_listed() {
    let t = tempfile::tempdir().unwrap();
    let there = t.path().to_path_buf();
    put(&there, "n.md", "orig");
    let v = Vault::at(&there);
    let apply = |body: Value| crate::hub::brain_apply_at(&v, &body);
    let r = apply(json!({"put": [{"path": "n.md", "text": "x", "expect": fnv(b"old")}]}));
    assert_eq!(r["stale"], json!(["n.md"]));
    assert_eq!(r["put"], 0);
    assert_eq!(get(&there, "n.md").as_deref(), Some("orig"));
    let r = apply(json!({"put": [{"path": "n.md", "text": "x", "expect": ""}]}));
    assert_eq!(r["stale"], json!(["n.md"]), "expected new, but it is there");
    let r = apply(json!({"put": [{"path": "n.md", "text": "y", "expect": fnv(b"orig")}]}));
    assert_eq!(
        (r["put"].as_u64(), r["stale"].clone()),
        (Some(1), json!([]))
    );
    let r = apply(json!({"put": [{"path": "n.md", "text": "z"}]}));
    assert_eq!(r["put"], 1, "a device from before is not checked");
    assert_eq!(get(&there, "n.md").as_deref(), Some("z"));
    let r = apply(json!({"delete": ["n.md"], "delete_expect": {"n.md": fnv(b"y")}}));
    assert_eq!(r["stale"], json!(["n.md"]));
    assert!(
        get(&there, "n.md").is_some(),
        "a changed note is not deleted"
    );

    let h = tempfile::tempdir().unwrap();
    let here = h.path().to_path_buf();
    put(&there, "m.md", "orig");
    put(&here, "m.md", "mine");
    let base = BTreeMap::from([("m.md".to_string(), fnv(b"orig"))]);
    let server = Server::new(&there);
    let m = there.join("m.md");
    server.on("brain.apply", move || std::fs::write(&m, "theirs").unwrap());
    let vault = Vault::at(&here);
    let (report, agreed) = sync_notes(&vault, &server, &base).await.unwrap();
    assert_eq!(report.pushed, 0, "refused");
    assert_eq!(get(&there, "m.md").as_deref(), Some("theirs"));
    assert_eq!(agreed.get("m.md"), base.get("m.md"));
    let (report, _) = sync_notes(&vault, &server, &agreed).await.unwrap();
    assert_eq!(report.conflicts, 1);
    assert_eq!(get(&here, "m.md").as_deref(), Some("theirs"));
    let aside = format!("m.conflict-{}.md", parzi_core::device::id());
    assert_eq!(get(&there, &aside).as_deref(), Some("mine"), "nothing lost");
}

#[tokio::test]
async fn a_refused_conflict_copy_takes_no_push_back() {
    let (h, t) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (here, there) = (h.path().to_path_buf(), t.path().to_path_buf());
    put(&here, "a.md", "mine");
    put(&there, "a.md", "orig");
    put(&here, "n.md", "local");
    put(&there, "n.md", "server");
    let base = BTreeMap::from([
        ("a.md".to_string(), fnv(b"orig")),
        ("n.md".to_string(), fnv(b"orig")),
    ]);
    let server = Server::new(&there);
    let aside = format!("n.conflict-{}.md", parzi_core::device::id());
    let taken = there.join(&aside);
    server.on("brain.apply", move || {
        std::fs::write(&taken, "theirs").unwrap();
    });
    let vault = Vault::at(&here);
    let (report, _) = sync_notes(&vault, &server, &base).await.unwrap();
    assert_eq!(report.conflicts, 1);
    assert_eq!(
        report.pushed, 1,
        "a.md went out; the copy was never counted"
    );
    assert_eq!(get(&there, "a.md").as_deref(), Some("mine"));
}

#[test]
fn manifests_hash_notes_and_skip_the_rest() {
    let d = std::env::temp_dir().join(format!("parzi-sync-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("projects")).unwrap();
    std::fs::create_dir_all(d.join(".obsidian")).unwrap();
    std::fs::write(d.join("a.md"), "x").unwrap();
    std::fs::write(d.join("projects").join("p.md"), "y").unwrap();
    std::fs::write(d.join(".obsidian").join("w.md"), "z").unwrap();
    std::fs::write(d.join("pic.png"), "p").unwrap();
    let m = manifest(&d);
    assert_eq!(
        m.keys().cloned().collect::<Vec<_>>(),
        ["a.md", "projects/p.md"]
    );
    assert_eq!(m["a.md"], fnv(b"x"));
    assert_ne!(fnv(b"x"), fnv(b"y"));
    let _ = std::fs::remove_dir_all(&d);
}
