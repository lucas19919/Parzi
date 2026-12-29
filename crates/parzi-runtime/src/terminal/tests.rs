use super::*;

#[test]
fn old_output_goes_at_a_line_break() {
    let mut s = Screen::new();
    let line = [b"x".repeat(99), b"\n".to_vec()].concat();
    for _ in 0..(RING_KEEP / 100 + 50) {
        s.take(&line);
    }
    assert!(s.ring.len() <= RING_KEEP);
    let kept = s.since(0);
    assert_eq!(kept.at + kept.data.len() as u64, s.total);
    assert_eq!(kept.at % 100, 0, "cut at a line");
}

#[test]
fn terminal_ids_are_told_from_the_others() {
    assert!(is_terminal_id("tm-3"));
    assert!(!is_terminal_id("sh-3") && !is_terminal_id("tm-"));
}
