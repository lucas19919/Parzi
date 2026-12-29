//! Nothing here is shown on screen: the notifications are built and read
//! back, and the clicks are made the way Windows makes them.

use windows::core::w;
use windows::Win32::System::Com::{CoGetClassObject, CoRevokeClassObject};

use super::super::Button;
use super::*;

fn asks() -> Notice {
    Notice {
        id: "k-1".into(),
        session: "s-1".into(),
        title: "Fix <the> \"composer\" & more".into(),
        lines: vec![
            "Wants to run a command".into(),
            "echo 'a' && dir\u{7}\nsecond".into(),
        ],
        buttons: vec![
            Button {
                action: "allow".into(),
                label: "Allow".into(),
            },
            Button {
                action: "deny".into(),
                label: "Deny".into(),
            },
        ],
        stays: true,
        ..Notice::default()
    }
}

fn read(n: &Notice) -> XmlDocument {
    build(n).unwrap().Content().unwrap()
}

fn attr(doc: &XmlDocument, path: &str) -> String {
    doc.SelectSingleNode(&HSTRING::from(path))
        .unwrap()
        .InnerText()
        .unwrap()
        .to_string()
}

#[test]
fn windows_reads_back_what_was_said() {
    let doc = read(&asks());
    assert_eq!(attr(&doc, "//text[1]"), "Fix <the> \"composer\" & more");
    assert_eq!(attr(&doc, "//text[3]"), "echo 'a' && dir\nsecond");
    assert_eq!(attr(&doc, "//toast/@duration"), "long");
    assert_eq!(attr(&doc, "//action[1]/@content"), "Allow");
    let click: Click = serde_json::from_str(&attr(&doc, "//action[2]/@arguments")).unwrap();
    assert_eq!(
        (click.id, click.session, click.action),
        ("k-1".into(), "s-1".into(), "deny".into())
    );
    let click: Click = serde_json::from_str(&attr(&doc, "//toast/@launch")).unwrap();
    assert_eq!(click.action, "open");
    assert_eq!(attr(&doc, "//audio/@silent"), "true");
}

#[test]
fn a_question_has_a_box_and_a_long_id_still_fits() {
    let n = Notice {
        id: "remote:".to_string() + &"x".repeat(300),
        reply: Some("Your answer".into()),
        sound: true,
        ..Notice::default()
    };
    let doc = read(&n);
    assert_eq!(attr(&doc, "//input/@placeHolderContent"), "Your answer");
    assert_eq!(attr(&doc, "//action/@hint-inputId"), "reply");
    assert!(doc.SelectSingleNode(&HSTRING::from("//audio")).is_err());
    assert_ne!(xml::tag("a"), xml::tag("b"));
}

#[test]
fn a_click_comes_back_with_what_was_typed() {
    let clsid = GUID::from_u128(0x0b51_7e52_7d0b_4e0c_9a3b_64f2_88d1_0001);
    let (tx, rx) = mpsc::channel();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let cookie = serve_clicks(
        &clsid,
        Arc::new(move |c| {
            let _ = tx.send(c);
        }),
    )
    .unwrap();

    let factory: IClassFactory =
        unsafe { CoGetClassObject(&clsid, CLSCTX_LOCAL_SERVER, None) }.unwrap();
    let taker: INotificationActivationCallback = unsafe { factory.CreateInstance(None) }.unwrap();
    let args = HSTRING::from(r#"{"id":"k","session":"s","action":"reply"}"#);
    let typed = [NOTIFICATION_USER_INPUT_DATA {
        Key: w!("reply"),
        Value: w!("the blue one"),
    }];
    unsafe {
        taker
            .Activate(w!("com.parzi.test"), PCWSTR(args.as_ptr()), &typed)
            .unwrap();
        // Not ours, and nothing at all: no click, no crash.
        taker.Activate(w!("x"), w!("whatever"), &[]).unwrap();
    }
    let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        got,
        Click {
            id: "k".into(),
            session: "s".into(),
            action: "reply".into(),
            text: "the blue one".into(),
        }
    );
    assert!(rx.try_recv().is_err());
    unsafe { CoRevokeClassObject(cookie).unwrap() };
}
