//! Terminals with real programs in them, apart from the unit tests: the shells
//! they start would add to the load on the timed ones.

use std::time::Duration;

use parzi_runtime::terminal::{terminals, Env, Info, Kind, Spec};

fn ask(cmd: &str) -> Info {
    terminals()
        .open(Spec {
            kind: Kind::Ask,
            session: Some("s-test".into()),
            title: "Test".into(),
            reason: String::new(),
            cmd: Some(cmd.into()),
            cwd: std::env::temp_dir(),
            env: Env::Full,
        })
        .expect("a terminal opens")
}

async fn until(id: &str, what: &str, ok: impl Fn(&Info) -> bool) -> Info {
    for _ in 0..300 {
        let info = terminals().info(id).expect("still listed");
        if ok(&info) {
            return info;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{what} never came: {:?}", terminals().text(id, 4000));
}

fn asking() -> &'static str {
    if cfg!(windows) {
        "$n = Read-Host 'Your name'; $s = Read-Host -AsSecureString 'Password'; Write-Host \"hi $n $($s.Length)\"; exit 3"
    } else {
        "printf 'Your name: '; read n; printf 'Password: '; stty -echo; read s; stty echo; echo; echo \"hi $n ${#s}\"; exit 3"
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_asks_waits_for_the_person_and_goes_on() {
    let t = ask(asking());
    let at = until(&t.id, "the first question", |i| i.waiting.is_some()).await;
    assert!(at.waiting.unwrap().contains("Your name"));
    assert!(terminals().write(&t.id, "Ada\r"));
    let at = until(&t.id, "the password", |i| {
        i.waiting.as_deref().is_some_and(|w| w.contains("Password"))
    })
    .await;
    assert!(at.running);
    assert!(terminals().write(&t.id, "hunter2\r"));
    let (end, _) = terminals()
        .ended(&t.id, Duration::from_secs(30), 100)
        .await
        .unwrap();
    assert_eq!(
        (end.running, end.exit, end.stopped),
        (false, Some(3), false)
    );
    let text = terminals().text(&t.id, 4000).unwrap();
    assert!(text.contains("hi Ada 7"), "{text}");
    assert!(!text.contains("hunter2"), "a hidden password shows: {text}");
    assert!(!text.contains('\u{1b}'), "{text:?}");
    terminals().close(&t.id);
    assert!(terminals().info(&t.id).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn all_output_can_be_read_and_from_where_a_view_left_off() {
    let cmd = if cfg!(windows) {
        "1..200 | ForEach-Object { \"line $_\" }"
    } else {
        "i=1; while [ $i -le 200 ]; do echo \"line $i\"; i=$((i+1)); done"
    };
    let t = ask(cmd);
    let (end, _) = terminals()
        .ended(&t.id, Duration::from_secs(30), 100)
        .await
        .unwrap();
    assert_eq!(end.exit, Some(0));
    let text = terminals().text(&t.id, 100_000).unwrap();
    for n in [1, 57, 200] {
        assert!(
            text.lines().any(|l| l == format!("line {n}")),
            "{n}: {text}"
        );
    }
    let tail = terminals().text(&t.id, 60).unwrap();
    assert!(
        tail.starts_with('…') && tail.ends_with("line 200"),
        "{tail}"
    );
    let all = terminals().read(&t.id, 0).unwrap();
    assert_eq!(all.at, 0);
    let half = all.data.len() as u64 / 2;
    let rest = terminals().read(&t.id, half).unwrap();
    assert_eq!(rest.at, half);
    assert_eq!(rest.data[..], all.data[all.data.len() / 2..]);
    let past = terminals().read(&t.id, u64::MAX).unwrap();
    assert!(past.data.is_empty());
    terminals().close(&t.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_can_be_stopped() {
    let t = ask(if cfg!(windows) {
        "Start-Sleep 120"
    } else {
        "sleep 120"
    });
    assert!(terminals().stop(&t.id));
    let (end, _) = terminals()
        .ended(&t.id, Duration::from_secs(20), 100)
        .await
        .unwrap();
    assert!(!end.running && end.stopped);
    assert!(!terminals().stop(&t.id), "it already ended");
    terminals().close(&t.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_closed_while_it_runs_still_says_how_it_ended() {
    let t = ask(asking());
    until(&t.id, "the first question", |i| i.waiting.is_some()).await;
    let id = t.id.clone();
    let waits =
        tokio::spawn(async move { terminals().ended(&id, Duration::from_secs(30), 4000).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    terminals().close(&t.id);
    let (end, text) = waits.await.unwrap().unwrap();
    assert!(!end.running && end.stopped);
    assert!(text.contains("Your name"), "{text}");
}
