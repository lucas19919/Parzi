//! Tells a program that waits for the person from one that is busy.

use std::time::Duration;

/// An unfinished last line this old is a question, whatever it says.
const SURELY: Duration = Duration::from_secs(8);
const SHOW: usize = 160;

/// Words a question to the person has, wherever they stand in its line.
const ASKING: &[&str] = &[
    "password",
    "passphrase",
    "passcode",
    "verification code",
    "one-time code",
    "authentication code",
    "authenticator",
    "(y/n",
    "[y/n",
    "(yes/no",
    "[yes/no",
    "press enter",
    "press any key",
    "press return",
    "hit enter",
    "press [enter]",
    "press <enter>",
    "to continue",
    "paste ",
    "are you sure",
    "enter your",
    "enter the",
    "username",
    "use arrow keys",
    "[sudo]",
    "do you want",
    "would you like",
];

/// Said by a program that waits for something the person does elsewhere.
const ELSEWHERE: &[&str] = &[
    "waiting for you",
    "waiting for auth",
    "waiting for login",
    "waiting for sign",
    "waiting for browser",
    "waiting for the browser",
    "waiting for confirmation",
    "waiting for approval",
    "waiting for the user",
    "in your browser",
    "open this url",
    "open the following",
    "visit the following",
    "enter this code",
    "one-time code",
    "device code",
    "touch your security key",
    "confirm user presence",
    "use a web browser to open",
];

fn has(line: &str, words: &[&str]) -> bool {
    words.iter().any(|w| line.contains(w))
}

fn shown(line: &str) -> String {
    let line = line.trim();
    match line.char_indices().nth(SHOW) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    }
}

/// The marks prompt libraries put before the question they are at.
fn menu(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("? ") || line.starts_with("◆ ") || line.starts_with("◆  ")
}

/// A line that reads like a question the program stopped at.
fn asks_for_input(line: &str) -> bool {
    let low = line.trim().to_lowercase();
    if low.is_empty() || busy(&low) {
        return false;
    }
    low.ends_with([':', '?', '>', '›', '❯', ']'])
        || low.ends_with(')') && low.contains('(') && low.contains('/')
        || has(&low, ASKING)
}

/// A line about a password, a yes or no: what a command run with nobody to
/// answer it often ends with.
#[must_use]
pub fn speaks_of_a_prompt(line: &str) -> bool {
    has(&line.to_lowercase(), ASKING)
}

/// Dots, a percentage: work going on.
fn busy(low: &str) -> bool {
    low.ends_with("...") || low.ends_with('…') || low.ends_with('%')
}

/// The question a silent program waits at: `lines` run up to the cursor's,
/// `behind` when the cursor stands behind that line's text.
pub(super) fn waits_at(lines: &[String], behind: bool, quiet: Duration) -> Option<String> {
    let line = lines.last().map_or("", |l| l.trim());
    if !line.is_empty() && behind {
        if asks_for_input(line) {
            // "Continue?" alone says little: most put the subject above it.
            return Some(shown(line));
        }
        if quiet >= SURELY && !busy(line) {
            return Some(shown(line));
        }
    }
    // Menus draw the question above the choices, the cursor anywhere.
    if let Some(q) = lines.iter().rev().find(|l| menu(l)) {
        return Some(shown(q.trim_start().trim_start_matches(['?', '◆'])));
    }
    let recent = || lines.iter().rev().filter(|l| !l.trim().is_empty()).take(3);
    recent()
        .find(|l| has(&l.to_lowercase(), ELSEWHERE))
        .or_else(|| {
            recent().take(1).find(|l| {
                has(
                    &l.to_lowercase(),
                    &["press enter", "press any key", "hit enter"],
                )
            })
        })
        .map(|l| shown(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, secs: u64) -> Option<String> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        waits_at(&lines, true, Duration::from_secs(secs))
    }

    #[test]
    fn a_command_that_died_at_a_question_is_noticed() {
        for l in [
            "sudo: a password is required",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "Proceed (y/n)?",
        ] {
            assert!(speaks_of_a_prompt(l), "{l}");
        }
        for l in [
            "error: test failed",
            "npm ERR! code E404",
            "expected one of:",
        ] {
            assert!(!speaks_of_a_prompt(l), "{l}");
        }
    }

    #[test]
    fn questions_are_told_from_work() {
        for q in [
            "[sudo] password for lucas:",
            "Enter passphrase for key '/home/l/.ssh/id_ed25519':",
            "Overwrite? (y/N)",
            "Do you want to continue? [Y/n]",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])?",
            "Paste code here if prompted >",
            "Press Enter to open github.com in your browser...",
            "Name (default):",
        ] {
            let found = at(q, 1);
            if q.ends_with("...") {
                assert!(found.is_some(), "{q}");
            } else {
                assert_eq!(found.as_deref(), Some(q));
            }
        }
        for busy in [
            "Downloading Google Antigravity (about 120 MB)...",
            "Compiling serde v1.0.200",
            "Resolving packages 43%",
            "added 12 packages in 3s",
        ] {
            assert_eq!(at(busy, 1), None, "{busy}");
        }
    }

    #[test]
    fn an_unfinished_line_that_stays_is_a_question() {
        assert_eq!(at("Your name", 1), None);
        assert_eq!(at("Your name", 9).as_deref(), Some("Your name"));
        assert_eq!(at("Installing...", 60), None);
        assert_eq!(at("done\n\n", 60), None);
    }

    #[test]
    fn a_menu_shows_its_question() {
        let menu = "? Which registry?\n❯ npm\n  jsr\n";
        assert_eq!(at(menu, 1).as_deref(), Some("Which registry?"));
    }

    #[test]
    fn something_to_do_in_the_browser_counts() {
        let text = "! First copy your one-time code: AB12-CD34\nOpen this URL to continue: https://github.com/login/device\n\n";
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let found = waits_at(&lines, true, Duration::from_secs(1));
        assert!(found.unwrap().contains("Open this URL"));
    }

    #[test]
    fn long_questions_are_cut() {
        let long = format!("{}?", "é".repeat(400));
        assert_eq!(at(&long, 1).unwrap().chars().count(), SHOW + 1);
    }
}
