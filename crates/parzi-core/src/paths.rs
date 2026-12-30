use std::path::PathBuf;

use crate::error::{ParziError, Result};

pub fn parzi_dir() -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("PARZI_HOME") {
        if !home.is_empty() {
            return Ok(PathBuf::from(home));
        }
    }
    dirs::home_dir()
        .map(|h| h.join(".parzi"))
        .ok_or_else(|| ParziError::Config("cannot locate home directory".into()))
}

#[must_use]
pub fn is_network_path(raw: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let t = raw.trim_start();
    let mut chars = t.chars();
    let sep = |c: Option<char>| matches!(c, Some('\\' | '/'));
    (sep(chars.next()) && sep(chars.next())) || t.starts_with("\\??\\")
}

#[cfg(all(test, windows))]
mod network_tests {
    #[test]
    fn shares_and_device_paths_are_network_paths() {
        for p in [
            r"\\host\s\a.png",
            "//host/s",
            r"\\?\C:\x",
            r"\\.\pipe\x",
            r"\??\C:\x",
            r"\/host",
        ] {
            assert!(super::is_network_path(p), "{p}");
        }
        for p in [r"C:\Users\a.png", "notes/a.md", r"\single", ""] {
            assert!(!super::is_network_path(p), "{p}");
        }
    }
}

const FOLDS_CASE: bool = cfg!(any(windows, target_os = "macos"));

#[must_use]
pub fn path_key(raw: &str) -> String {
    let s = raw.replace('\\', "/");
    let s = s
        .strip_prefix("//?/UNC/")
        .map(|r| format!("//{r}"))
        .or_else(|| s.strip_prefix("//?/").map(str::to_string))
        .unwrap_or(s);
    let s = s.trim_start_matches("./").trim_end_matches('/');
    if FOLDS_CASE {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

#[must_use]
pub fn same_path(a: &str, b: &str) -> bool {
    path_key(a) == path_key(b)
}

#[must_use]
pub fn strip_prefix_fold<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let mut rest = s.char_indices();
    for want in prefix.chars() {
        let (_, got) = rest.next()?;
        let same = want == got || (FOLDS_CASE && want.to_lowercase().eq(got.to_lowercase()));
        if !same {
            return None;
        }
    }
    Some(rest.next().map_or("", |(i, _)| &s[i..]))
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn paths_compare_by_one_spelling() {
        assert!(same_path("./src\\a.rs", "src/a.rs"));
        assert!(same_path("src/", "src"));
        assert_eq!(path_key(r"\\?\C:\x\"), path_key("C:/x"));
        assert_eq!(path_key(r"\\?\UNC\host\s"), "//host/s");
        assert_eq!(same_path("SRC/A.rs", "src/a.rs"), FOLDS_CASE);
        assert_eq!(strip_prefix_fold("src/a.rs", "src"), Some("/a.rs"));
        assert_eq!(strip_prefix_fold("src", "src"), Some(""));
        assert_eq!(strip_prefix_fold("sr", "src"), None);
        assert_eq!(strip_prefix_fold("SRC/x", "src").is_some(), FOLDS_CASE);
    }
}

pub fn config_path() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("config.toml"))
}

pub(crate) fn theme_path() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("theme.toml"))
}

pub(crate) fn user_css_path() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("user.css"))
}

pub fn scratch_dir(session_id: &str) -> Result<PathBuf> {
    Ok(parzi_dir()?.join("scratch").join(session_id))
}

/// A folder in the system temp folder for this test run, named `parzi-test-{name}-{pid}`; tests
/// running at once share it.
#[doc(hidden)]
#[must_use]
pub fn test_home(name: &str) -> PathBuf {
    let tmp = std::env::temp_dir();
    let prefix = format!("parzi-test-{name}-");
    let stale = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    for entry in std::fs::read_dir(&tmp).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < stale);
        if old && entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let dir = tmp.join(format!("{prefix}{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn sessions_dir() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("sessions"))
}

pub fn backgrounds_dir() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("backgrounds"))
}

pub fn cache_dir() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("cache"))
}

pub fn brain_dir() -> Result<PathBuf> {
    Ok(parzi_dir()?.join("brain"))
}

pub fn ensure_dirs() -> Result<PathBuf> {
    let root = parzi_dir()?;
    for sub in [
        "sessions",
        "backgrounds",
        "logs",
        "themes",
        "attachments",
        "cache",
    ] {
        std::fs::create_dir_all(root.join(sub))?;
    }
    seed_builtin_packs(&root)?;
    Ok(root)
}

/// A built-in theme, written as its theme.toml.
macro_rules! pack {
    ($name:literal, $bg:literal, $card:literal, $raised:literal, $outline:literal, $accent:literal, $text:literal, $dim:literal) => {
        (
            $name,
            concat!(
                "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n[colors]\nsidebar = \"", $bg,
                "\"\nstage = \"", $bg,
                "\"\ncard = \"", $card,
                "\"\nraised = \"", $raised,
                "\"\noutline = \"", $outline,
                "\"\naccent = \"", $accent,
                "\"\ntext = \"", $text,
                "\"\ntext_dim = \"", $dim,
                "\"\nbar = \"", $card,
                "\"\nborder = \"", $outline,
                "\"\n\n[background]\nimage = \"\"\n"
            ),
        )
    };
}

/// Background, card, raised, outline, accent, text, quiet text. Newspaper is the light one.
#[rustfmt::skip]
pub(crate) const BUILTIN_PACKS: &[(&str, &str)] = &[
    pack!("journal", "#1F1D1B", "#282624", "#322F2C", "#3F3C38", "#DF7F5F", "#E8E3D9", "#BCB8AF"),
    pack!("tokyo", "#1A1B26", "#1F2335", "#24283B", "#3B4261", "#7AA2F7", "#C0CAF5", "#9AA5CE"),
    pack!("midnight", "#000000", "#0E0E0E", "#161616", "#262626", "#E8E8E8", "#F2F2F2", "#A8A8A8"),
    pack!("newspaper", "#E0DEDA", "#EAE9E6", "#F5F4F2", "#CDCBC6", "#3F5873", "#2F2E2B", "#55534E"),
];

/// How Parzi looks until someone picks a theme.
pub(crate) const DEFAULT_PACK: &str = "journal";

fn seed_builtin_packs(root: &std::path::Path) -> Result<()> {
    retire_legacy_packs(root);
    for (name, toml) in BUILTIN_PACKS {
        let dir = root.join("themes").join(name);
        let marker = dir.join("theme.toml");
        if marker.exists() {
            continue;
        }
        std::fs::create_dir_all(&dir)?;
        std::fs::write(marker, toml)?;
    }
    refresh_builtin_defaults(root);
    Ok(())
}

#[rustfmt::skip]
const OLD_SEEDS: &[(&str, &str)] = &[
    // Journal while its accent was ink blue.
    pack!("journal", "#1F1D1B", "#282624", "#322F2C", "#3F3C38", "#9FB4C7", "#E8E3D9", "#BCB8AF"),
    // The last of the themes that were light or dark only.
    (
        "dark",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n[colors]\nsidebar = \"#000000\"\nstage = \"#000000\"\ncard = \"#0E0E0E\"\nraised = \"#161616\"\noutline = \"#262626\"\naccent = \"#E8E8E8\"\ntext = \"#F2F2F2\"\ntext_dim = \"#8A8A8A\"\nbar = \"#0A0A0A\"\nborder = \"#1F1F1F\"\n\n[background]\nimage = \"\"\n",
    ),
    (
        "graphite",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n[colors]\nsidebar = \"#0F0F0F\"\nstage = \"#161616\"\ncard = \"#1E1E1E\"\nraised = \"#252525\"\noutline = \"#333333\"\naccent = \"#E8E8E8\"\ntext = \"#ECECEC\"\ntext_dim = \"#9B9B9B\"\nbar = \"#1C1C1C\"\nborder = \"#2A2A2A\"\n\n[background]\nimage = \"\"\n",
    ),
    (
        "tokyo-night",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n[colors]\nsidebar = \"#16161E\"\nstage = \"#1A1B26\"\ncard = \"#1F2335\"\nraised = \"#24283B\"\noutline = \"#3B4261\"\naccent = \"#7AA2F7\"\ntext = \"#C0CAF5\"\ntext_dim = \"#9AA5CE\"\nbar = \"#16161E\"\nborder = \"#3B4261\"\n\n[background]\nimage = \"\"\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n[colors]\nsidebar = \"#F3EEE6\"\nstage = \"#F3EEE6\"\ncard = \"#FBF8F3\"\nraised = \"#FFFFFF\"\noutline = \"#DDD3C5\"\naccent = \"#4A4238\"\ntext = \"#3A342C\"\ntext_dim = \"#70685E\"\nbar = \"#FBF8F3\"\nborder = \"#DDD3C5\"\n\n[background]\nimage = \"\"\n",
    ),
    // The built-in packs before the six colours (background, card, raised,
    // outline, text, accent).
    (
        "dark",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#000000\"\nstage = \"#000000\"\naccent = \"#E8E8E8\"\ntext = \"#F2F2F2\"\n\
text_dim = \"#8A8A8A\"\nbar = \"#0A0A0A\"\nborder = \"#1F1F1F\"\n\n\
[background]\nimage = \"\"\n",
    ),
    (
        "graphite",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#0F0F0F\"\nstage = \"#161616\"\naccent = \"#E8E8E8\"\ntext = \"#ECECEC\"\n\
text_dim = \"#9B9B9B\"\nbar = \"#1C1C1C\"\nborder = \"#2A2A2A\"\n\n\
[background]\nimage = \"\"\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#F6F0E6\"\nstage = \"#F6F0E6\"\naccent = \"#4A4238\"\ntext = \"#4A4238\"\n\
text_dim = \"#70685E\"\nbar = \"#FBF7F1\"\nborder = \"#E6DCCE\"\npanel = \"#FBF7F1\"\n\n\
[background]\nimage = \"\"\n",
    ),
    (
        "tokyo-night",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#16161E\"\nstage = \"#1A1B26\"\naccent = \"#7AA2F7\"\ntext = \"#C0CAF5\"\n\
text_dim = \"#9AA5CE\"\nbar = \"#16161E\"\nborder = \"#3B4261\"\n\n\
[background]\nimage = \"\"\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#F2F3F5\"\nstage = \"#FFFFFF\"\naccent = \"#4F5EE0\"\ntext = \"#1A1D24\"\n\
text_dim = \"#5B6472\"\nbar = \"#E9EBEF\"\nborder = \"#D5D9E0\"\n\n\
[background]\nimage = \"\"\ndim = 0.50\nvignette = 0.35\nblur = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#F2F3F5\"\nstage = \"#FFFFFF\"\naccent = \"#4F5EE0\"\ntext = \"#1A1D24\"\n\
text_dim = \"#5B6472\"\nbar = \"#E9EBEF\"\nborder = \"#D5D9E0\"\n\n\
[background]\nimage = \"\"\ndim = 0.40\nvignette = 0.12\nblur = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#E9EBEF\"\nstage = \"#FFFFFF\"\naccent = \"#2A2E35\"\ntext = \"#16181D\"\n\
text_dim = \"#4B5563\"\nbar = \"#E2E5EA\"\nborder = \"#C9CFD8\"\n\n\
[background]\nimage = \"\"\ndim = 0.40\nvignette = 0.12\nblur = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#FAFAFA\"\nstage = \"#FFFFFF\"\naccent = \"#000000\"\ntext = \"#171717\"\n\
text_dim = \"#666666\"\nbar = \"#FAFAFA\"\nborder = \"#EAEAEA\"\n\n\
[background]\nimage = \"\"\ndim = 0.40\nvignette = 0.12\nblur = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#FAFAFA\"\nstage = \"#FFFFFF\"\naccent = \"#000000\"\ntext = \"#171717\"\n\
text_dim = \"#666666\"\nbar = \"#FAFAFA\"\nborder = \"#EAEAEA\"\n\n\
[background]\nimage = \"\"\ndim = 0.40\nvignette = 0.08\nblur = 0.0\ngrain = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#F4F4F5\"\nstage = \"#F4F4F5\"\naccent = \"#18181B\"\ntext = \"#18181B\"\n\
text_dim = \"#71717A\"\nbar = \"#FFFFFF\"\nborder = \"#E4E4E7\"\npanel = \"#FFFFFF\"\n\n\
[background]\nimage = \"\"\ndim = 0.16\nvignette = 0.04\nblur = 0.0\ngrain = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#FFFFFF\"\nstage = \"#FFFFFF\"\naccent = \"#18181B\"\ntext = \"#18181B\"\n\
text_dim = \"#71717A\"\nbar = \"#FFFFFF\"\nborder = \"#ECECEE\"\npanel = \"#FFFFFF\"\n\n\
[background]\nimage = \"\"\ndim = 0.06\nvignette = 0.02\nblur = 0.0\ngrain = 0.0\n",
    ),
    (
        "light",
        "[font]\nfamily = \"Inter\"\nsize = 14\nmono = \"JetBrains Mono\"\nmono_size = 13\n\n\
[colors]\nsidebar = \"#F6F0E6\"\nstage = \"#F6F0E6\"\naccent = \"#6B6156\"\ntext = \"#6B6156\"\n\
text_dim = \"#9A8C7A\"\nbar = \"#FBF7F1\"\nborder = \"#E6DCCE\"\npanel = \"#FBF7F1\"\n\n\
[background]\nimage = \"\"\n",
    ),
];

const GLASS_TAIL: &str = "\n[glass]\nopacity = 0.85\nradius = 12\nblur_px = 20\nshadow = true\n";

fn refresh_builtin_defaults(root: &std::path::Path) {
    for (name, old) in OLD_SEEDS {
        let dir = root.join("themes").join(name);
        let marker = dir.join("theme.toml");
        let Ok(raw) = std::fs::read_to_string(&marker) else {
            continue;
        };
        if raw != *old && raw.strip_suffix(GLASS_TAIL) != Some(old) {
            continue;
        }
        // A theme Parzi no longer has goes; `remove_dir` spares a folder with more in it.
        let _ = match BUILTIN_PACKS.iter().find(|(n, _)| n == name) {
            Some((_, seed)) => crate::atomic_write(&marker, seed.as_bytes()),
            None => std::fs::remove_file(&marker)
                .and_then(|()| std::fs::remove_dir(&dir))
                .map_err(Into::into),
        };
    }
}

fn retire_legacy_packs(root: &std::path::Path) {
    const LEGACY: &[(&str, &str)] = &[
        ("ember", "accent = \"#E5484D\""),
        ("slate", "accent = \"#CBD5E1\""),
        ("grey", "accent = \"#E6E8EE\""),
        ("full-dark", "accent = \"#5EEAD4\""),
        ("midnight", "accent = \"#7C8CFF\""),
        ("forest", "accent = \"#34D399\""),
        ("grape", "accent = \"#A78BFA\""),
        ("sand", "accent = \"#E8B64C\""),
        ("eva-crosses", "accent = \"#E5484D\""),
        ("moody-midnight", "accent = \"#7C8CFF\""),
        ("catppuccin-mocha", "accent = \"#CBA6F7\""),
        ("dracula", "accent = \"#BD93F9\""),
        ("nordic-frost", "accent = \"#88C0D0\""),
        ("oled-black", "accent = \"#10B981\""),
        ("rose-pine", "accent = \"#EB6F92\""),
        ("asuka", "image = \"backgrounds/asuka.png\""),
        ("eva-end", "image = \"backgrounds/eva-end.webp\""),
        ("eva-unit01", "image = \"backgrounds/eva-unit01.webp\""),
        ("shinkai-city", "image = \"backgrounds/shinkai-city.jpg\""),
        ("rei", "image = \"backgrounds/rei.jpg\""),
        ("code-geass", "image = \"backgrounds/code-geass.jpg\""),
        ("death-note", "image = \"backgrounds/death-note.jpg\""),
        ("itachi", "image = \"backgrounds/itachi.jpg\""),
        ("rei", "image = \"backgrounds/rei-dark.jpg\""),
        ("uchiha", "image = \"backgrounds/uchiha.jpg\""),
        ("cyberpunk-noir", "accent = \"#00F0FF\""),
        ("emerald-matrix", "text_dim = \"#6EE7B7\""),
    ];
    for (name, signature) in LEGACY {
        let dir = root.join("themes").join(name);
        let Ok(raw) = std::fs::read_to_string(dir.join("theme.toml")) else {
            continue;
        };
        let extras = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().count())
            .unwrap_or(0);
        if raw.contains(signature) && extras == 1 {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[cfg(test)]
mod tests {
    fn rgb(hex: &str) -> [f64; 3] {
        let n = u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap();
        [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(f64::from)
    }

    fn mix(a: [f64; 3], pct: f64, b: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|i| a[i] * pct / 100.0 + b[i] * (1.0 - pct / 100.0))
    }

    fn luminance(c: [f64; 3]) -> f64 {
        let [r, g, b] = c.map(|v| {
            let v = v / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// The value after `--name:` in theme.css, up to the semicolon.
    fn token<'a>(css: &'a str, name: &str) -> &'a str {
        let from = css.find(&format!("--{name}:")).unwrap() + name.len() + 3;
        css[from..].split(';').next().unwrap().trim()
    }

    fn percent(css: &str, name: &str) -> f64 {
        let value = token(css, name);
        let end = value.find('%').unwrap();
        let start = value[..end].rfind(' ').unwrap() + 1;
        value[start..end].parse().unwrap()
    }

    #[test]
    fn every_built_in_theme_has_readable_text() {
        const AA: f64 = 4.5;
        let css = include_str!("../../../ui/src/theme.css");
        for (name, pack) in super::BUILTIN_PACKS {
            let pack: toml::Value = toml::from_str(pack).unwrap();
            let colors = &pack["colors"];
            let color = |key: &str| colors.get(key).and_then(toml::Value::as_str);
            let text = rgb(color("text").unwrap());
            let bg = rgb(color("stage").unwrap());
            let card = rgb(color("card").unwrap());
            let raised = rgb(color("raised").unwrap());
            let muted = mix(text, percent(css, "muted"), bg);
            let mut shown = vec![("text", text), ("muted", muted)];
            let tone = if luminance(bg) > 0.4 {
                &css[css.find(":root[data-tone=\"light\"]").unwrap()..]
            } else {
                css
            };
            for ink in ["ok", "bad"] {
                shown.push((ink, rgb(token(tone, ink))));
            }
            shown.push(("accent", rgb(color("accent").unwrap())));
            for (what, ink) in shown {
                for (surface, under) in [("background", bg), ("card", card), ("raised", raised)] {
                    let got = contrast(ink, under);
                    assert!(got >= AA, "{name}: {what} on {surface} is {got:.2}:1");
                }
            }
        }
    }

    use super::*;

    #[test]
    fn only_untouched_old_seeds_are_refreshed() {
        let root = tempfile::tempdir().unwrap();
        // Each old seed becomes its own pack as it is now, or goes with a theme that is gone.
        for (name, old) in OLD_SEEDS {
            let dir = root.path().join("themes").join(name);
            let marker = dir.join("theme.toml");
            let current = BUILTIN_PACKS.iter().find(|(n, _)| n == name);
            for was in [old.to_string(), format!("{old}{GLASS_TAIL}")] {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&marker, was).unwrap();
                refresh_builtin_defaults(root.path());
                match current {
                    Some((_, now)) => {
                        assert_eq!(std::fs::read_to_string(&marker).unwrap(), *now, "{name}");
                    }
                    None => assert!(!dir.exists(), "{name}"),
                }
            }
        }

        std::fs::create_dir_all(root.path().join("themes").join("light")).unwrap();
        let marker = root.path().join("themes").join("light").join("theme.toml");
        let first_light = OLD_SEEDS
            .iter()
            .find(|(n, s)| *n == "light" && s.contains("#4F5EE0"))
            .unwrap()
            .1;
        let touched = first_light.replace("#4F5EE0", "#FF0000");
        std::fs::write(&marker, &touched).unwrap();
        refresh_builtin_defaults(root.path());
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), touched);
    }
}
