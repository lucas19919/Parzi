//! Changing the look the way an agent asks for it, and saying how it is now.

use serde::Deserialize;

use crate::error::{ParziError, Result};

use super::{apply_pack, list_pack_infos, list_packs, ColorTheme, Theme};

/// A change to the look, as an agent asks for it. Every field is optional;
/// what is left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ThemeChange {
    /// A theme pack by name, in any case: "journal", "Tokyo Night", or just "light".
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
    /// How much the wallpaper fades into the background colour: 0 to 100
    /// (percent), or "off".
    #[serde(default)]
    pub vignette: Option<String>,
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
            &self.vignette,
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
    let names = list_packs()?;
    let words = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let asked = words(want);
    let has = |w: &str| asked.iter().any(|a| a == w);
    // The whole name first, then a theme named in a longer ask ("Tokyo Night"), then just
    // "light" or "dark".
    let by_light = [("light", "newspaper"), ("dark", "midnight")];
    names
        .iter()
        .find(|n| words(n) == asked)
        .or_else(|| names.iter().find(|n| has(&n.to_lowercase())))
        .cloned()
        .or_else(|| {
            by_light
                .iter()
                .find(|(said, _)| has(said))
                .map(|(_, name)| (*name).to_string())
        })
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

/// A strength as a percent, 0 to 100: "40", "40%" or "off".
fn percent(what: &str, v: &str) -> Result<f64> {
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
            ParziError::Validation(format!("{what} `{v}` is a percent from 0 to 100, or off"))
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
            "wallpaper shown as a {}, vignette {:.0}%, dither {:.0}% at {}px",
            if t.background.fill == "full" {
                "full window"
            } else {
                "band"
            },
            t.background.vignette * 100.0,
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
    for (what, v) in [("vignette", &c.vignette), ("dither", &c.dither)] {
        if let Some(v) = given(v) {
            percent(what, &v)?;
        }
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
    for (what, value, slot) in [
        ("vignette", &c.vignette, &mut t.background.vignette),
        ("dither", &c.dither, &mut t.background.dither),
    ] {
        if let Some(v) = given(value) {
            let pct = percent(what, &v)?;
            *slot = pct / 100.0;
            said.push(if pct == 0.0 {
                format!("no {what}")
            } else {
                format!("{what} at {pct:.0}%")
            });
        }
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
