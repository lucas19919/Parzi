use serde::{Deserialize, Serialize};

use crate::error::{ParziError, Result};
use crate::{atomic_write, paths};

mod look;

pub use look::{change, describe, ThemeChange};

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// The main surface: the session card, the side pane, settings cards, the composer. Empty:
    /// worked out from text and background. Older themes call it `panel`.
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
    /// How much the wallpaper fades into the background colour, evenly and
    /// toward its edges, 0 (off) to 1.
    #[serde(default = "d_bg_vignette")]
    pub vignette: f64,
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
    "#1F1D1B".into()
}
fn c_stage() -> String {
    "#1F1D1B".into()
}
fn c_accent() -> String {
    "#9FB4C7".into()
}
fn c_text() -> String {
    "#E8E3D9".into()
}
fn c_text_dim() -> String {
    "#BCB8AF".into()
}
fn c_bar() -> String {
    "#282624".into()
}
fn c_border() -> String {
    "#3F3C38".into()
}

const OLD_DEFAULTS: [[&str; 7]; 2] = [
    [
        "#07070B", "#0B0B10", "#E6E8EE", "#EDEDF2", "#9AA0AE", "#0E0E14", "#20232C",
    ],
    [
        "#0F1217", "#14181E", "#CBD5E1", "#E2E8F0", "#94A3B8", "#1A1F26", "#283039",
    ],
];

/// Themes that are gone and what someone still on one gets: background, card, raised, outline,
/// text, accent.
const MOVED: [([&str; 6], &str); 3] = [
    (
        [
            "#F3EEE6", "#FBF8F3", "#FFFFFF", "#DDD3C5", "#3A342C", "#4A4238",
        ],
        "newspaper",
    ),
    (
        [
            "#161616", "#1E1E1E", "#252525", "#333333", "#ECECEC", "#E8E8E8",
        ],
        "midnight",
    ),
    (["#161616", "", "", "", "#ECECEC", "#E8E8E8"], "midnight"),
];

impl ColorTheme {
    fn moved_to(&self) -> Option<&'static str> {
        if self.is_old_default() {
            return Some(paths::DEFAULT_PACK);
        }
        let mine = [
            &self.stage,
            &self.card,
            &self.raised,
            &self.outline,
            &self.text,
            &self.accent,
        ];
        MOVED
            .iter()
            .find(|(old, _)| mine.iter().zip(old).all(|(a, b)| a.eq_ignore_ascii_case(b)))
            .map(|(_, new)| *new)
    }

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
fn d_bg_vignette() -> f64 {
    0.25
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
            vignette: d_bg_vignette(),
            dither: d_bg_dither(),
            dither_size: d_bg_dither_size(),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        builtin(paths::DEFAULT_PACK).unwrap_or_else(|_| Self {
            font: FontTheme::default(),
            colors: ColorTheme::default(),
            background: BackgroundTheme::default(),
        })
    }
}

impl Theme {
    pub fn load() -> Result<Self> {
        let path = paths::theme_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut theme: Theme = toml::from_str(&std::fs::read_to_string(&path)?)?;
        if let Some(new) = theme.colors.moved_to() {
            theme.colors = builtin(new)?.colors;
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
        let share = |v: f64, default: f64| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                default
            }
        };
        t.background.vignette = share(t.background.vignette, d_bg_vignette());
        t.background.dither = share(t.background.dither, d_bg_dither());
        t.background.dither_size = t.background.dither_size.clamp(1, 6);
        t.font.size = t.font.size.clamp(10, 20);
        t.font.mono_size = t.font.mono_size.clamp(9, 18);
        t
    }

    pub fn to_css_vars(&self) -> String {
        let t = self.normalized();
        let c = &t.colors;
        // A colour left empty is worked out by the window (theme.css), which
        // knows whether the theme is light or dark.
        let or_auto = |v: &str, name: &str| {
            if v.trim().is_empty() {
                format!("var(--auto-{name})")
            } else {
                css_value(v)
            }
        };
        format!(
            ":root{{--font:{};--font-size:{}px;--mono:{};--mono-size:{}px;\
            --bg:{};--text:{};--accent:{};--card:{};--raised:{};--outline:{};\
            --bg-height:{}%;--bg-y:{}%;\
            --art-fill:{};--vignette:{:.2};--dither:{:.3};--dither-size:{}px;}}\n",
            css_font_list(&t.font.family),
            t.font.size,
            css_font_list(&t.font.mono),
            t.font.mono_size,
            css_value(&c.stage),
            css_value(&c.text),
            css_value(&c.accent),
            or_auto(&c.card, "card"),
            or_auto(&c.raised, "raised"),
            or_auto(&c.outline, "outline"),
            (t.background.height * 100.0).round(),
            (t.background.y * 100.0).round(),
            t.background.fill,
            t.background.vignette,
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

fn builtin(name: &str) -> Result<Theme> {
    let raw = paths::BUILTIN_PACKS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, toml)| *toml);
    Ok(toml::from_str(raw)?)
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
    if !sets("vignette") {
        theme.background.vignette = current.background.vignette;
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
mod css_tests;

#[cfg(test)]
mod background_name_tests;

#[cfg(test)]
mod default_migration_tests;
