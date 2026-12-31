mod harness;
mod launch;
pub use launch::ContextParts;
mod queue;
mod wake;

pub(crate) use queue::{
    forget_agent_sessions, set_run_note, set_run_session, take_catch_up, VendorSession,
};
pub use queue::{run_note, run_session, BUDGET_NOTE};

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parzi_core::config::ParziConfig;
use parzi_core::error::Result;
use parzi_core::store::{SessionMeta, SessionStatus, SessionStore};
use tokio::sync::{broadcast, Mutex, Notify};
use tokio_util::sync::CancellationToken;

use crate::handler::{HarnessBridge, RunEvent, RunEventBus};
use crate::mcp::McpManager;
use crate::mcp_host::McpHost;
use crate::status::{roster_source, ProviderSource, StatusBoard};

use queue::{clear_queued, Pump, QueuedRun};

const BUS_CAPACITY: usize = 4_096;

static HEADLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_headless() {
    HEADLESS.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn headless() -> bool {
    HEADLESS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn normalize_effort(effort: &str) -> String {
    match effort.trim() {
        e @ ("minimal" | "low" | "medium" | "high" | "extra" | "ultra" | "xhigh" | "max") => {
            e.to_string()
        }
        _ => "medium".to_string(),
    }
}

struct Handle {
    id: u64,
    cancel: CancellationToken,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Handle {
    fn finished(&self) -> bool {
        self.task
            .as_ref()
            .is_some_and(tokio::task::JoinHandle::is_finished)
    }
}

fn next_run_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

type ReadMarks = Arc<std::sync::Mutex<HashMap<String, usize>>>;

pub(crate) type HostApprover = Arc<std::sync::RwLock<Option<Arc<dyn crate::tools::Approver>>>>;

pub(crate) struct SessionSlot {
    handles: Arc<Mutex<HashMap<String, Handle>>>,
    marks: ReadMarks,
    sid: String,
    id: u64,
}

impl SessionSlot {
    pub(crate) fn read_mark(&self) -> Option<usize> {
        self.marks.lock().ok()?.get(&self.sid).copied()
    }

    pub(crate) fn set_read_mark(&self, at: usize) {
        if let Ok(mut m) = self.marks.lock() {
            m.insert(self.sid.clone(), at);
        }
    }

    pub(crate) async fn last_look<L, Q>(&self, look: L, on_quiet: Q) -> (Vec<String>, usize)
    where
        L: FnOnce() -> (Vec<String>, usize),
        Q: FnOnce(),
    {
        let mut h = self.handles.lock().await;
        let (fresh, upto) = look();
        self.set_read_mark(upto);
        if fresh.is_empty() {
            on_quiet();
            if h.get(&self.sid).is_some_and(|x| x.id == self.id) {
                h.remove(&self.sid);
            }
        }
        (fresh, upto)
    }

    pub(crate) async fn release<S: FnOnce()>(&self, settle: S) {
        let mut h = self.handles.lock().await;
        settle();
        if h.get(&self.sid).is_some_and(|x| x.id == self.id) {
            h.remove(&self.sid);
        }
    }
}

pub struct Orchestrator {
    cfg: std::sync::Arc<std::sync::RwLock<ParziConfig>>,
    store: SessionStore,
    mcp: Arc<McpManager>,
    handles: Arc<Mutex<HashMap<String, Handle>>>,
    queue: Arc<Mutex<VecDeque<QueuedRun>>>,
    notify: Arc<Notify>,
    source: ProviderSource,
    status: Arc<StatusBoard>,
    tools_server: Arc<tokio::sync::OnceCell<Option<Arc<McpHost>>>>,
    bus: RunEventBus,
    marks: ReadMarks,
    asker: Arc<Mutex<Option<Arc<dyn crate::tools::Asker>>>>,
    approver: HostApprover,
    shells: Arc<std::sync::Mutex<HashMap<String, Arc<crate::shell::ShellRegistry>>>>,
    wakes: wake::Wakes,
}

impl Orchestrator {
    pub fn new(cfg: ParziConfig, store: SessionStore) -> Self {
        let mcp = Arc::new(McpManager::new(
            cfg.mcp.servers.clone(),
            cfg.orchestrator.mcp_idle_kill_secs,
        ));
        let (bus, _) = broadcast::channel(BUS_CAPACITY);
        Self {
            cfg: std::sync::Arc::new(std::sync::RwLock::new(cfg)),
            store,
            mcp,
            handles: Arc::new(Mutex::new(HashMap::new())),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            notify: Arc::new(Notify::new()),
            source: roster_source(),
            status: Arc::new(StatusBoard::load()),
            tools_server: Arc::new(tokio::sync::OnceCell::new()),
            bus,
            marks: ReadMarks::default(),
            asker: Arc::new(Mutex::new(None)),
            approver: HostApprover::default(),
            shells: Arc::new(std::sync::Mutex::new(HashMap::new())),
            wakes: wake::Wakes::default(),
        }
    }

    pub fn set_approver(&self, approver: Arc<dyn crate::tools::Approver>) {
        if let Ok(mut a) = self.approver.write() {
            *a = Some(approver);
        }
    }

    pub fn set_asker(&self, asker: Arc<dyn crate::tools::Asker>) {
        *self.asker.blocking_lock() = Some(asker);
    }

    pub async fn install_asker(&self, asker: Arc<dyn crate::tools::Asker>) {
        *self.asker.lock().await = Some(asker);
    }

    pub fn shell_jobs(&self, sid: &str) -> Vec<crate::shell::ShellJob> {
        let reg = self.shells.lock().ok().and_then(|m| m.get(sid).cloned());
        reg.map(|r| r.jobs()).unwrap_or_default()
    }

    pub fn shell_hosts(&self, sid: &str) -> Vec<crate::shell::HostJob> {
        let reg = self.shells.lock().ok().and_then(|m| m.get(sid).cloned());
        match reg {
            Some(r) => r.hosts(),
            None => crate::shell::ShellRegistry::hosts_saved(sid),
        }
    }

    pub fn shell_kill(&self, sid: &str, id: &str) -> bool {
        let reg = self.shells.lock().ok().and_then(|m| m.get(sid).cloned());
        reg.is_some_and(|r| r.kill(id))
    }

    /// Everything any session waits for.
    pub fn waits(&self) -> Vec<crate::waits::WaitView> {
        crate::waits::all()
    }

    pub async fn stop_wait(&self, id: &str) -> bool {
        self.pump_parts().stop_waiting(id).await
    }

    /// Goes on with what sessions waited for when Parzi closed.
    pub async fn resume_waits(&self) {
        let p = self.pump_parts();
        for m in self.store.list().unwrap_or_default() {
            for w in crate::waits::saved(&m.id) {
                drop(p.watch_on(w, None));
            }
        }
    }

    pub fn drop_shells(&self, id: &str) {
        crate::waits::end_all(id);
        let reg = self.shells.lock().map(|mut m| m.remove(id)).unwrap_or(None);
        if let Some(reg) = reg {
            reg.kill_all();
        }
        crate::terminal::terminals().close_session(id);
    }

    #[must_use]
    pub fn with_source(mut self, source: ProviderSource) -> Self {
        self.source = source;
        self
    }

    #[must_use]
    pub fn with_status(mut self, status: Arc<StatusBoard>) -> Self {
        self.status = status;
        self
    }

    fn pump_parts(&self) -> Pump {
        Pump {
            queue: self.queue.clone(),
            notify: self.notify.clone(),
            cfg: self.cfg.clone(),
            source: self.source.clone(),
            mcp: self.mcp.clone(),
            store: self.store.clone(),
            handles: self.handles.clone(),
            status: self.status.clone(),
            tools_server: self.tools_server.clone(),
            bus: self.bus.clone(),
            marks: self.marks.clone(),
            asker: self.asker.clone(),
            approver: self.approver.clone(),
            shells: self.shells.clone(),
            wakes: self.wakes.clone(),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<(String, RunEvent)> {
        self.bus.subscribe()
    }

    pub fn store(&self) -> &SessionStore {
        &self.store
    }

    pub fn config(&self) -> ParziConfig {
        self.cfg.read().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn mcp(&self) -> &Arc<McpManager> {
        &self.mcp
    }

    pub async fn apply_config(&self, cfg: ParziConfig) {
        self.mcp.set_configs(cfg.mcp.servers.clone()).await;
        if let Ok(mut w) = self.cfg.write() {
            *w = cfg;
        }
    }

    pub fn recover(&self) -> Result<usize> {
        let mut cut = vec![];
        for m in self.store.list()? {
            if m.status == SessionStatus::Active {
                self.store.set_status(&m.id, SessionStatus::Idle)?;
                let outcome = parzi_core::store::RunOutcome::bare(
                    parzi_core::store::RunEndKind::Interrupted,
                    parzi_core::now_ms(),
                );
                if let Err(e) = self.store.set_last_run(&m.id, outcome, None) {
                    tracing::warn!("run outcome of {} not kept: {e}", m.id);
                }
                cut.push(m.id);
            }
        }
        Ok(cut.len())
    }

    pub fn provider_statuses(&self) -> Vec<parzi_providers::ProviderStatus> {
        self.with_gates(self.status.all())
    }

    /// Reads each signed-in agent's plan limits from its own source (what its `/usage` or
    /// `/status` shows), without a full status check, and returns the board.
    pub async fn refresh_usage(&self) -> Vec<parzi_providers::ProviderStatus> {
        let cfg = self.config();
        let ready: Vec<String> = self
            .status
            .all()
            .into_iter()
            .filter(|s| s.state == parzi_providers::State::Ready)
            .map(|s| s.provider)
            .collect();
        let reads = ready.into_iter().filter_map(|id| {
            let provider = (self.source)(&id, &cfg)?;
            Some(async move { (id, provider.usage().await) })
        });
        for (id, windows) in futures_util::future::join_all(reads).await {
            if let Some(w) = windows {
                self.status.set_usage(&id, w);
            }
        }
        self.with_gates(self.status.all())
    }

    pub async fn refresh_providers(&self, ids: &[String]) -> Vec<parzi_providers::ProviderStatus> {
        let cfg = self.config();
        let all = self.status.refresh(&cfg, ids, &self.source).await;
        self.with_gates(all)
    }

    fn with_gates(
        &self,
        mut all: Vec<parzi_providers::ProviderStatus>,
    ) -> Vec<parzi_providers::ProviderStatus> {
        let cfg = self.config();
        for s in &mut all {
            if let Some(p) = (self.source)(&s.provider, &cfg) {
                s.gated = p.gated();
            }
        }
        all
    }

    /// Answers the plan an agent proposed: a yes saves it as the session's plan; either way the
    /// proposal is cleared. The window then sends the person's answer as their next message.
    pub fn answer_proposal(&self, id: &str, accept: bool) -> Result<SessionMeta> {
        let meta = self.store.get(id)?;
        let Some(plan) = meta.proposal else {
            return Ok(meta);
        };
        self.store.set_proposal(id, None)?;
        if accept {
            self.store.set_plan(id, Some(plan))?;
        }
        self.store.get(id)
    }

    /// Moves a session to another folder (a project, or a branch's worktree) and project while
    /// it is not running.
    pub async fn set_environment(
        &self,
        id: &str,
        cwd: &str,
        project: Option<&str>,
    ) -> Result<SessionMeta> {
        let running = self
            .handles
            .lock()
            .await
            .get(id)
            .is_some_and(|h| !h.finished());
        let before = self.store.get(id)?;
        if running || before.status == SessionStatus::Queued {
            return Err(parzi_core::ParziError::Validation(
                "stop the session's run before moving it".into(),
            ));
        }
        let cwd = cwd.trim();
        if !cwd.is_empty() {
            let (new, old) = (std::path::Path::new(cwd), std::path::Path::new(&before.cwd));
            if !new.is_dir() {
                return Err(parzi_core::ParziError::Validation(format!(
                    "no folder at {cwd}"
                )));
            }
            let same = !before.cwd.trim().is_empty()
                && parzi_core::brain::inside(new, old)
                && parzi_core::brain::inside(old, new);
            if !same {
                self.store.set_cwd(id, cwd)?;
                forget_agent_sessions(id);
            }
        }
        if let Some(p) = project.map(str::trim).filter(|p| !p.is_empty()) {
            self.store.set_project(id, p)?;
        }
        self.store.get(id)
    }

    pub async fn kill(&self, id: &str) -> Result<()> {
        if crate::waits::end_all(id) {
            self.pump_parts().show_waits(id);
        }
        let stopping = self.handles.lock().await.get_mut(id).map(|h| {
            h.cancel.cancel();
            (h.id, h.task.take())
        });
        if let Some((run, task)) = stopping {
            let mut alive = true;
            if let Some(task) = task {
                let by = tokio::time::Instant::now()
                    + parzi_providers::process::STOP_GRACE
                    + std::time::Duration::from_secs(2);
                while !task.is_finished() && tokio::time::Instant::now() < by {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                alive = !task.is_finished();
                task.abort();
            }
            {
                let mut h = self.handles.lock().await;
                if h.get(id).is_some_and(|x| x.id == run) {
                    h.remove(id);
                }
            }
            if alive {
                let _ = self
                    .bus
                    .send((id.to_string(), RunEvent::Error("cancelled".into())));
            }
        }
        self.queue.lock().await.retain(|q| q.session_id != id);
        clear_queued(id);
        self.store.set_status(id, SessionStatus::Killed)?;
        self.notify.notify_one();
        Ok(())
    }

    pub fn rewind(&self, id: &str, nth: usize) -> Result<SessionMeta> {
        self.store.rewind(id, nth)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<SessionMeta> {
        self.store.set_pinned(id, pinned)?;
        self.store.get(id)
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let title = parzi_core::text::fold(title);
        if title.is_empty() {
            return Err(parzi_core::ParziError::Store("title is required".into()));
        }
        self.store.set_title(id, &title)
    }

    pub async fn delete_thread(&self, id: &str) -> Result<usize> {
        let all = self.store.list()?;
        self.store.get(id)?;
        for sid in parzi_core::store::subtree_ids(&all, id) {
            let _ = self.kill(&sid).await;
            self.drop_shells(&sid);
        }
        self.store.delete_thread(id)
    }

    pub fn purge_finished(&self) -> Result<usize> {
        let gone = self.store.purge_finished_ids()?;
        for sid in &gone {
            self.drop_shells(sid);
        }
        Ok(gone.len())
    }

    pub fn harness(&self) -> Arc<dyn HarnessBridge> {
        Arc::new(self.pump_parts())
    }
}
