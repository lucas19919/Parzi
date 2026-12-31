use super::*;

fn cmd_echo() -> &'static str {
    "echo hello-shell"
}

fn cmd_sleep(secs: u64) -> String {
    if cfg!(windows) {
        format!("Start-Sleep -Seconds {secs}")
    } else {
        format!("sleep {secs}")
    }
}

fn tmp() -> PathBuf {
    std::env::temp_dir()
}

fn scrub(sid: &str) {
    if let Ok(dir) = parzi_core::paths::sessions_dir() {
        let _ = std::fs::remove_dir_all(dir.join(sid));
    }
}

#[tokio::test]
async fn jobs_list_background_and_foreground_commands() {
    let reg = ShellRegistry::new("test-jobs");
    reg.exec(cmd_echo(), &tmp(), Duration::from_secs(30), false)
        .await
        .unwrap();
    let sleeper = cmd_sleep(30);
    let id = reg.start(&sleeper, &tmp()).unwrap();
    let jobs = reg.jobs();
    assert_eq!(jobs.len(), 2);
    assert!(!jobs[0].background && !jobs[0].running && jobs[0].cmd == cmd_echo());
    assert!(jobs[1].background && jobs[1].running && jobs[1].cmd == sleeper);
    assert!(reg.kill(&id));
    assert!(!reg.jobs()[1].running, "killed is no longer running");
    scrub("test-jobs");
}

#[test]
fn extracts_loopback_urls_from_server_output() {
    let vite = "\x1b[32m  ➜  Local:   \x1b[36mhttp://localhost:5173/\x1b[0m\n  ➜  Network: http://192.168.1.10:5173/\n";
    assert_eq!(extract_loopback_urls(vite), vec!["http://localhost:5173"]);

    let py = "Serving HTTP on http://0.0.0.0:8000/ and https://127.0.0.1:8443/app, ignore https://example.com";
    assert_eq!(
        extract_loopback_urls(py),
        vec!["http://localhost:8000", "https://127.0.0.1:8443/app"]
    );

    let v6 = "Listening on http://[::1]:3000/ and http://[::]:4000/";
    assert_eq!(
        extract_loopback_urls(v6),
        vec!["http://[::1]:3000", "http://localhost:4000"]
    );
}

#[tokio::test]
async fn foreground_echo_returns_output() {
    let reg = ShellRegistry::new("test-echo");
    let out = reg
        .exec(cmd_echo(), &tmp(), Duration::from_secs(30), false)
        .await
        .unwrap();
    assert!(!out.timed_out);
    assert!(out.text.contains("hello-shell"), "{}", out.text);
    assert!(!out.truncated);
    assert!(out.spill.is_none());
    assert_eq!(out.exit, Some(0));
    scrub("test-echo");
}

#[tokio::test]
async fn foreground_timeout_kills() {
    let reg = ShellRegistry::new("test-timeout");
    let out = reg
        .exec(&cmd_sleep(30), &tmp(), Duration::from_millis(400), false)
        .await
        .unwrap();
    assert!(out.timed_out, "a 30s sleep must trip a 400ms deadline");
    scrub("test-timeout");
}

#[tokio::test]
async fn foreground_chatty_command_still_times_out() {
    let reg = ShellRegistry::new("test-chatty");
    let chatty = if cfg!(windows) {
        "while ($true) { 'tick'; Start-Sleep -Milliseconds 20 }"
    } else {
        "while true; do echo tick; sleep 0.02; done"
    };
    let out = tokio::time::timeout(
        Duration::from_secs(180),
        reg.exec(chatty, &tmp(), Duration::from_secs(10), false),
    )
    .await
    .expect("a chatty command must not outlive its deadline")
    .unwrap();
    assert!(out.timed_out);
    assert!(out.text.contains("tick"), "{}", out.text);
    scrub("test-chatty");
}

#[test]
fn tails_cut_on_char_boundaries() {
    let mut s = "é".repeat(10);
    assert!(keep_tail(&mut s, 5));
    assert_eq!(s, "éé");
    let mut short = String::from("ok");
    assert!(!keep_tail(&mut short, 5));
    assert_eq!(short, "ok");
}

#[test]
fn logs_tail_never_splits_a_char() {
    let reg = ShellRegistry::new("test-utf8");
    let mut sh = LiveShell::reserved("test", tmp(), None);
    sh.ingest("é".repeat(100).as_bytes());
    sh.exit = Some(0);
    sh.drained = true;
    reg.reg().shells.insert("sh-1".into(), sh);
    for tail in [1, 7, 33] {
        let t = reg.logs("sh-1", 0, tail).unwrap();
        assert!(t.text.len() <= tail, "{tail}: {:?}", t.text);
        assert!(t.text.chars().all(|c| c == 'é'), "{tail}: {:?}", t.text);
    }
    assert!(!reg.inner.is_poisoned());
}

#[tokio::test]
async fn background_lifecycle() {
    let reg = ShellRegistry::new("test-bg");
    let id = reg.start(&cmd_sleep(30), &tmp()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let tail = reg.logs(&id, 0, 4096).unwrap();
    assert!(tail.running);
    assert!(reg.kill(&id));
    for _ in 0..50 {
        if reg.logs(&id, 0, 16).is_some_and(|t| !t.running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let tail = reg.logs(&id, tail.next_offset, 4096).unwrap();
    assert!(!tail.running);
    scrub("test-bg");
}

#[tokio::test]
async fn background_cap_refuses_the_ninth_before_it_runs() {
    let reg = ShellRegistry::new("test-cap");
    for _ in 0..MAX_BACKGROUND_PER_SESSION {
        reg.start(&cmd_sleep(30), &tmp()).unwrap();
    }
    let dir = tmp().join(format!("parzi-cap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("ran.txt");
    let _ = std::fs::remove_file(&marker);
    assert!(reg.start("echo ran > ran.txt", &dir).is_err());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!marker.exists(), "a refused command must never start");
    reg.kill_all();
    let _ = std::fs::remove_dir_all(&dir);
    scrub("test-cap");
}

#[tokio::test]
async fn logs_offset_walks_forward() {
    let reg = ShellRegistry::new("test-offset");
    let id = reg.start(cmd_echo(), &tmp()).unwrap();
    let mut off = 0;
    // Up to 2 min: a virus scanner can hold up a new program for one.
    for _ in 0..1200 {
        if let Some(t) = reg.logs(&id, off, 4096) {
            off = t.next_offset;
            if !t.running {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let tail = reg.logs(&id, 0, 4096).unwrap();
    assert!(tail.text.contains("hello-shell"), "{:?}", tail.text);
    reg.kill(&id);
    scrub("test-offset");
}

#[tokio::test]
async fn background_stderr_reaches_the_log() {
    let reg = ShellRegistry::new("test-stderr");
    let cmd = if cfg!(windows) {
        "[Console]::Error.WriteLine('err-marker')"
    } else {
        "echo err-marker 1>&2"
    };
    let id = reg.start(cmd, &tmp()).unwrap();
    let mut seen = String::new();
    for _ in 0..1200 {
        let t = reg.logs(&id, 0, 4096).unwrap();
        seen = t.text;
        if !t.running && seen.contains("err-marker") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(seen.contains("err-marker"), "{seen:?}");
    scrub("test-stderr");
}

#[tokio::test]
async fn hosts_persist_restart_and_remove() {
    let sid = format!("test-hosts-{}", std::process::id());
    scrub(&sid);
    let cmd = if cfg!(windows) {
        "Write-Output 'Local: http://localhost:5199/'; Start-Sleep -Seconds 30"
    } else {
        "echo 'Local: http://localhost:5199/'; sleep 30"
    };
    let reg = ShellRegistry::new(&sid);
    let first_job = reg.start(cmd, &tmp()).unwrap();
    let mut found = Vec::new();
    for _ in 0..1200 {
        found = reg.hosts();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        found.len(),
        1,
        "host should be discovered from server banner"
    );
    assert!(found[0].running);
    assert_eq!(found[0].urls, vec!["http://localhost:5199"]);
    assert_eq!(found[0].job_id.as_deref(), Some(first_job.as_str()));
    let host_id = found[0].id.clone();

    // Stopping keeps the host entry available for restart.
    assert!(reg.kill(&first_job));
    let stopped = reg.hosts();
    assert_eq!(stopped.len(), 1);
    assert!(!stopped[0].running);

    // Fresh registry (simulating Parzi restart) loads the persisted host.
    let saved = ShellRegistry::hosts_saved(&sid);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, host_id);
    assert!(!saved[0].running);

    let reg2 = ShellRegistry::new(&sid);
    let restarted = reg2.restart_host(&host_id).await.unwrap();
    assert!(restarted.running);
    assert_eq!(restarted.urls, vec!["http://localhost:5199"]);
    assert!(restarted.job_id.is_some());

    // Removing stops the live process and deletes the persisted host.
    assert!(reg2.remove_host(&host_id));
    assert!(reg2.hosts().is_empty());
    assert!(ShellRegistry::hosts_saved(&sid).is_empty());
    reg2.kill_all();
    scrub(&sid);
}

#[tokio::test]
async fn a_command_past_its_time_goes_on_in_the_background() {
    let sid = "test-goes-on";
    let reg = ShellRegistry::new(sid);
    let cmd = if cfg!(windows) {
        "echo first; Start-Sleep -Seconds 4; echo second"
    } else {
        "echo first; sleep 4; echo second"
    };
    let out = reg
        .exec(cmd, &tmp(), Duration::from_secs(2), true)
        .await
        .unwrap();
    let id = out.moved.expect("still running");
    assert!(out.timed_out && out.exit.is_none());
    assert!(reg.jobs().iter().any(|j| j.id == id && j.running));
    let mut seen = reg.logs(&id, 0, 4096).unwrap();
    for _ in 0..100 {
        if !seen.running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        seen = reg.logs(&id, 0, 4096).unwrap();
    }
    assert_eq!(seen.exit, Some(0));
    assert!(seen.text.contains("first") && seen.text.contains("second"));
    // Another start of Parzi knows only what it left on disk.
    let later = ShellRegistry::new(sid);
    assert!(later.logs(&id, 0, 4096).is_none());
    assert!(later.left_behind(&id, 4096).unwrap().contains("second"));
    assert_eq!(later.left_behind("sh-99", 4096), None);
    assert_eq!(later.left_behind("../x", 4096), None);
    scrub(sid);
}
