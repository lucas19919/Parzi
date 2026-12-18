use serde::{Deserialize, Serialize};

use crate::error::{ParziError, Result};
use crate::{atomic_write, paths};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Theme {
    #[serde(default)]
    pub font: FontTheme,
    #[serde(default)]
    pub colors: ColorTheme,
    #[serde(default)]
    pub background: BackgroundTheme,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontTheme {
    #[serde(default = "d_ui_font")]
    pub family: String,
    #[serde(default = "d_ui_size")]
    pub size: u32,
    #[serde(default = "d_mono_font")]
    pub mono: String,
    #[serde(default = "d_mono_size")]
    pub mono_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorTheme {
    #[serde(default = "c_sidebar")]
    pub sidebar: String,
    #[serde(default = "c_stage")]
    pub stage: String,
    #[serde(default = "c_accent")]
    pub accent: String,
    #[serde(default = "c_text")]
    pub text: String,
    #[serde(default = "c_text_dim")]
    pub text_dim: String,
    #[serde(default = "c_bar")]
    pub bar: String,
    #[serde(default = "c_border")]
    pub border: String,
    /// The main surface: the session card, the side pane, settings cards,
    /// the composer. Empty: worked out from text and background. Older
    /// themes call it `panel`.
    #[serde(default, alias = "panel")]
    pub card: String,
    /// What sits on a card: buttons, fields, menus, tooltips, pills.
    #[serde(default)]
    pub raised: String,
    /// Hairlines and outlines, and nothing else.
    #[serde(default)]
    pub outline: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundTheme {
    #[serde(default = "d_bg_image")]
    pub image: String,
    #[serde(default = "d_bg_height")]
    pub height: f64,
    #[serde(default = "d_bg_y")]
    pub y: f64,
    /// Where the wallpaper shows on Home: "band", a strip across the top,
    /// or "full", the whole window.
    #[serde(default = "d_bg_fill")]
    pub fill: String,
    /// How strong the dither over the wallpaper is, 0 (off) to 1.
    #[serde(default = "d_bg_dither")]
    pub dither: f64,
    /// How big each dither dot is, in pixels, 1 to 6.
    #[serde(default = "d_bg_dither_size")]
    pub dither_size: u32,
}

fn d_ui_font() -> String {
    "Inter".into()
}
fn d_ui_size() -> u32 {
    14
}
fn d_mono_font() -> String {
    "JetBrains Mono".into()
}
fn d_mono_size() -> u32 {
    13
}
fn c_sidebar() -> String {
    "#0F0F0F".into()
}
fn c_stage() -> String {
    "#161616".into()
}
fn c_accent() -> String {
    "#E8E8E8".into()
}
fn c_text() -> String {
    "#ECECEC".into()
}
fn c_text_dim() -> String {
    "#9B9B9B".into()
}
fn c_bar() -> String {
    "#1C1C1C".into()
}
fn c_border() -> String {
    "#2A2A2A".into()
}

const OLD_DEFAULTS: [[&str; 7]; 2] = [
    [
        "#07070B", "#0B0B10", "#E6E8EE", "#EDEDF2", "#9AA0AE", "#0E0E14", "#20232C",
    ],
    [
        "#0F1217", "#14181E", "#CBD5E1", "#E2E8F0", "#94A3B8", "#1A1F26", "#283039",
    ],
];

impl ColorTheme {
    fn is_old_default(&self) -> bool {
        let mine = [
            &self.sidebar,
            &self.stage,
            &self.accent,
            &self.text,
            &self.text_dim,
            &self.bar,
            &self.border,
        ];
        OLD_DEFAULTS
            .iter()
            .any(|old| mine.iter().zip(old).all(|(a, b)| a.eq_ignore_ascii_case(b)))
    }
}
fn d_bg_image() -> String {
    "".into()
}
fn d_bg_height() -> f64 {
    0.34
}
fn d_bg_y() -> f64 {
    0.5
}
fn d_bg_fill() -> String {
    "band".into()
}
fn d_bg_dither() -> f64 {
    0.25
}
fn d_bg_dither_size() -> u32 {
    1
}
/// The most the dither shows through at full strength.
const DITHER_MAX_OPACITY: f64 = 0.22;

impl Default for FontTheme {
    fn default() -> Self {
        Self {
            family: d_ui_font(),
            size: d_ui_size(),
            mono: d_mono_font(),
            mono_size: d_mono_size(),
        }
    }
}
impl Default for ColorTheme {
    fn default() -> Self {
        Self {
            sidebar: c_sidebar(),
            stage: c_stage(),
            accent: c_accent(),
            text: c_text(),
            text_dim: c_text_dim(),
            bar: c_bar(),
            border: c_border(),
            card: String::new(),
            raised: String::new(),
            outline: String::new(),
        }
    }
}
impl Default for BackgroundTheme {
    fn default() -> Self {
        Self {
            image: d_bg_image(),
            height: d_bg_height(),
            y: d_bg_y(),
            fill: d_bg_fill(),
            dither: d_bg_dither(),
            dither_size: d_bg_dither_size(),
        }
    }
}

/// How much of the text colour goes into a colour a theme leaves empty.
const CARD_MIX: u32 = 6;
const RAISED_MIX: u32 = 11;
const OUTLINE_MIX: u32 = 14;

impl Theme {
    pub fn load() -> Result<Self> {
        let path = paths::theme_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut theme: Theme = toml::from_str(&std::fs::read_to_string(&path)?)?;
        if theme.colors.is_old_default() {
            theme.colors = ColorTheme::default();
        }
        Ok(theme)
    }

    pub fn save(&self) -> Result<()> {
        let t = self.normalized();
        atomic_write(&paths::theme_path()?, toml::to_string(&t)?.as_bytes())
    }

    fn normalized(&self) -> Theme {
        let mut t = self.clone();
        for c in [
            &mut t.colors.card,
            &mut t.colors.raised,
            &mut t.colors.outline,
        ] {
            *c = c.trim().to_string();
        }
        t.background.height = t.background.height.clamp(0.2, 0.6);
        t.background.y = t.background.y.clamp(0.0, 1.0);
        if !matches!(t.background.fill.as_str(), "band" | "full") {
            t.background.fill = d_bg_fill();
        }
        t.background.dither = if t.background.dither.is_finite() {
            t.background.dither.clamp(0.0, 1.0)
        } else {
            d_bg_dither()
        };
        t.background.dither_size = t.background.dither_size.clamp(1, 6);
        t.font.size = t.font.size.clamp(10, 20);
        t.font.mono_size = t.font.mono_size.clamp(9, 18);
        t
    }

    pub fn to_css_vars(&self) -> String {
        let t = self.normalized();
        let c = &t.colors;
        // A colour left empty is worked out from text and background.
        let or_mix = |v: &str, text_share: u32| {
            if v.trim().is_empty() {
                format!("color-mix(in srgb, var(--text) {text_share}%, var(--bg))")
            } else {
                css_value(v)
            }
        };
        format!(
            ":root{{--font:{};--font-size:{}px;--mono:{};--mono-size:{}px;\
            --bg:{};--text:{};--accent:{};--card:{};--raised:{};--outline:{};\
            --bg-height:{}%;--bg-y:{}%;\
            --art-fill:{};--dither:{:.3};--dither-size:{}px;}}\n",
            css_font_list(&t.font.family),
            t.font.size,
            css_font_list(&t.font.mono),
            t.font.mono_size,
            css_value(&c.stage),
            css_value(&c.text),
            css_value(&c.accent),
            or_mix(&c.card, CARD_MIX),
            or_mix(&c.raised, RAISED_MIX),
            or_mix(&c.outline, OUTLINE_MIX),
            (t.background.height * 100.0).round(),
            (t.background.y * 100.0).round(),
            t.background.fill,
            t.background.dither * DITHER_MAX_OPACITY,
            t.background.dither_size,
        )
    }
}

fn css_value(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ';' | '{' | '}' | '\n'))
        .collect()
}

const GENERIC_FAMILIES: &[&str] = &[
    "system-ui",
    "sans-serif",
    "serif",
    "monospace",
    "ui-monospace",
    "ui-sans-serif",
    "ui-serif",
    "ui-rounded",
    "cursive",
    "fantasy",
    "inherit",
];

fn css_font_list(s: &str) -> String {
    let parts: Vec<String> = s
        .split(',')
        .map(|p| p.trim().trim_matches('"').trim_matches('\'').trim())
        .filter(|p| !p.is_empty())
        .map(|p| {
            if GENERIC_FAMILIES.contains(&p.to_ascii_lowercase().as_str()) {
                p.to_string()
            } else {
                format!("\"{}\"", p.replace(['"', '\\', ';', '{', '}'], ""))
            }
        })
        .collect();
    if parts.is_empty() {
        "inherit".into()
    } else {
        parts.join(", ")
    }
}

pub fn read_user_css() -> Result<String> {
    let p = paths::user_css_path()?;
    if p.exists() {
        Ok(std::fs::read_to_string(p)?)
    } else {
        Ok(String::new())
    }
}

fn builtin_rank(name: &str) -> Option<usize> {
    paths::BUILTIN_PACKS.iter().position(|(n, _)| *n == name)
}

pub fn themes_dir() -> Result<std::path::PathBuf> {
    Ok(paths::parzi_dir()?.join("themes"))
}

fn check_pack_name(name: &str) -> Result<()> {
    if name.trim().is_empty()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Err(ParziError::Config(
            "pack name: letters, numbers, _ and - only".into(),
        ));
    }
    Ok(())
}

fn list_packs() -> Result<Vec<String>> {
    let root = themes_dir()?;
    let mut out = vec![];
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            if e.path().is_dir() && e.path().join("theme.toml").exists() {
                out.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackInfo {
    pub name: String,
    pub builtin: bool,
    pub colors: ColorTheme,
    pub has_art: bool,
}

fn pack_art(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| {
                    let ext = n.rsplit('.').next().unwrap_or("").to_lowercase();
                    BG_EXTS.contains(&ext.as_str())
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

pub fn list_pack_infos() -> Result<Vec<PackInfo>> {
    let root = themes_dir()?;
    let mut out = vec![];
    for name in list_packs()? {
        let dir = root.join(&name);
        let Ok(raw) = std::fs::read_to_string(dir.join("theme.toml")) else {
            continue;
        };
        let Ok(theme) = toml::from_str::<Theme>(&raw) else {
            continue;
        };
        let has_art = !pack_art(&dir).is_empty() || !theme.background.image.is_empty();
        out.push(PackInfo {
            builtin: builtin_rank(&name).is_some(),
            name,
            colors: theme.colors,
            has_art,
        });
    }
    out.sort_by_key(|p| {
        let rank = builtin_rank(&p.name).unwrap_or(usize::MAX);
        (!p.builtin, rank, p.name.clone())
    });
    Ok(out)
}

#[must_use]
pub fn checked_background(abs: std::path::PathBuf) -> Option<std::path::PathBuf> {
    let bgs = paths::backgrounds_dir().ok()?;
    if abs
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
        || !abs.starts_with(&bgs)
    {
        return None;
    }
    std::fs::symlink_metadata(&abs)
        .is_ok_and(|m| m.is_file())
        .then_some(abs)
}

#[must_use]
pub fn background_file(image: &str) -> Option<std::path::PathBuf> {
    if image.trim().is_empty() {
        return None;
    }
    checked_background(paths::parzi_dir().ok()?.join(image))
}

fn same_content(a: &std::path::Path, b: &std::path::Path) -> bool {
    let same_len = std::fs::metadata(a)
        .ok()
        .zip(std::fs::metadata(b).ok())
        .is_some_and(|(x, y)| x.is_file() && x.len() == y.len());
    same_len
        && std::fs::read(a)
            .ok()
            .zip(std::fs::read(b).ok())
            .is_some_and(|(x, y)| x == y)
}

pub fn save_pack(name: &str) -> Result<()> {
    check_pack_name(name)?;
    if builtin_rank(name).is_some() {
        return Err(ParziError::Config(
            "built-in themes can't be overwritten; save under a new name".into(),
        ));
    }
    let dir = themes_dir()?.join(name);
    std::fs::create_dir_all(&dir)?;
    let theme = Theme::load()?;
    atomic_write(
        &dir.join("theme.toml"),
        toml::to_string(&theme.normalized())?.as_bytes(),
    )?;
    if let Some(bg_src) = background_file(&theme.background.image) {
        if let Some(fname) = bg_src.file_name() {
            std::fs::copy(&bg_src, dir.join(fname))?;
        }
    }
    let css_src = paths::user_css_path()?;
    if css_src.exists() {
        std::fs::copy(&css_src, dir.join("user.css"))?;
    }
    Ok(())
}

pub fn rename_pack(old: &str, new: &str) -> Result<()> {
    check_pack_name(old)?;
    check_pack_name(new)?;
    if builtin_rank(old).is_some() {
        return Err(ParziError::Config(
            "built-in themes can't be renamed".into(),
        ));
    }
    let root = themes_dir()?;
    let src = root.join(old);
    if !src.join("theme.toml").exists() {
        return Err(ParziError::Config(format!("no theme named {old}")));
    }
    let dest = root.join(new);
    if dest.exists() {
        return Err(ParziError::Config(format!(
            "a theme named {new} already exists"
        )));
    }
    std::fs::rename(&src, &dest).map_err(ParziError::Io)?;
    Ok(())
}

pub fn delete_pack(name: &str) -> Result<()> {
    check_pack_name(name)?;
    if builtin_rank(name).is_some() {
        return Err(ParziError::Config(
            "built-in themes can't be deleted".into(),
        ));
    }
    let dir = themes_dir()?.join(name);
    if !dir.join("theme.toml").exists() {
        return Err(ParziError::Config(format!("no theme named {name}")));
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

pub fn apply_pack(name: &str) -> Result<Theme> {
    check_pack_name(name)?;
    let dir = themes_dir()?.join(name);
    let raw = std::fs::read_to_string(dir.join("theme.toml"))?;
    let mut theme: Theme = toml::from_str(&raw)?;
    let current = Theme::load().unwrap_or_default();

    // Where the wallpaper sits belongs to the person, unless a pack says otherwise.
    let sets = toml::from_str::<toml::Value>(&raw)?;
    let sets = |key: &str| sets.get("background").and_then(|b| b.get(key)).is_some();
    if !sets("height") {
        theme.background.height = current.background.height;
    }
    if !sets("y") {
        theme.background.y = current.background.y;
    }
    if !sets("fill") {
        theme.background.fill = current.background.fill.clone();
    }
    if !sets("dither") {
        theme.background.dither = current.background.dither;
    }
    if !sets("dither_size") {
        theme.background.dither_size = current.background.dither_size;
    }

    let bgs = paths::backgrounds_dir()?;
    let mut art = vec![];
    for fname in pack_art(&dir) {
        let src = dir.join(&fname);
        if !is_bg_file(&src) {
            continue;
        }
        if same_content(&bgs.join(&fname), &src) {
            art.push(fname);
            continue;
        }
        let local = if fname.starts_with(&format!("{name}-")) {
            fname
        } else {
            format!("{name}-{fname}")
        };
        let dest = bgs.join(&local);
        let same = std::fs::metadata(&dest)
            .ok()
            .zip(std::fs::metadata(&src).ok())
            .is_some_and(|(d, s)| d.len() == s.len());
        if !same {
            std::fs::create_dir_all(&bgs)?;
            std::fs::copy(&src, &dest)?;
        }
        art.push(local);
    }
    let named_exists = background_file(&theme.background.image).is_some();
    if let Some(first) = art.first() {
        theme.background.image = format!("backgrounds/{first}");
    } else if !named_exists {
        theme.background.image = current.background.image.clone();
    }

    let css = dir.join("user.css");
    if css.exists() {
        std::fs::copy(&css, paths::user_css_path()?)?;
    }
    theme.save()?;
    Ok(theme)
}

/// A change to the look, as an agent asks for it. Every field is optional;
/// what is left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ThemeChange {
    /// A theme pack by name, in any case: "graphite", "Light".
    #[serde(default)]
    pub pack: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    /// A colour, or "auto" to work it out from text and background.
    #[serde(default, alias = "panel")]
    pub card: Option<String>,
    #[serde(default)]
    pub raised: Option<String>,
    #[serde(default)]
    pub outline: Option<String>,
    /// "band" or "full".
    #[serde(default)]
    pub wallpaper: Option<String>,
    /// Dither strength over the wallpaper: 0 to 100 (percent), or "off".
    #[serde(default)]
    pub dither: Option<String>,
    /// Dither dot size in pixels, 1 to 6.
    #[serde(default)]
    pub dither_size: Option<String>,
}

impl ThemeChange {
    fn is_empty(&self) -> bool {
        [
            &self.pack,
            &self.accent,
            &self.background,
            &self.text,
            &self.card,
            &self.raised,
            &self.outline,
            &self.wallpaper,
            &self.dither,
            &self.dither_size,
        ]
        .iter()
        .all(|v| v.as_deref().is_none_or(|s| s.trim().is_empty()))
    }
}

fn hex_colour(what: &str, raw: &str) -> Result<String> {
    let t = raw.trim();
    let ok = t.starts_with('#')
        && matches!(t.len(), 4 | 7)
        && t[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err(ParziError::Validation(format!(
            "{what} `{t}` is not a colour; give it as #rgb or #rrggbb"
        )));
    }
    Ok(t.to_ascii_uppercase())
}

fn pack_named(want: &str) -> Result<String> {
    let fold = |s: &str| s.trim().to_lowercase().replace(['-', '_'], " ");
    let names = list_packs()?;
    names
        .iter()
        .find(|n| fold(n) == fold(want))
        .cloned()
        .ok_or_else(|| {
            ParziError::Validation(format!(
                "there is no theme `{}`; the themes are {}",
                want.trim(),
                names.join(", ")
            ))
        })
}

/// A colour as the theme keeps it, or "auto" when it is worked out.
fn auto_or(v: &str) -> &str {
    if v.is_empty() {
        "auto"
    } else {
        v
    }
}

fn same_look(a: &ColorTheme, b: &ColorTheme) -> bool {
    a.stage.eq_ignore_ascii_case(&b.stage)
        && a.text.eq_ignore_ascii_case(&b.text)
        && a.card.eq_ignore_ascii_case(&b.card)
        && a.raised.eq_ignore_ascii_case(&b.raised)
        && a.outline.eq_ignore_ascii_case(&b.outline)
}

/// A dither strength as a percent, 0 to 100: "40", "40%" or "off".
fn dither_percent(v: &str) -> Result<f64> {
    let v = v.trim().to_lowercase();
    if matches!(v.as_str(), "off" | "none" | "no") {
        return Ok(0.0);
    }
    v.trim_end_matches('%')
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
        .ok_or_else(|| {
            ParziError::Validation(format!("dither `{v}` is a percent from 0 to 100, or off"))
        })
}

/// A dither dot size in pixels, 1 to 6: "2" or "2px".
fn dither_px(v: &str) -> Result<u32> {
    let v = v.trim().to_lowercase();
    v.trim_end_matches("px")
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=6).contains(n))
        .ok_or_else(|| ParziError::Validation(format!("dither_size `{v}` is 1 to 6 pixels")))
}

/// The look as it is now, in a line or two: the theme and the wallpaper.
pub fn describe() -> Result<String> {
    let t = Theme::load().unwrap_or_default().normalized();
    let packs = list_pack_infos()?;
    let current = packs.iter().find(|p| same_look(&p.colors, &t.colors));
    let names: Vec<String> = packs
        .iter()
        .map(|p| {
            if current.is_some_and(|c| c.name == p.name) {
                format!("{} (current)", p.name)
            } else {
                p.name.clone()
            }
        })
        .collect();
    let wall = if t.background.image.is_empty() {
        "no wallpaper".to_string()
    } else {
        format!(
            "wallpaper shown as a {}, dither {:.0}% at {}px",
            if t.background.fill == "full" {
                "full window"
            } else {
                "band"
            },
            t.background.dither * 100.0,
            t.background.dither_size
        )
    };
    Ok(format!(
        "Themes: {}. Colours: background {}, card {}, raised {}, outline {}, text {}, accent {}. {wall}.",
        names.join(", "),
        t.colors.stage,
        auto_or(&t.colors.card),
        auto_or(&t.colors.raised),
        auto_or(&t.colors.outline),
        t.colors.text,
        t.colors.accent,
    ))
}

/// Applies `c` and says what changed. With nothing asked, says how the look
/// is now and which themes there are.
pub fn change(c: &ThemeChange) -> Result<String> {
    if c.is_empty() {
        return describe();
    }
    // Everything is checked before anything changes.
    let given = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    for (what, v) in [
        ("accent", &c.accent),
        ("background", &c.background),
        ("text", &c.text),
    ] {
        if let Some(v) = given(v) {
            hex_colour(what, &v)?;
        }
    }
    for (what, v) in [
        ("card", &c.card),
        ("raised", &c.raised),
        ("outline", &c.outline),
    ] {
        if let Some(v) = given(v).filter(|v| !v.eq_ignore_ascii_case("auto")) {
            hex_colour(what, &v)?;
        }
    }
    if let Some(v) = given(&c.wallpaper) {
        if !matches!(
            v.to_lowercase().as_str(),
            "band" | "full" | "full window" | "fullscreen" | "full screen"
        ) {
            return Err(ParziError::Validation(format!(
                "wallpaper `{v}` is band or full"
            )));
        }
    }
    if let Some(v) = given(&c.dither) {
        dither_percent(&v)?;
    }
    if let Some(v) = given(&c.dither_size) {
        dither_px(&v)?;
    }
    if let Some(p) = given(&c.pack) {
        pack_named(&p)?;
    }
    let mut said = vec![];
    if let Some(want) = c.pack.as_deref().filter(|p| !p.trim().is_empty()) {
        let name = pack_named(want)?;
        apply_pack(&name)?;
        said.push(format!("the {name} theme"));
    }
    let mut t = Theme::load().unwrap_or_default();
    for (what, value, slot) in [
        ("accent", &c.accent, &mut t.colors.accent),
        ("background", &c.background, &mut t.colors.stage),
        ("text", &c.text, &mut t.colors.text),
    ] {
        if let Some(v) = value.as_deref().filter(|v| !v.trim().is_empty()) {
            *slot = hex_colour(what, v)?;
            said.push(format!("{what} {slot}"));
        }
    }
    for (what, value, slot) in [
        ("card", &c.card, &mut t.colors.card),
        ("raised", &c.raised, &mut t.colors.raised),
        ("outline", &c.outline, &mut t.colors.outline),
    ] {
        if let Some(v) = value.as_deref().filter(|v| !v.trim().is_empty()) {
            *slot = if v.trim().eq_ignore_ascii_case("auto") {
                String::new()
            } else {
                hex_colour(what, v)?
            };
            said.push(if slot.is_empty() {
                format!("{what} worked out from text and background")
            } else {
                format!("{what} {slot}")
            });
        }
    }
    if let Some(v) = c.wallpaper.as_deref().filter(|v| !v.trim().is_empty()) {
        let v = v.trim().to_lowercase();
        t.background.fill = match v.as_str() {
            "band" => "band".into(),
            "full" | "full window" | "fullscreen" | "full screen" => "full".into(),
            _ => {
                return Err(ParziError::Validation(format!(
                    "wallpaper `{v}` is band or full"
                )))
            }
        };
        said.push(format!(
            "the wallpaper as a {}",
            if t.background.fill == "full" {
                "full window"
            } else {
                "band"
            }
        ));
    }
    if let Some(v) = given(&c.dither) {
        let pct = dither_percent(&v)?;
        t.background.dither = pct / 100.0;
        said.push(if pct == 0.0 {
            "no dither".to_string()
        } else {
            format!("dither at {pct:.0}%")
        });
    }
    if let Some(v) = given(&c.dither_size) {
        t.background.dither_size = dither_px(&v)?;
        said.push(format!("{}px dither dots", t.background.dither_size));
    }
    t.save()?;
    let mut out = format!("Parzi now has {}.", said.join(", "));
    // Only the fill waits for a picture.
    if !t.background.image.is_empty() || c.wallpaper.is_none() {
        return Ok(out);
    }
    out.push_str(
        " There is no wallpaper yet, so that shows once one is set in Settings, Appearance.",
    );
    Ok(out)
}

const BG_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp"];
const BG_MAX_BYTES: u64 = 20 * 1024 * 1024;

fn is_bg_file(p: &std::path::Path) -> bool {
    let ext = p
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !BG_EXTS.contains(&ext.as_str()) {
        return false;
    }
    match std::fs::symlink_metadata(p) {
        Ok(m) => m.is_file() && m.len() <= BG_MAX_BYTES,
        Err(_) => false,
    }
}

fn check_bg_name(name: &str) -> Result<()> {
    let p = std::path::Path::new(name);
    let mut parts = p.components();
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(n)), None) if n == p.as_os_str()
    );
    let ext = p
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !plain || name.contains([':', '/', '\\']) || !BG_EXTS.contains(&ext.as_str()) {
        return Err(ParziError::Config("bad background name".into()));
    }
    Ok(())
}

pub fn delete_background(name: &str) -> Result<Theme> {
    check_bg_name(name)?;
    let p = paths::backgrounds_dir()?.join(name);
    if p.exists() {
        std::fs::remove_file(&p).map_err(ParziError::Io)?;
    }
    let mut theme = Theme::load()?;
    if theme.background.image == format!("backgrounds/{name}") {
        theme.background.image = String::new();
        theme.save()?;
    }
    Ok(theme)
}

pub fn list_backgrounds() -> Result<Vec<String>> {
    let root = paths::backgrounds_dir()?;
    let mut out = vec![];
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            if is_bg_file(&e.path()) {
                out.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn set_background(name: &str) -> Result<Theme> {
    if !name.is_empty() {
        check_bg_name(name)?;
        let p = paths::backgrounds_dir()?.join(name);
        if !is_bg_file(&p) {
            return Err(ParziError::Config(format!("background not found: {name}")));
        }
        crate::wallpaper::check_source(&p)?;
    }
    let mut theme = Theme::load()?;
    theme.background.image = if name.is_empty() {
        String::new()
    } else {
        format!("backgrounds/{name}")
    };
    theme.save()?;
    Ok(theme)
}

pub fn import_background(name: &str, bytes: &[u8]) -> Result<String> {
    let path = std::path::Path::new(name);
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    let stem: String = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    let stem = if stem.is_empty() {
        "wallpaper".to_string()
    } else {
        stem
    };

    let (w, h) = crate::wallpaper::bytes_size(bytes)?;
    let too_big = w.max(h) > crate::wallpaper::MAX_SOURCE_EDGE || bytes.len() as u64 > BG_MAX_BYTES;
    let (data, ext) = if too_big || !BG_EXTS.contains(&ext.as_str()) {
        (
            crate::wallpaper::shrink_for_import(bytes)?,
            "jpg".to_string(),
        )
    } else {
        (bytes.to_vec(), ext)
    };
    if data.len() as u64 > BG_MAX_BYTES {
        return Err(ParziError::Config(
            "that picture is still over 20 MB after shrinking".into(),
        ));
    }

    let dir = paths::backgrounds_dir()?;
    std::fs::create_dir_all(&dir)?;
    let mut file = format!("{stem}.{ext}");
    for n in 2.. {
        if !dir.join(&file).exists() {
            break;
        }
        file = format!("{stem}-{n}.{ext}");
    }
    std::fs::write(dir.join(&file), data)?;
    Ok(file)
}

#[cfg(test)]
mod css_tests {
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
}

#[cfg(test)]
mod background_name_tests {
    use super::check_bg_name;

    #[test]
    fn only_one_plain_image_name_is_a_background() {
        for ok in ["pic.png", "Dusk-2.JPG", "a b.webp", "x.jpeg"] {
            assert!(check_bg_name(ok).is_ok(), "{ok:?}");
        }
        for bad in [
            "",
            " ",
            "C:x",
            "C:x.png",
            "C:\\x.png",
            "/abs.png",
            "../x.png",
            "..",
            "a/b.png",
            "a\\b.png",
            "notes.txt",
            "noext",
            ".",
            "x.png/",
        ] {
            assert!(check_bg_name(bad).is_err(), "{bad:?}");
        }
    }
}

#[cfg(test)]
mod default_migration_tests {
    use super::Theme;
    #[test]
    fn the_untouched_old_default_moves_to_slate_and_a_chosen_look_stays() {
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
}
