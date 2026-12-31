//! The shell tools: commands in the session's folder.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::calls::command_text;
use super::paths::worktree_relative;
use super::ToolHost;
use crate::terminal::{is_terminal_id, terminals, Env, Info, Kind, Spec};
use crate::tools::int_arg;

/// As much of a terminal's text as an agent is given.
const TERMINAL_TEXT: usize = 12 * 1024;

/// Stops a terminal when the call that opened it is dropped, as Stop does.
struct StopWithCall(Option<String>);

/// The last `n` lines of `text`, saying so when there were more.
fn last_lines(text: &str, n: usize, log: Option<&std::path::Path>) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let n = n.max(1);
    if lines.len() <= n {
        return text.to_string();
    }
    let log = log.map_or(String::new(), |p| format!("; full log: {}", p.display()));
    format!(
        "[last {n} lines{log}]\n{}",
        lines[lines.len() - n..].join("\n")
    )
}

impl Drop for StopWithCall {
    fn drop(&mut self) {
        if let Some(id) = self.0.take() {
            std::thread::spawn(move || terminals().stop(&id));
        }
    }
}

/// How a finished terminal went, in a few words.
fn how_it_ended(t: &Info) -> String {
    match (t.stopped, t.exit) {
        (true, _) => "the person or you stopped it before it ended".into(),
        (false, Some(c)) => format!("exit {c}"),
        (false, None) => "no exit code".into(),
    }
}

impl ToolHost {
    fn shell_cwd(&self, args: &Value) -> std::result::Result<PathBuf, String> {
        let raw = args
            .get("workdir")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let home = self.shell_home();
        if raw.is_empty() {
            return Ok(PathBuf::from(home));
        }
        let same = |a: &str, b: &str| {
            std::fs::canonicalize(a)
                .ok()
                .zip(std::fs::canonicalize(b).ok())
                .is_some_and(|(a, b)| a == b)
        };
        if same(raw, &home) {
            return Ok(PathBuf::from(home));
        }
        let rel = worktree_relative(&home, raw)
            .ok_or_else(|| format!("workdir `{raw}` is outside this session's folder"))?;
        Ok(PathBuf::from(home).join(rel))
    }

    pub(super) async fn execute_shell(&self, name: &str, args: &Value) -> (bool, String) {
        let str_arg = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let cwd = match self.shell_cwd(args) {
            Ok(d) => d,
            Err(e) => return (false, e),
        };
        let needs = |what: &str| (false, format!("{} needs {what}", self.names.tool(name)));
        match name {
            "shell.exec" => {
                let cmd = command_text(args);
                if cmd.trim().is_empty() {
                    return needs("`cmd`: the command to run, as one string");
                }
                // `timeout` is Bash's name for it, in milliseconds as well.
                let asked = int_arg(args, "timeout_ms")
                    .or_else(|| int_arg(args, "timeout"))
                    .map(Duration::from_millis);
                let timeout = asked.unwrap_or(crate::shell::FOREGROUND_DEFAULT_TIMEOUT);
                // A limit the agent set is meant; without one, the work is not thrown away.
                let go_on = asked.is_none();
                match self.p.shell.exec(&cmd, &cwd, timeout, go_on).await {
                    Ok(mut out) => {
                        if let Some(n) = int_arg(args, "tail") {
                            out.text = last_lines(
                                &out.text,
                                usize::try_from(n).unwrap_or(1),
                                out.spill.as_deref(),
                            );
                        }
                        let mut head = if let Some(id) = &out.moved {
                            format!(
                                "still running after {}s, now in the background as {id}. Sleep with {} (shells: [\"{id}\"]) until it ends, or read on with {}. So far:\n",
                                timeout.as_secs(),
                                self.names.short("wait"),
                                self.names.short("shell.logs")
                            )
                        } else if out.timed_out {
                            let ran = timeout.clamp(
                                Duration::from_secs(1),
                                crate::shell::FOREGROUND_MAX_TIMEOUT,
                            );
                            format!(
                                "timed out after {}s and stopped; give it a longer timeout_ms (up to 600000), or run it in the background with {} and read its output with {}\n",
                                ran.as_secs(),
                                self.names.short("shell.start"),
                                self.names.short("shell.logs")
                            )
                        } else {
                            match out.exit {
                                Some(0) => String::new(),
                                Some(c) => format!("exit {c}\n"),
                                None => "no exit code\n".to_string(),
                            }
                        };
                        head.push_str(&out.text);
                        if (out.timed_out || out.exit != Some(0)) && Self::asked_nobody(&out.text) {
                            head.push_str(&format!(
                                "\n[it seems to have asked for something; if only the person can answer, run it with {}]",
                                self.names.short("shell.ask")
                            ));
                        }
                        (true, head)
                    }
                    Err(e) => (false, format!("cannot run that: {e}")),
                }
            }
            "shell.start" => {
                let cmd = command_text(args);
                if cmd.trim().is_empty() {
                    return needs("`cmd`: the command to start, as one string");
                }
                match self.p.shell.start(&cmd, &cwd) {
                    Ok(id) => (true, format!("started {id}")),
                    Err(e) => (false, format!("cannot start that: {e}")),
                }
            }
            "shell.ask" => {
                let cmd = command_text(args);
                if cmd.trim().is_empty() {
                    return needs("`cmd`: the command for the person to finish, as one string");
                }
                let timeout = int_arg(args, "timeout_ms")
                    .or_else(|| int_arg(args, "timeout"))
                    .map_or(crate::shell::FOREGROUND_MAX_TIMEOUT, Duration::from_millis)
                    .clamp(Duration::from_secs(1), crate::shell::FOREGROUND_MAX_TIMEOUT);
                let reason = str_arg("reason")
                    .or_else(|| str_arg("description"))
                    .unwrap_or_default();
                self.ask_in_terminal(cmd, cwd, reason, timeout).await
            }
            "shell.kill" => {
                let id = str_arg("id").unwrap_or_default();
                if id.trim().is_empty() {
                    return needs(&format!(
                        "an `id`: the one {} returned",
                        self.names.short("shell.start")
                    ));
                }
                if is_terminal_id(&id) {
                    if self.own_terminal(&id).is_none() {
                        return (false, format!("no terminal `{id}` in this session"));
                    }
                    let one = id.clone();
                    let stopped = tokio::task::spawn_blocking(move || {
                        terminals().mark_told(&one);
                        terminals().stop(&one)
                    })
                    .await
                    .unwrap_or(false);
                    return (
                        true,
                        if stopped {
                            format!("killed {id}")
                        } else {
                            format!("{id} is already done")
                        },
                    );
                }
                if self.p.shell.kill(&id) {
                    (true, format!("killed {id}"))
                } else {
                    (true, format!("{id} is already done"))
                }
            }
            _ => (false, format!("unknown shell tool `{name}`")),
        }
    }

    /// A command without a person ended at a question, and there is a window
    /// to ask it in.
    fn asked_nobody(text: &str) -> bool {
        crate::desk::attached()
            && text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .is_some_and(crate::terminal::speaks_of_a_prompt)
    }

    fn own_terminal(&self, id: &str) -> Option<Info> {
        terminals()
            .info(id)
            .filter(|t| t.session.as_deref() == Some(self.p.session_id.as_str()))
    }

    /// Opens a terminal in the window for the person to answer, and waits
    /// until its command ends.
    async fn ask_in_terminal(
        &self,
        cmd: String,
        cwd: PathBuf,
        reason: String,
        timeout: Duration,
    ) -> (bool, String) {
        let spec = Spec {
            kind: Kind::Ask,
            session: Some(self.p.session_id.clone()),
            title: parzi_core::text::clip(&parzi_core::text::fold(&cmd), 60),
            reason: parzi_core::text::clip(&parzi_core::text::fold(&reason), 300),
            cmd: Some(cmd),
            cwd,
            env: Env::Only(self.p.shell.session_env()),
        };
        let opened = tokio::task::spawn_blocking(move || terminals().open(spec))
            .await
            .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())));
        let id = match opened {
            Ok(t) => t.id,
            Err(e) => return (false, format!("cannot open a terminal: {e}")),
        };
        let mut with_call = StopWithCall(Some(id.clone()));
        let end = terminals().ended(&id, timeout, TERMINAL_TEXT).await;
        with_call.0 = None;
        let Some((t, text)) = end else {
            return (false, "the terminal is gone".into());
        };
        if t.running {
            self.watch_terminal(&id);
            let at = t.waiting.map_or(String::new(), |w| {
                format!(", waiting for the person at `{w}`")
            });
            return (
                true,
                format!(
                    "still open after {}s as {id}{at}. It keeps running. Go on with other work, sleep with {} (shells: [\"{id}\"]), or end your turn: Parzi wakes you when it ends.\n{text}",
                    timeout.as_secs(),
                    self.names.short("wait"),
                ),
            );
        }
        terminals().mark_told(&id);
        if t.stopped {
            return (
                false,
                format!("the person closed the terminal before the command ended; ask before trying again\n{text}"),
            );
        }
        match t.exit {
            Some(0) => (true, if text.is_empty() { "done".into() } else { text }),
            _ => (true, format!("{}\n{text}", how_it_ended(&t))),
        }
    }

    /// Tells the session how a terminal it no longer waits for ended.
    fn watch_terminal(&self, id: &str) {
        const LONG: Duration = Duration::from_secs(12 * 60 * 60);
        // Longer than a look by `wait`, which reports it itself.
        const SETTLE: Duration = Duration::from_secs(4);
        let Some(harness) = self.p.harness.clone() else {
            return;
        };
        let (id, session) = (id.to_string(), self.p.session_id.clone());
        tokio::spawn(async move {
            let Some((t, text)) = terminals().ended(&id, LONG, 1500).await else {
                return;
            };
            tokio::time::sleep(SETTLE).await;
            if t.running || terminals().told(&id) {
                return;
            }
            terminals().mark_told(&id);
            let body = format!(
                "Terminal {id} (`{}`) ended: {}.\n{text}",
                t.title,
                how_it_ended(&t)
            );
            harness.left_running_ended(&session, &id, &body).await;
        });
    }

    fn terminal_logs(&self, id: &str, tail: usize) -> (bool, String) {
        let Some(t) = self.own_terminal(id) else {
            return (false, format!("no terminal `{id}` in this session"));
        };
        let state = if t.running {
            t.waiting.map_or("running".into(), |w| {
                format!("running · waiting for the person at `{w}`")
            })
        } else {
            terminals().mark_told(id);
            format!("done ({})", how_it_ended(&t))
        };
        let text = terminals().text(id, tail).unwrap_or_default();
        (true, format!("{state}\n{text}"))
    }

    pub(super) async fn execute_shell_logs(&self, args: &Value) -> (bool, String) {
        let id = args.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() {
            return (
                false,
                format!(
                    "{} needs an `id`: the one {} returned",
                    self.names.tool("shell.logs"),
                    self.names.short("shell.start")
                ),
            );
        }
        let offset = int_arg(args, "offset").unwrap_or(0);
        let tail = int_arg(args, "tail")
            .map(|n| n.min(16_384) as usize)
            .unwrap_or(4096);
        if is_terminal_id(id) {
            return self.terminal_logs(id, tail);
        }
        match self.p.shell.logs(id, offset, tail) {
            Some(t) => {
                let state = match (t.running, t.exit) {
                    (true, _) => "running".to_string(),
                    (false, Some(c)) => format!("done (exit {c})"),
                    (false, None) => "done".to_string(),
                };
                (
                    true,
                    format!("{state} · next_offset {}\n{}", t.next_offset, t.text),
                )
            }
            None => match self.p.shell.left_behind(id, tail) {
                Some(text) => (
                    true,
                    format!("{id} ended when Parzi was closed; run it again if it is still needed. Its last output:\n{text}"),
                ),
                None => (false, format!("no shell `{id}` in this session")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::last_lines;

    #[test]
    fn a_tail_keeps_the_last_lines_and_says_where_the_rest_is() {
        assert_eq!(last_lines("a\nb\n", 5, None), "a\nb\n");
        assert_eq!(last_lines("a\nb\nc\n", 2, None), "[last 2 lines]\nb\nc");
        let log = std::path::Path::new("x.log");
        assert_eq!(
            last_lines("a\nb\nc", 1, Some(log)),
            "[last 1 lines; full log: x.log]\nc"
        );
    }
}
