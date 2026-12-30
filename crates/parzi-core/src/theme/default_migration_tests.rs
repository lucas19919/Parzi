use super::Theme;
#[test]
fn an_untouched_old_default_moves_and_a_chosen_look_stays() {
    let mut old = super::ColorTheme::default();
    for (field, hex) in [
        (&mut old.sidebar, "#07070b"),
        (&mut old.stage, "#0B0B10"),
        (&mut old.accent, "#E6E8EE"),
        (&mut old.text, "#EDEDF2"),
        (&mut old.text_dim, "#9AA0AE"),
        (&mut old.bar, "#0E0E14"),
        (&mut old.border, "#20232C"),
    ] {
        *field = hex.to_string();
    }
    assert!(old.is_old_default());
    old.accent = "#7AA2F7".into();
    assert!(!old.is_old_default(), "a changed accent is a choice");
    assert!(!super::ColorTheme::default().is_old_default());
    let slate = super::ColorTheme {
        sidebar: "#0F1217".into(),
        stage: "#14181E".into(),
        accent: "#CBD5E1".into(),
        text: "#E2E8F0".into(),
        text_dim: "#94A3B8".into(),
        bar: "#1A1F26".into(),
        border: "#283039".into(),
        card: String::new(),
        raised: String::new(),
        outline: String::new(),
    };
    assert!(slate.is_old_default());
    assert_eq!(slate.moved_to(), Some(crate::paths::DEFAULT_PACK));
}

#[test]
fn the_wallpaper_fill_is_kept_and_checked() {
    let mut t = Theme::default();
    t.background.fill = "full".into();
    assert!(t.to_css_vars().contains("--art-fill:full;"));
    t.background.fill = "everywhere".into();
    assert!(
        t.to_css_vars().contains("--art-fill:band;"),
        "unknown values fall back"
    );
    let old: Theme = toml::from_str("[background]\nimage = \"a.jpg\"\n").unwrap();
    assert_eq!(old.background.fill, "band");
    // Themes saved while cards had a look of their own still load.
    let older: Theme =
        toml::from_str("[background]\nfill = \"full\"\ncards = \"glass\"\n").unwrap();
    assert_eq!(older.background.fill, "full");
}
