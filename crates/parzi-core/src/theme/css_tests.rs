use super::*;

#[test]
fn fonts_are_quoted_and_generics_stay_bare() {
    assert_eq!(
        css_font_list("JetBrains Mono, monospace"),
        "\"JetBrains Mono\", monospace"
    );
    assert_eq!(css_font_list("  \"Inter\" "), "\"Inter\"");
    assert_eq!(css_font_list(""), "inherit");
    assert_eq!(css_font_list("Bad;Name{}"), "\"BadName\"");
}

#[test]
fn css_vars_carry_only_what_the_ui_reads() {
    let css = Theme::default().to_css_vars();
    assert!(css.contains("--font:\"Inter\""));
    assert!(css.contains("--accent:#E8E8E8"));
    assert!(css.contains("--card:color-mix(in srgb, var(--text) 6%, var(--bg));"));
    assert!(css.contains("--raised:color-mix(in srgb, var(--text) 11%, var(--bg));"));
    assert!(css.contains("--outline:color-mix(in srgb, var(--text) 14%, var(--bg));"));
    assert!(
        !css.contains("--panel:"),
        "the UI derives --panel from --card"
    );
    assert!(css.contains("--bg-height:34%;"));
    assert!(css.contains("--bg-y:50%;"));
    assert!(css.contains("--art-fill:band;--dither:"));
    assert!(!css.contains("--muted:"));
    assert!(!css.contains("--bg-dim:"));
    assert!(!css.contains("--glass"));
    assert!(!css.contains("--parzi-"));
}

fn channel(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim().trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).unwrap();
    (
        ((n >> 16) & 0xff) as f64,
        ((n >> 8) & 0xff) as f64,
        (n & 0xff) as f64,
    )
}

fn mix(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    (
        b.0 + (a.0 - b.0) * t,
        b.1 + (a.1 - b.1) * t,
        b.2 + (a.2 - b.2) * t,
    )
}

fn lin(c: f64) -> f64 {
    let s = c / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn contrast(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let lum = |c: (f64, f64, f64)| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
    let (x, y) = (lum(a), lum(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn derived_muted_clears_body_text_on_the_default_theme() {
    let text = channel("#ECECEC");
    let bg = channel("#161616");
    let muted = mix(text, bg, 0.78);
    let panel = mix(text, bg, 0.06);
    assert!(contrast(muted, bg) >= 4.5, "{}", contrast(muted, bg));
    assert!(contrast(muted, panel) >= 4.5, "{}", contrast(muted, panel));
}

#[test]
fn chosen_colours_are_emitted_trimmed_and_old_panels_are_cards() {
    let mut t = Theme::default();
    t.colors.card = " #1C1C1E ".into();
    t.colors.raised = "#26262A".into();
    t.colors.outline = "#303036".into();
    let css = t.to_css_vars();
    assert!(css.contains("--card:#1C1C1E;"), "{css}");
    assert!(css.contains("--raised:#26262A;--outline:#303036;"), "{css}");
    let older: Theme = toml::from_str(
        "[colors]
panel = \"#202020\"
",
    )
    .unwrap();
    assert_eq!(older.colors.card, "#202020", "a theme's panel is its card");
    let old: Theme =
        toml::from_str("[background]\nimage = \"backgrounds/a.png\"\ndim = 0.5\n").unwrap();
    assert_eq!(old.background.image, "backgrounds/a.png");
    assert!(old.colors.card.is_empty());
    let low: Theme = toml::from_str("[background]\nimage = \"\"\ny = 2.0\n").unwrap();
    assert!(low.to_css_vars().contains("--bg-y:100%;"));
    let tall: Theme = toml::from_str("[background]\nimage = \"\"\nheight = 1.0\n").unwrap();
    assert!(tall.to_css_vars().contains("--bg-height:60%;"));
}
