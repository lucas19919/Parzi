use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use parzi_runtime::desk::GuiFile;
use parzi_runtime::tools::{humanize_tool_call, ToolCallInfo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use super::{CONSENT_FOR, NO_TAB, PENDING_FOR};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSnap {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
}

impl TabSnap {
    pub(super) fn page(&self) -> bool {
        self.kind == "browser"
    }
}

struct Opened {
    rev: u64,
    tab: TabSnap,
    at: Instant,
}

#[derive(Default)]
struct DeskState {
    rev: u64,
    tabs: Vec<TabSnap>,
    active: String,
    pending: Vec<Opened>,
    current: HashMap<String, String>,
}

pub struct Desk {
    state: Mutex<DeskState>,
    pub(super) token: String,
    pub(super) instance: String,
    pub(super) started: u64,
    pub(super) events: broadcast::Sender<Value>,
    approvals: Mutex<BTreeMap<String, Value>>,
    consents: Mutex<HashMap<String, Instant>>,
    pub(super) dialogs: tokio::sync::Mutex<()>,
    /// Questions sent to the window, waiting for its answer.
    pub(super) calls: Mutex<HashMap<String, tokio::sync::oneshot::Sender<Value>>>,
}

pub(super) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Desk {
    fn default() -> Self {
        Self::new()
    }
}

impl Desk {
    #[must_use]
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(512);
        Self {
            state: Mutex::default(),
            token: uuid::Uuid::new_v4().simple().to_string(),
            instance: uuid::Uuid::new_v4().simple().to_string(),
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            events,
            approvals: Mutex::default(),
            consents: Mutex::default(),
            dialogs: tokio::sync::Mutex::new(()),
            calls: Mutex::default(),
        }
    }

    pub(super) fn file(&self, port: u16) -> GuiFile {
        GuiFile {
            port,
            token: self.token.clone(),
            pid: std::process::id(),
            started: self.started,
            instance: self.instance.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    pub fn sync(&self, tabs: Vec<TabSnap>, rev: u64, active: String) {
        let mut st = locked(&self.state);
        st.pending.retain(|p| {
            p.rev > rev && p.at.elapsed() < PENDING_FOR && !tabs.iter().any(|t| t.id == p.tab.id)
        });
        let mut next = tabs;
        for p in &st.pending {
            next.push(p.tab.clone());
        }
        let changed = next != st.tabs || active != st.active;
        st.rev = st.rev.max(rev);
        st.tabs = next;
        st.active = active;
        let alive: Vec<String> = st.tabs.iter().map(|t| t.id.clone()).collect();
        st.current.retain(|_, id| alive.contains(id));
        if changed {
            let _ = self.events.send(json!({
                "kind": "tabs",
                "active": st.active,
                "tabs": st.tabs,
            }));
        }
    }

    pub(super) fn record_open(&self, tab: TabSnap, focus: bool) -> u64 {
        let mut st = locked(&self.state);
        st.rev += 1;
        let rev = st.rev;
        if focus {
            st.active.clone_from(&tab.id);
        }
        if !tab.session_id.is_empty() {
            st.current.insert(tab.session_id.clone(), tab.id.clone());
        }
        st.tabs.push(tab.clone());
        st.pending.push(Opened {
            rev,
            tab,
            at: Instant::now(),
        });
        rev
    }

    pub(super) fn page_with_url(&self, url: &str) -> Option<String> {
        locked(&self.state)
            .tabs
            .iter()
            .find(|t| t.page() && t.url == url)
            .map(|t| t.id.clone())
    }

    pub(super) fn set_active(&self, id: &str) -> bool {
        let mut st = locked(&self.state);
        if !st.tabs.iter().any(|t| t.id == id) {
            return false;
        }
        st.active = id.to_string();
        true
    }

    pub(super) fn navigated(&self, id: &str, url: &str, session: &str) {
        let mut st = locked(&self.state);
        if let Some(t) = st.tabs.iter_mut().find(|t| t.id == id) {
            t.url = url.to_string();
        }
        st.current.insert(session.to_string(), id.to_string());
    }

    pub(super) fn used(&self, session: &str, id: &str) {
        if !session.is_empty() {
            locked(&self.state)
                .current
                .insert(session.to_string(), id.to_string());
        }
    }

    pub(super) fn close(&self, id: &str, session: &str) -> Result<(), String> {
        let mut st = locked(&self.state);
        let Some(tab) = st.tabs.iter().find(|t| t.id == id) else {
            return Err(format!("no tab `{id}`"));
        };
        if !session.is_empty() && tab.session_id != session {
            return Err(format!("tab `{id}` is not one of yours"));
        }
        st.tabs.retain(|t| t.id != id);
        st.pending.retain(|p| p.tab.id != id);
        st.current.retain(|_, t| t != id);
        if st.active == id {
            st.active.clear();
        }
        Ok(())
    }

    pub(super) fn find_page(&self, session: &str, tab: &str) -> Result<(TabSnap, bool), String> {
        let st = locked(&self.state);
        let page = |id: &str| st.tabs.iter().find(|t| t.id == id && t.page()).cloned();
        let picked = if tab == "active" || (tab.is_empty() && session.is_empty()) {
            page(&st.active).ok_or_else(|| {
                "the tab in front is not a page: name one with its tab id".to_string()
            })?
        } else if !tab.is_empty() {
            page(tab).ok_or_else(|| format!("no page tab `{tab}`"))?
        } else {
            st.current
                .get(session)
                .and_then(|id| page(id))
                .filter(|t| t.session_id == session)
                .or_else(|| {
                    st.tabs
                        .iter()
                        .rev()
                        .find(|t| t.page() && t.session_id == session)
                        .cloned()
                })
                .ok_or_else(|| NO_TAB.to_string())?
        };
        let foreign =
            picked.session_id.is_empty() || (!session.is_empty() && picked.session_id != session);
        Ok((picked, foreign))
    }

    pub(super) fn own_tab(&self, session: &str, tab: &str) -> Result<Option<TabSnap>, String> {
        if tab.is_empty() {
            return Ok(self.find_page(session, "").ok().map(|(t, _)| t));
        }
        match self.find_page(session, tab)? {
            (t, false) => Ok(Some(t)),
            _ => Err(format!(
                "tab `{tab}` is not one of yours: open your own with new=true"
            )),
        }
    }

    pub(super) fn tab_list(&self, session: &str, all: bool) -> Value {
        let st = locked(&self.state);
        let active_title = st
            .tabs
            .iter()
            .find(|t| t.id == st.active)
            .map(|t| t.title.clone());
        if session.is_empty() || all {
            return json!({
                "ok": true,
                "tabs": st.tabs,
                "active": st.active,
                "active_title": active_title,
            });
        }
        let own: Vec<&TabSnap> = st
            .tabs
            .iter()
            .filter(|t| t.page() && t.session_id == session)
            .collect();
        json!({ "ok": true, "tabs": own, "active_title": active_title })
    }

    pub(super) fn snapshot(&self) -> (Vec<TabSnap>, String) {
        let st = locked(&self.state);
        (st.tabs.clone(), st.active.clone())
    }

    pub(super) fn hello(&self) -> Value {
        json!({
            "ok": true,
            "app": "parzi",
            "instance": self.instance,
            "pid": std::process::id(),
            "version": env!("CARGO_PKG_VERSION"),
        })
    }

    pub fn approval_opened(&self, key: &str, call: &ToolCallInfo) {
        let row = json!({
            "key": key,
            "session": call.session,
            "name": call.name,
            "label": humanize_tool_call(&call.name, &call.args),
        });
        locked(&self.approvals).insert(key.to_string(), row.clone());
        let mut event = row;
        event["kind"] = json!("approval");
        let _ = self.events.send(event);
    }

    pub fn approval_closed(&self, key: &str) {
        let row = locked(&self.approvals).remove(key);
        if let Some(row) = row {
            let _ = self.events.send(json!({
                "kind": "approval_done",
                "key": key,
                "session": row.get("session").cloned().unwrap_or_default(),
            }));
        }
    }

    pub(super) fn approvals(&self) -> Vec<Value> {
        locked(&self.approvals).values().cloned().collect()
    }

    pub(super) fn approval_key(&self, asked: &str) -> Result<(String, Value), String> {
        let rows = locked(&self.approvals);
        let key = parzi_runtime::rpc::match_key(rows.keys(), asked)?;
        let row = rows.get(&key).cloned().unwrap_or(Value::Null);
        Ok((key, row))
    }

    pub(super) fn consented(&self, tab: &str) -> bool {
        let mut map = locked(&self.consents);
        map.retain(|_, until| *until > Instant::now());
        map.contains_key(tab)
    }

    pub(super) fn allow_for_a_while(&self, tab: &str) {
        locked(&self.consents).insert(tab.to_string(), Instant::now() + CONSENT_FOR);
    }
}
