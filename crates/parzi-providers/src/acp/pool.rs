//! Agents kept running between turns: warm ones no turn has used yet, and
//! live ones that still hold a conversation.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::mpsc;

use crate::jsonrpc::{Incoming, Peer};
use crate::process::Proc;

const WARM_FOR: Duration = Duration::from_secs(15 * 60);
/// One started in a folder, for a message being written there.
const WARM_IN_FOLDER_FOR: Duration = Duration::from_secs(3 * 60);

pub(super) static WARMING: AtomicBool = AtomicBool::new(false);

pub(super) struct Conn {
    pub(super) proc: Proc,
    pub(super) peer: Arc<Peer>,
    pub(super) incoming: mpsc::UnboundedReceiver<Incoming>,
    pub(super) init: Value,
}

struct Spare {
    id: u64,
    program: PathBuf,
    /// The folder it started in, when it only serves that one.
    folder: Option<PathBuf>,
    conn: Conn,
}

impl Spare {
    fn fits(&self, program: &Path, folder: &Path) -> bool {
        self.program == program && self.folder.as_deref().is_none_or(|f| f == folder)
    }
}

static WARM: Mutex<Vec<Spare>> = Mutex::new(Vec::new());
static WARM_ID: AtomicU64 = AtomicU64::new(0);

pub(super) fn is_warm(program: &Path, folder: Option<&Path>) -> bool {
    WARM.lock().is_ok_and(|warm| {
        warm.iter()
            .any(|s| s.program == program && s.folder.as_deref() == folder)
    })
}

pub(super) fn take_warm(program: &Path, folder: &Path) -> Option<Conn> {
    let mut warm = WARM.lock().ok()?;
    while let Some(i) = warm.iter().position(|s| s.fits(program, folder)) {
        let mut conn = warm.remove(i).conn;
        if !matches!(conn.proc.child.try_wait(), Ok(None)) {
            continue;
        }
        if conn.incoming.is_closed() {
            continue;
        }
        let mut asked = false;
        while let Ok(msg) = conn.incoming.try_recv() {
            asked |= matches!(msg, Incoming::Request { .. });
        }
        if !asked {
            return Some(conn);
        }
    }
    None
}

pub(super) struct Live {
    pub(super) id: u64,
    pub(super) program: PathBuf,
    pub(super) sid: String,
    pub(super) cwd: PathBuf,
    pub(super) tools: Option<String>,
    pub(super) model: Option<String>,
    pub(super) session: Value,
    pub(super) commands: Vec<String>,
    pub(super) conn: Conn,
}

#[derive(Default)]
pub(super) struct Opened {
    pub(super) sid: String,
    pub(super) session: Value,
    pub(super) commands: Vec<String>,
    pub(super) stalled: bool,
    /// The message went out: from here on the agent may have done something.
    pub(super) prompted: bool,
    /// The turn was stopped and the agent answered the cancel: it is idle and
    /// still holds the conversation, so the next turn can use it as it is.
    pub(super) stop_answered: bool,
}

pub(super) struct Reused {
    pub(super) sid: String,
    pub(super) session: Value,
    pub(super) model: Option<String>,
    pub(super) commands: Vec<String>,
}

pub(super) static LIVE: Mutex<Vec<Live>> = Mutex::new(Vec::new());
const LIVE_FOR: Duration = Duration::from_secs(10 * 60);
/// How long the last one used of a slow agent stays: reading a long answer takes more than ten
/// minutes, and starting over costs the next message most of a minute.
const SLOW_LIVE_FOR: Duration = Duration::from_secs(60 * 60);
const LIVE_MAX: usize = 4;

pub(super) fn is_live(program: &Path, sid: &str) -> bool {
    LIVE.lock()
        .is_ok_and(|live| live.iter().any(|l| l.program == program && l.sid == sid))
}

pub(super) fn take_live(
    program: &Path,
    sid: &str,
    cwd: &Path,
    tools: Option<&str>,
) -> Option<Live> {
    let mut live = LIVE.lock().ok()?;
    let i = live.iter().position(|l| {
        l.program == program && l.sid == sid && l.cwd == cwd && l.tools.as_deref() == tools
    })?;
    let mut l = live.remove(i);
    drop(live);
    if !matches!(l.conn.proc.child.try_wait(), Ok(None)) {
        return None;
    }
    if l.conn.incoming.is_closed() {
        return None;
    }
    let mut asked = false;
    while let Ok(msg) = l.conn.incoming.try_recv() {
        asked |= matches!(msg, Incoming::Request { .. });
    }
    (!asked).then_some(l)
}

/// Parked agents keep the environment they started with, so they go when what
/// an agent may bill changes.
pub fn drop_parked() {
    if let Ok(mut live) = LIVE.lock() {
        live.clear();
    }
    if let Ok(mut warm) = WARM.lock() {
        warm.clear();
    }
}

pub fn drop_live_in(cwd: &Path) -> usize {
    let Ok(mut live) = LIVE.lock() else {
        return 0;
    };
    let before = live.len();
    live.retain(|l| l.cwd != cwd);
    before - live.len()
}

pub(super) fn park_live(mut l: Live, slow: bool) {
    l.id = WARM_ID.fetch_add(1, Ordering::Relaxed);
    let id = l.id;
    let Ok(mut live) = LIVE.lock() else {
        return;
    };
    live.push(l);
    while live.len() > LIVE_MAX {
        live.remove(0);
    }
    drop(live);
    tokio::spawn(async move {
        let mut idle = Duration::ZERO;
        let stale = loop {
            tokio::time::sleep(LIVE_FOR).await;
            idle += LIVE_FOR;
            let Ok(mut live) = LIVE.lock() else {
                return;
            };
            let Some(i) = live.iter().position(|l| l.id == id) else {
                return;
            };
            let last = !live[i + 1..].iter().any(|l| l.program == live[i].program);
            if !(slow && last && idle < SLOW_LIVE_FOR) {
                break live.remove(i);
            }
        };
        let mut l = stale;
        l.conn.proc.kill().await;
    });
}

pub(super) fn can_resume(init: &Value) -> bool {
    init.pointer("/agentCapabilities/sessionCapabilities/resume")
        .is_some_and(|v| !v.is_null())
        || init
            .pointer("/agentCapabilities/loadSession")
            .and_then(Value::as_bool)
            == Some(true)
}

/// A conversation update replayed by session/load: what was said and done
/// before. The commands list and the like still count.
pub(super) fn is_replay(m: &Incoming) -> bool {
    let Incoming::Notification { method, params } = m else {
        return false;
    };
    method == "session/update"
        && matches!(
            params
                .pointer("/update/sessionUpdate")
                .and_then(Value::as_str),
            Some(
                "user_message_chunk"
                    | "agent_message_chunk"
                    | "agent_thought_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "plan"
            )
        )
}

/// Keeps a spare. There is one at a time of those that serve a single folder.
pub(super) fn park(program: PathBuf, folder: Option<PathBuf>, conn: Conn) {
    let id = WARM_ID.fetch_add(1, Ordering::Relaxed);
    let Ok(mut warm) = WARM.lock() else {
        return;
    };
    let keep = if folder.is_some() {
        warm.retain(|s| s.folder.is_none());
        WARM_IN_FOLDER_FOR
    } else {
        WARM_FOR
    };
    warm.push(Spare {
        id,
        program,
        folder,
        conn,
    });
    drop(warm);
    tokio::spawn(async move {
        tokio::time::sleep(keep).await;
        let stale = WARM.lock().ok().and_then(|mut warm| {
            let i = warm.iter().position(|s| s.id == id)?;
            Some(warm.remove(i).conn)
        });
        if let Some(mut conn) = stale {
            conn.proc.kill().await;
        }
    });
}
