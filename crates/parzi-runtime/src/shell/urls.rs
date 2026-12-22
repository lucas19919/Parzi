//! Loopback URLs a command prints, such as a dev server's address.

/// Strips ANSI escape sequences (CSI/OSC) so dev server banners like Vite/Next
/// yield clean URLs.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            } else if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(n) = chars.next() {
                    if n == '\x07' || (n == '\x1b' && matches!(chars.peek(), Some('\\'))) {
                        if n == '\x1b' {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Extracts loopback http(s) URLs printed by local dev servers (localhost,
/// *.localhost, 127.x.x.x, [::1], and wildcard binds 0.0.0.0 / [::] normalized
/// to localhost so they open cleanly in a browser).
pub(super) fn extract_loopback_urls(chunk: &str) -> Vec<String> {
    if !chunk.contains("://") {
        return Vec::new();
    }
    let clean = strip_ansi(chunk);
    let mut out = Vec::new();
    for raw in clean.split_whitespace() {
        let Some(pos) = raw.find("http://").or_else(|| raw.find("https://")) else {
            continue;
        };
        let candidate = raw[pos..].trim_end_matches(|c: char| {
            matches!(
                c,
                ',' | '.' | ';' | ')' | ']' | '}' | '"' | '\'' | '`' | '>'
            )
        });
        if let Some(url) = normalize_loopback_url(candidate) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
    }
    out
}

fn normalize_loopback_url(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let sep = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..sep];
    let tail = &rest[sep..];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (h, after) = inner.split_once(']')?;
        let p = match after {
            "" => None,
            s => Some(s.strip_prefix(':')?),
        };
        (h, p)
    } else if authority.matches(':').count() == 1 {
        let (h, p) = authority.rsplit_once(':')?;
        (h, Some(p))
    } else if authority.contains(':') {
        return None;
    } else {
        (authority, None)
    };
    if let Some(p) = port {
        if p.is_empty() || p.parse::<u16>().is_err() {
            return None;
        }
    }
    let host_lc = host.to_ascii_lowercase();
    let normalized_host = if host_lc == "0.0.0.0" || host_lc == "::" {
        "localhost".to_string()
    } else if host_lc == "localhost"
        || host_lc.ends_with(".localhost")
        || host_lc == "::1"
        || host_lc
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.octets()[0] == 127)
    {
        if host_lc == "::1" {
            "[::1]".to_string()
        } else {
            host_lc
        }
    } else {
        return None;
    };
    let tail = if tail == "/" { "" } else { tail };
    Some(match port {
        Some(p) => format!("{scheme}://{normalized_host}:{p}{tail}"),
        None => format!("{scheme}://{normalized_host}{tail}"),
    })
}
