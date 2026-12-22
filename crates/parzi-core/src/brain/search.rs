//! Search scoring and snippets.

pub(super) fn score(
    title: &str,
    body: &str,
    terms: &[String],
) -> Option<(usize, usize, Option<usize>)> {
    let (title, folded) = (title.to_lowercase(), body.to_lowercase());
    let (mut titled, mut hits, mut first) = (0, 0, None::<usize>);
    for t in terms {
        let in_title = title.matches(t.as_str()).count();
        let in_body = folded.matches(t.as_str()).count();
        if in_title + in_body == 0 {
            return None;
        }
        titled += usize::from(in_title > 0);
        hits += in_title + in_body;
        if let Some(at) = folded.find(t.as_str()) {
            first = Some(first.map_or(at, |f: usize| f.min(at)));
        }
    }
    Some((titled, hits, first.map(|at| unfold(body, at))))
}

pub(super) fn unfold(hay: &str, pos: usize) -> usize {
    let mut seen = 0;
    for (i, c) in hay.char_indices() {
        seen += c.to_lowercase().map(char::len_utf8).sum::<usize>();
        if seen > pos {
            return i;
        }
    }
    hay.len()
}

pub(super) fn snippet(body: &str, at: usize) -> String {
    let start = body[..at]
        .char_indices()
        .rev()
        .nth(59)
        .map_or(0, |(i, _)| i);
    let window: String = body[start..].chars().take(160).collect();
    let mut out = window.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        out.insert(0, '…');
    }
    if start + window.len() < body.len() {
        out.push('…');
    }
    out
}
