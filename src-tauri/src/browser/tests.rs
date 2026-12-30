use super::policy::page_navigation;
use super::*;

#[test]
fn every_window_starts_the_browser_the_same_way() {
    let conf: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    assert_eq!(
        conf["app"]["windows"][0]["additionalBrowserArgs"], BROWSER_ARGS,
        "windows that ask for different ones cannot share a browser"
    );
}

#[test]
fn tabs_never_load_the_app_origin() {
    for bad in [
        "http://tauri.localhost/",
        "https://tauri.localhost/index.html",
        "http://TAURI.localhost./",
        "http://ipc.localhost/browser_show",
        "http://asset.localhost/C:/x.png",
        "http://x.tauri.localhost/",
        "tauri://localhost/",
        "asset://localhost/x",
        "ipc://localhost/x",
    ] {
        let url = Url::parse(bad).unwrap();
        assert!(app_origin(&url), "{bad}");
        assert!(http_page(bad).is_err(), "{bad}");
        assert!(!page_navigation(&url), "{bad}");
        assert_eq!(classify(&url), Target::Refuse, "{bad}");
    }
    let blob = Url::parse("blob:http://tauri.localhost/0b6c").unwrap();
    assert!(!page_navigation(&blob));
    for ok in [
        "https://example.com/",
        "http://localhost:3000/",
        "http://app.localhost/",
        "http://tauri.example.com/",
        "about:blank",
        "blob:https://example.com/0b6c",
    ] {
        let url = Url::parse(ok).unwrap();
        assert!(!app_origin(&url), "{ok}");
        assert!(page_navigation(&url), "{ok}");
        assert_eq!(classify(&url), Target::Page, "{ok}");
    }
    assert!(http_page("file:///C:/x").is_err());
}

#[test]
fn other_apps_links_ask_and_dangerous_ones_never_run() {
    for external in [
        "mailto:someone@example.com?subject=Hi",
        "tel:+4930123456",
        "zoommtg://zoom.us/join?confno=123",
        "vscode://file/c:/x.rs",
        "ms-windows-store://pdp/?productid=9NBLGGH4NNS1",
        "slack://open",
    ] {
        let url = Url::parse(external).unwrap();
        assert_eq!(classify(&url), Target::External, "{external}");
    }
    for refused in [
        "file:///C:/Windows/System32/calc.exe",
        "javascript:alert(1)",
        "vbscript:msgbox",
        "ms-msdt:/id PCWDiagnostic",
        "search-ms:query=x&crumb=location:\\\\evil\\share",
        "ms-officecmd:{}",
        "ms-appinstaller:?source=https://evil/x.msix",
        "view-source:https://example.com",
        "parzi://anything",
        "chrome://settings",
    ] {
        let url = Url::parse(refused).unwrap();
        assert_eq!(classify(&url), Target::Refuse, "{refused}");
    }
    let long = Url::parse(&format!("mailto:{}@x.com", "a".repeat(3000))).unwrap();
    assert_eq!(classify(&long), Target::Refuse);
}

#[test]
fn fragments_do_not_make_another_page() {
    assert!(same_page(
        "https://example.com/docs#intro",
        "https://example.com/docs"
    ));
    assert!(same_page("https://example.com", "https://example.com/#top"));
    assert!(!same_page(
        "https://example.com/docs?a=1",
        "https://example.com/docs?a=2"
    ));
    assert!(!same_page("https://example.com/a", "https://example.com/b"));
    assert!(same_page("not a url#x", "not a url"));
}

#[test]
fn history_guess_follows_loads_and_steps() {
    let mut g = NavGuess::default();
    assert_eq!(g.loaded("https://a.com/"), (false, false));
    assert_eq!(
        g.loaded("https://a.com/"),
        (false, false),
        "same page again"
    );
    assert_eq!(g.loaded("https://a.com/1"), (true, false));
    assert_eq!(g.loaded("https://a.com/2"), (true, false));
    g.step("back");
    assert_eq!(g.loaded("https://a.com/1"), (true, true));
    g.step("back");
    assert_eq!(g.loaded("https://a.com/"), (false, true));
    g.step("forward");
    assert_eq!(g.loaded("https://a.com/1"), (true, true));
    g.step("reload");
    assert_eq!(g.loaded("https://a.com/1"), (true, true));
    assert_eq!(
        g.loaded("https://b.com/"),
        (true, false),
        "a new load drops forward"
    );
    g.step("back");
    g.step("back");
    assert_eq!(
        g.loaded("https://a.com/1"),
        (true, true),
        "one step per load"
    );
}

#[test]
fn labels_are_safe_window_labels() {
    assert_eq!(page_label("tab-1").unwrap(), "page-tab-1");
    assert_eq!(page_label("a/b c").unwrap(), "page-a_b_c");
    assert!(page_label("").is_err());
}
