//! Real terminals inside the window: a command that needs the person (a
//! password, a login, a yes or no) runs in one, and they answer it there
//! instead of in a console window of its own. One list for the whole app.
//! What the person types is passed on and never kept; what the program shows
//! is, for the window to draw and for the agent that asked.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read as _, Write as _};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize};
use tokio::sync::broadcast;

use parzi_providers::process;

mod prompt;

pub use prompt::speaks_of_a_prompt;

const RING_KEEP: usize = 512 * 1024;
const SCROLLBACK: usize = 2_000;
const TICK: Duration = Duration::from_millis(200);
/// How long a program stays silent before its last line counts as a prompt.
const QUIET: Duration = Duration::from_millis(600);
/// Output still on its way when the program has ended.
const DRAIN_QUIET: Duration = Duration::from_millis(150);
const DRAIN_MAX: Duration = Duration::from_secs(2);
/// Finished ones kept for reading back.
const KEEP_FINISHED: usize = 24;
const MAX_RUNNING: usize = 32;
const ROWS: u16 = 30;
const COLS: u16 = 100;
/// Windows asks where the cursor is before it starts anything, and waits.
const CURSOR_QUERY: &[u8] = b"\x1b[6n";
const CURSOR_ANSWER: &[u8] = b"\x1b[1;1R";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An agent opened it for the person to answer.
    Ask,
    /// Parzi opened it: an install or a sign-in.
    Setup,
    /// The person's own shell.
    Shell,
}

pub enum Env {
    /// Only these.
    Only(HashMap<String, String>),
    /// What the person's own terminal would have.
    Full,
}

pub struct Spec {
    pub kind: Kind,
    pub session: Option<String>,
    pub title: String,
    /// Why it needs the person, in the agent's words.
    pub reason: String,
    /// None starts an interactive shell.
    pub cmd: Option<String>,
    pub cwd: PathBuf,
    pub env: Env,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Info {
    pub id: String,
    pub kind: Kind,
    pub session: Option<String>,
    pub title: String,
    pub reason: String,
    pub cmd: String,
    pub cwd: String,
    pub running: bool,
    pub exit: Option<i32>,
    /// It was stopped, rather than ending by itself.
    pub stopped: bool,
    pub started: i64,
    /// The line it is waiting on the person at.
    pub waiting: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Event {
    Changed(Info),
    Output(String),
    Closed(String),
}

/// Output from byte `at` on. `at` is later than what was asked for when the
/// start of it is no longer kept.
pub struct Chunk {
    pub at: u64,
    pub data: Vec<u8>,
}

struct Screen {
    parser: vt100::Parser,
    ring: Vec<u8>,
    total: u64,
    last_output: Instant,
    /// The person pressed Enter and the program has not said anything since.
    answered: bool,
    waiting: Option<String>,
    exit: Option<i32>,
    ended: bool,
}

struct Term {
    id: String,
    kind: Kind,
    session: Option<String>,
    title: String,
    reason: String,
    cmd: String,
    cwd: String,
    started: i64,
    pid: Option<u32>,
    screen: Mutex<Screen>,
    input: mpsc::Sender<Vec<u8>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    stopped: AtomicBool,
    told: AtomicBool,
}

fn hold<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn dim(n: u16, least: u16) -> NonZeroU16 {
    NonZeroU16::new(n.max(least)).unwrap_or(NonZeroU16::MIN)
}

impl Screen {
    fn new() -> Self {
        Self {
            parser: vt100::Parser::new(dim(ROWS, 2), dim(COLS, 10), SCROLLBACK),
            ring: vec![],
            total: 0,
            last_output: Instant::now(),
            answered: false,
            waiting: None,
            exit: None,
            ended: false,
        }
    }

    fn take(&mut self, chunk: &[u8]) {
        self.parser.process(chunk);
        self.ring.extend_from_slice(chunk);
        self.total += chunk.len() as u64;
        self.last_output = Instant::now();
        self.answered = false;
        if self.ring.len() > RING_KEEP {
            // A cut in the middle of a line could split a colour code.
            let least = self.ring.len() - RING_KEEP * 3 / 4;
            let cut = self.ring[least..]
                .iter()
                .position(|b| *b == b'\n')
                .map_or(least, |i| least + i + 1);
            self.ring.drain(..cut);
        }
    }

    fn since(&self, from: u64) -> Chunk {
        let start = self.total - self.ring.len() as u64;
        let at = from.clamp(start, self.total);
        let skip = usize::try_from(at - start).unwrap_or(self.ring.len());
        Chunk {
            at,
            data: self.ring[skip..].to_vec(),
        }
    }

    /// The text as a person sees it, scrolled-off lines included.
    fn text(&mut self) -> String {
        let screen = self.parser.screen_mut();
        let (rows, cols) = (screen.size().0.get(), screen.size().1.get());
        let above = screen.scrollback_len();
        let end = above + usize::from(rows);
        let mut out = String::new();
        let mut at = 0;
        while at < end {
            let back = above.saturating_sub(at);
            screen.set_scrollback(back);
            let first = above - back;
            let lines: Vec<String> = screen.rows(0, cols).collect();
            for (i, line) in lines.iter().enumerate().skip(at - first) {
                let wrapped = u16::try_from(i).is_ok_and(|i| screen.row_wrapped(i));
                out.push_str(if wrapped { line } else { line.trim_end() });
                if !wrapped {
                    out.push('\n');
                }
            }
            at = first + usize::from(rows);
        }
        screen.set_scrollback(0);
        out.trim_end().to_string()
    }

    /// Where the program stopped: the lines up to the cursor's, and whether
    /// the cursor stands behind that line's text.
    fn at_cursor(&self) -> (Vec<String>, bool) {
        let screen = self.parser.screen();
        let (row, col) = screen.cursor_position();
        let cols = screen.size().1.get();
        let mut lines: Vec<String> = screen
            .rows(0, cols)
            .take(usize::from(row) + 1)
            .map(|l| l.trim_end().to_string())
            .collect();
        let width = lines.last().map_or(0, |l| l.chars().count());
        if lines.len() > 12 {
            lines.drain(..lines.len() - 12);
        }
        (lines, usize::from(col) >= width)
    }

    fn look(&self, kind: Kind) -> Option<String> {
        if kind == Kind::Shell || self.ended || self.answered {
            return None;
        }
        let quiet = self.last_output.elapsed();
        let (lines, behind) = self.at_cursor();
        let found = prompt::waits_at(&lines, behind, quiet);
        if quiet < QUIET {
            // Redrawn, it may well be the same question.
            return self.waiting.clone().filter(|w| found.as_ref() == Some(w));
        }
        found
    }
}

impl Term {
    fn info(&self) -> Info {
        let s = hold(&self.screen);
        Info {
            id: self.id.clone(),
            kind: self.kind,
            session: self.session.clone(),
            title: self.title.clone(),
            reason: self.reason.clone(),
            cmd: self.cmd.clone(),
            cwd: self.cwd.clone(),
            running: !s.ended,
            exit: s.exit,
            stopped: self.stopped.load(Ordering::Relaxed),
            started: self.started,
            waiting: s.waiting.clone(),
        }
    }

    fn text(&self, keep: usize) -> String {
        let text = hold(&self.screen).text();
        if text.len() <= keep {
            return text;
        }
        let mut cut = text.len() - keep;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        let from = text[cut..].find('\n').map_or(cut, |i| cut + i + 1);
        format!("…[earlier output cut]\n{}", &text[from..])
    }

    fn stop(&self) {
        if hold(&self.screen).ended {
            return;
        }
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(pid) = self.pid {
            process::kill_tree(pid);
        }
        let _ = hold(&self.killer).kill();
    }
}

#[derive(Default)]
struct List {
    seq: u64,
    terms: BTreeMap<u64, Arc<Term>>,
}

pub struct Terminals {
    list: Mutex<List>,
    bus: broadcast::Sender<Event>,
}

/// The app's terminals.
pub fn terminals() -> &'static Terminals {
    static ALL: OnceLock<Terminals> = OnceLock::new();
    ALL.get_or_init(|| Terminals {
        list: Mutex::default(),
        bus: broadcast::channel(1024).0,
    })
}

#[must_use]
pub fn is_terminal_id(id: &str) -> bool {
    number(id).is_some()
}

fn number(id: &str) -> Option<u64> {
    id.trim().strip_prefix("tm-")?.parse().ok()
}

/// The person's shell, or the one that runs `cmd` and may ask things, which
/// the shell agents use elsewhere is told never to do.
fn program(kind: Kind, cmd: Option<&str>) -> CommandBuilder {
    let (program, args): (String, Vec<&str>) = if cfg!(windows) {
        let found = if process::which("pwsh").is_some() {
            "pwsh"
        } else {
            "powershell"
        };
        let args = match (cmd, kind) {
            (None, _) => vec!["-NoLogo"],
            (Some(_), Kind::Setup) => {
                vec!["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"]
            }
            (Some(_), _) => vec!["-NoProfile", "-Command"],
        };
        (found.into(), args)
    } else if cmd.is_some() {
        ("sh".into(), vec!["-c"])
    } else {
        let own = std::env::var("SHELL").ok().filter(|s| !s.is_empty());
        (own.unwrap_or_else(|| "sh".into()), vec!["-l"])
    };
    let mut c = CommandBuilder::new(program);
    c.args(args);
    if let Some(cmd) = cmd {
        c.arg(cmd);
    }
    c
}

impl Terminals {
    fn find(&self, id: &str) -> Option<Arc<Term>> {
        hold(&self.list).terms.get(&number(id)?).cloned()
    }

    fn all(&self) -> Vec<Arc<Term>> {
        hold(&self.list).terms.values().cloned().collect()
    }

    fn tell(&self, e: Event) {
        let _ = self.bus.send(e);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.bus.subscribe()
    }

    /// Starts one. Returns once the program runs.
    pub fn open(&'static self, spec: Spec) -> std::io::Result<Info> {
        let other = |e: anyhow::Error| std::io::Error::other(e.to_string());
        let running = self.all().iter().filter(|t| t.info().running).count();
        if running >= MAX_RUNNING {
            return Err(std::io::Error::other(format!(
                "{running} terminals are already open; close one first"
            )));
        }
        let mut cmd = program(spec.kind, spec.cmd.as_deref());
        if let Env::Only(vars) = &spec.env {
            cmd.env_clear();
            for (k, v) in vars {
                cmd.env(k, v);
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.cwd(&spec.cwd);
        let pair = portable_pty::native_pty_system()
            .openpty(PtySize {
                rows: ROWS,
                cols: COLS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(other)?;
        let mut reader = pair.master.try_clone_reader().map_err(other)?;
        let mut writer = pair.master.take_writer().map_err(other)?;
        let mut child = pair.slave.spawn_command(cmd).map_err(other)?;
        drop(pair.slave);
        let pid = child.process_id();
        if let Some(pid) = pid {
            process::adopt_pid(pid);
        }

        // Written by a thread of its own, in the order it was typed: a
        // program that does not read would hold up the caller.
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("parzi-term-in".into())
            .spawn(move || {
                while let Ok(bytes) = typed.recv() {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;

        let number = {
            let mut list = hold(&self.list);
            list.seq += 1;
            list.seq
        };
        let term = Arc::new(Term {
            id: format!("tm-{number}"),
            kind: spec.kind,
            session: spec.session,
            title: spec.title,
            reason: spec.reason,
            cmd: spec.cmd.unwrap_or_default(),
            cwd: spec.cwd.display().to_string(),
            started: parzi_core::now_ms_i64(),
            pid,
            screen: Mutex::new(Screen::new()),
            input,
            master: Mutex::new(Some(pair.master)),
            killer: Mutex::new(child.clone_killer()),
            stopped: AtomicBool::new(false),
            told: AtomicBool::new(false),
        });
        hold(&self.list).terms.insert(number, term.clone());
        self.tell(Event::Changed(term.info()));

        let shown = term.clone();
        let reading = std::thread::Builder::new()
            .name("parzi-term-out".into())
            .spawn(move || {
                let mut buf = [0u8; 16 * 1024];
                let mut asked = !cfg!(windows);
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut chunk = buf[..n].to_vec();
                    if !asked {
                        if let Some(at) = find(&chunk, CURSOR_QUERY) {
                            asked = true;
                            chunk.drain(at..at + CURSOR_QUERY.len());
                            let _ = shown.input.send(CURSOR_ANSWER.to_vec());
                        }
                    }
                    if !chunk.is_empty() {
                        hold(&shown.screen).take(&chunk);
                        self.tell(Event::Output(shown.id.clone()));
                    }
                }
            })?;

        let watched = term.clone();
        std::thread::Builder::new()
            .name("parzi-term".into())
            .spawn(move || {
                let exit = loop {
                    match child.try_wait() {
                        Ok(None) => {}
                        Ok(Some(status)) => break i32::try_from(status.exit_code()).ok(),
                        Err(_) => break None,
                    }
                    self.watch(&watched);
                    std::thread::sleep(TICK);
                };
                let since = Instant::now();
                while since.elapsed() < DRAIN_MAX
                    && hold(&watched.screen).last_output.elapsed() < DRAIN_QUIET
                {
                    std::thread::sleep(Duration::from_millis(30));
                }
                // On Windows the output only ends with the terminal itself.
                drop(hold(&watched.master).take());
                while !reading.is_finished() && since.elapsed() < DRAIN_MAX {
                    std::thread::sleep(Duration::from_millis(20));
                }
                {
                    let mut s = hold(&watched.screen);
                    s.exit = exit;
                    s.ended = true;
                    s.waiting = None;
                }
                self.tell(Event::Changed(watched.info()));
                self.prune();
            })?;
        Ok(term.info())
    }

    /// Notices when a program has stopped to ask the person something, and
    /// when it goes on.
    fn watch(&self, term: &Term) {
        let changed = {
            let mut s = hold(&term.screen);
            let now = s.look(term.kind);
            let changed = now != s.waiting;
            s.waiting = now;
            changed
        };
        if changed {
            self.tell(Event::Changed(term.info()));
        }
    }

    fn prune(&self) {
        let finished: Vec<u64> = self
            .all()
            .iter()
            .filter(|t| !t.info().running)
            .filter_map(|t| number(&t.id))
            .collect();
        for n in finished.iter().rev().skip(KEEP_FINISHED) {
            if let Some(t) = hold(&self.list).terms.remove(n) {
                self.tell(Event::Closed(t.id.clone()));
            }
        }
    }

    pub fn list(&self) -> Vec<Info> {
        self.all().iter().map(|t| t.info()).collect()
    }

    pub fn info(&self, id: &str) -> Option<Info> {
        self.find(id).map(|t| t.info())
    }

    pub fn read(&self, id: &str, from: u64) -> Option<Chunk> {
        let t = self.find(id)?;
        let chunk = hold(&t.screen).since(from);
        Some(chunk)
    }

    /// The last `keep` characters or so of its text, whole lines.
    pub fn text(&self, id: &str, keep: usize) -> Option<String> {
        self.find(id).map(|t| t.text(keep))
    }

    /// Passes on what the person typed.
    pub fn write(&self, id: &str, text: &str) -> bool {
        let Some(t) = self.find(id) else {
            return false;
        };
        if text.contains(['\r', '\n']) {
            let went_on = {
                let mut s = hold(&t.screen);
                s.answered = true;
                s.waiting.take().is_some()
            };
            if went_on {
                self.tell(Event::Changed(t.info()));
            }
        }
        t.input.send(text.as_bytes().to_vec()).is_ok()
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) {
        let Some(t) = self.find(id) else {
            return;
        };
        let (rows, cols) = (dim(rows.min(400), 2), dim(cols.min(1000), 10));
        {
            let mut s = hold(&t.screen);
            if s.parser.screen().size() == (rows, cols) {
                return;
            }
            s.parser.set_size(rows, cols);
        }
        let master = hold(&t.master);
        if let Some(m) = master.as_ref() {
            let _ = m.resize(PtySize {
                rows: rows.get(),
                cols: cols.get(),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    /// Stops the program; what it showed can still be read. Waits for the
    /// system to end it.
    pub fn stop(&self, id: &str) -> bool {
        match self.find(id) {
            Some(t) if t.info().running => {
                t.stop();
                true
            }
            _ => false,
        }
    }

    /// Stops it if it still runs, and forgets it.
    pub fn close(&self, id: &str) {
        if let Some(t) = self.find(id) {
            t.stop();
            if let Some(n) = number(id) {
                hold(&self.list).terms.remove(&n);
            }
            self.tell(Event::Closed(t.id.clone()));
        }
    }

    /// A session's terminals go with it.
    pub fn close_session(&self, session: &str) {
        for t in self.all() {
            if t.session.as_deref() == Some(session) {
                self.close(&t.id);
            }
        }
    }

    /// Waits until the program ends, or `for_` is over, also when its
    /// terminal is closed meanwhile. The text is what it showed, as `text`
    /// gives it.
    pub async fn ended(&self, id: &str, for_: Duration, keep: usize) -> Option<(Info, String)> {
        let until = tokio::time::Instant::now() + for_;
        let t = self.find(id)?;
        loop {
            let info = t.info();
            if !info.running || tokio::time::Instant::now() >= until {
                return Some((info, t.text(keep)));
            }
            tokio::time::sleep(TICK).await;
        }
    }

    /// The agent has been given how it ended.
    pub fn mark_told(&self, id: &str) {
        if let Some(t) = self.find(id) {
            t.told.store(true, Ordering::Relaxed);
        }
    }

    pub fn told(&self, id: &str) -> bool {
        self.find(id).is_none_or(|t| t.told.load(Ordering::Relaxed))
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests;
