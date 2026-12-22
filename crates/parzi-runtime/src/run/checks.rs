//! Which shell commands are checks: tests, builds and linters.

use parzi_core::text::{clip, fold};

#[must_use]
pub(crate) fn is_check(cmd: &str) -> bool {
    cmd.split([';', '|', '&', '\n'])
        .any(|part| check_words(part.split_whitespace().collect()))
}

fn check_words(mut words: Vec<&str>) -> bool {
    while let Some(first) = words.first().copied() {
        let env = first.contains('=') && !first.starts_with('-');
        let module = matches!(first, "python" | "python3" | "py") && words.get(1) == Some(&"-m");
        let runner = matches!(first, "uv" | "poetry" | "pipenv") && words.get(1) == Some(&"run");
        let plain = matches!(first, "npx" | "bunx" | "pnpx" | "time" | "sudo");
        let skip = if module || runner {
            2
        } else if env || plain {
            1
        } else {
            break;
        };
        words.drain(..skip.min(words.len()));
    }
    let Some(tool) = words.first() else {
        return false;
    };
    let tool = tool
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(tool)
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd")
        .trim_end_matches(".bat");
    let rest = &words[1..];
    match tool {
        "cargo" => matches!(
            subcommand(rest),
            Some("test" | "build" | "check" | "clippy" | "fmt" | "nextest")
        ),
        "go" => matches!(subcommand(rest), Some("test" | "build" | "vet")),
        "dotnet" => matches!(subcommand(rest), Some("test" | "build")),
        "npm" | "pnpm" | "yarn" | "bun" => package_script_check(rest),
        "make" => match subcommand(rest) {
            None => true,
            Some(target) => target == "all" || checks_by_name(target),
        },
        "pytest" | "py.test" | "tsc" | "eslint" | "ruff" | "mvn" | "gradle" | "gradlew"
        | "vitest" | "jest" | "unittest" => true,
        _ => false,
    }
}

fn checks_by_name(name: &str) -> bool {
    ["test", "build", "check", "lint", "tsc"]
        .iter()
        .any(|k| name.contains(k))
}

fn subcommand<'a>(rest: &[&'a str]) -> Option<&'a str> {
    const TAKES_VALUE: &[&str] = &[
        "--prefix",
        "-C",
        "--dir",
        "--cwd",
        "--filter",
        "-F",
        "--workspace",
        "--manifest-path",
        "-p",
        "--package",
    ];
    let mut words = rest.iter();
    while let Some(w) = words.next() {
        if TAKES_VALUE.contains(w) {
            words.next();
        } else if !w.starts_with('-') && !w.starts_with('+') {
            return Some(w);
        }
    }
    None
}

fn package_script_check(rest: &[&str]) -> bool {
    let Some(sub) = subcommand(rest) else {
        return false;
    };
    match sub {
        "test" | "t" | "tst" => true,
        "run" | "run-script" => {
            let after = rest
                .iter()
                .position(|w| *w == sub)
                .map_or(rest, |i| &rest[i + 1..]);
            subcommand(after).is_some_and(checks_by_name)
        }
        "exec" | "dlx" | "x" => {
            let after = rest
                .iter()
                .position(|w| *w == sub)
                .map_or(rest, |i| &rest[i + 1..]);
            check_words(after.to_vec())
        }
        "add" | "i" | "install" | "ci" | "remove" | "rm" | "uninstall" | "update" | "up"
        | "upgrade" | "link" | "publish" | "init" | "create" => false,
        script => checks_by_name(script),
    }
}

pub(super) fn check_label(cmd: &str) -> String {
    clip(&fold(cmd), 120)
}
