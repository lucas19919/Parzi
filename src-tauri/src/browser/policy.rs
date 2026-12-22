//! Which addresses a page tab may load, which go to the system, and
//! which are refused.

use tauri::Url;

use super::PAGE_PREFIX;

pub fn page_label(tab: &str) -> Result<String, String> {
    if tab.is_empty() {
        return Err("no tab".into());
    }
    let safe: String = tab
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(format!("{PAGE_PREFIX}{safe}"))
}

pub(super) fn http_page(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|e| e.to_string())?;
    if !(url.scheme() == "http" || url.scheme() == "https") {
        return Err("only http and https".into());
    }
    if app_origin(&url) {
        return Err("that address belongs to Parzi itself".into());
    }
    Ok(url)
}

pub(super) fn app_origin(url: &Url) -> bool {
    const OWN: &[&str] = &["tauri", "ipc", "asset", "isolation"];
    if OWN.contains(&url.scheme()) {
        return true;
    }
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    host.strip_suffix(".localhost").is_some_and(|sub| {
        OWN.iter()
            .any(|own| sub == *own || sub.ends_with(&format!(".{own}")))
    })
}

pub(super) fn page_navigation(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data") && !app_origin(url) && {
        url.scheme() != "blob" || Url::parse(url.path()).map_or(true, |inner| !app_origin(&inner))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Page,
    External,
    Refuse,
}

const NEVER: &[&str] = &[
    "file",
    "javascript",
    "vbscript",
    "view-source",
    "ms-msdt",
    "search-ms",
    "search",
    "ms-search",
    "ms-officecmd",
    "ms-appinstaller",
    "ms-cxh",
    "ms-cxh-full",
    "ms-settings",
    "hcp",
    "its",
    "ms-its",
    "mk",
    "mhtml",
    "res",
    "shell",
    "jar",
    "chrome",
    "chrome-extension",
    "edge",
    "devtools",
    "intent",
    "parzi",
    "tauri",
    "ipc",
    "asset",
    "isolation",
];

pub(crate) fn classify(url: &Url) -> Target {
    let scheme = url.scheme();
    if matches!(scheme, "http" | "https" | "about" | "blob" | "data") {
        return if page_navigation(url) {
            Target::Page
        } else {
            Target::Refuse
        };
    }
    let plain = scheme.len() <= 32
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let tidy = url.as_str().len() <= 2048
        && !url
            .as_str()
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"');
    if plain && tidy && !NEVER.contains(&scheme) {
        Target::External
    } else {
        Target::Refuse
    }
}

pub(crate) fn same_page(a: &str, b: &str) -> bool {
    let bare = |raw: &str| match Url::parse(raw) {
        Ok(mut url) => {
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => raw.split('#').next().unwrap_or(raw).to_string(),
    };
    bare(a) == bare(b)
}
