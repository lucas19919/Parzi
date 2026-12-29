use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parzi_core::config::ParziConfig;
use parzi_core::store::SessionStore;
use parzi_core::widgets;
use parzi_providers::{PermissionDecision, PermissionGate, PermissionRequest};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::handler::{HarnessBridge, RunEvent, RunSink};
use crate::tools::{
    bool_arg, current_name, is_brain_tool, is_browser_tool, is_desk_tool, is_look_tool,
    is_models_tool, is_plan_tool, is_project_tool, is_question_tool, is_session_tool,
    is_shell_tool, is_ui_tool, is_wait_tool, window_tool_offered, ApprovalMode, Approver, Asker,
    CallNames, ToolDef, ToolExecutor,
};

pub struct ToolHostParts {
    pub session_id: String,
    pub mode: ApprovalMode,
    pub edits_auto: bool,
    pub full: bool,
    pub cfg: ParziConfig,
    pub store: SessionStore,
    pub tools: Arc<ToolExecutor>,
    pub approver: Arc<dyn Approver>,
    pub asker: Option<Arc<dyn Asker>>,
    pub shell: Arc<crate::shell::ShellRegistry>,
    pub harness: Option<Arc<dyn HarnessBridge>>,
    pub sink: RunSink,
    pub cancel: CancellationToken,
}

mod calls;
mod desk_text;
mod gate;
mod look;
mod notes;
mod paths;
mod projects;
mod relay;
mod sessions;
mod shells;
mod ui;
mod window;

use calls::{command_text, denied, fitted_name, legacy_args, refusal_text, Refusal};
use notes::execute_brain;
use paths::SECRET_FILE;

pub struct ToolHost {
    p: ToolHostParts,
    defs: tokio::sync::OnceCell<Vec<ToolDef>>,
    /// The connectors' tools this run offers, listed once.
    relay: tokio::sync::OnceCell<crate::mcp_relay::Relay>,
    /// The folder project.switch or project.create moved this session to during
    /// the turn. The shell runs there at once instead of waiting for the next turn.
    moved_to: std::sync::Mutex<Option<String>>,
    /// How the agent calls Parzi's tools, for messages that name one.
    names: CallNames,
    /// Pictures in a tool's result reach this agent's model.
    sees_results: bool,
    /// What a call puts before the agent, by call, until its result goes out.
    shown: std::sync::Mutex<HashMap<String, Vec<PathBuf>>>,
    /// Pictures for the next message, each with what it is.
    waiting: std::sync::Mutex<Vec<(String, PathBuf)>>,
}

impl ToolHost {
    pub fn new(parts: ToolHostParts) -> Self {
        Self {
            p: parts,
            defs: tokio::sync::OnceCell::new(),
            relay: tokio::sync::OnceCell::new(),
            moved_to: std::sync::Mutex::new(None),
            names: CallNames::default(),
            sees_results: false,
            shown: std::sync::Mutex::default(),
            waiting: std::sync::Mutex::default(),
        }
    }

    /// Names Parzi's tools in refusals and errors the way this agent calls
    /// them, and hands it pictures the way it can see them.
    #[must_use]
    pub fn calling_as(mut self, provider: &str) -> Self {
        self.names = CallNames::for_agent(provider);
        self.sees_results = parzi_providers::sees_tool_pictures(provider);
        self
    }

    pub(crate) fn names(&self) -> &CallNames {
        &self.names
    }

    /// Parzi runs this session's shell, so the agent's own shell tools are refused.
    pub(crate) fn offers_shell(&self) -> bool {
        self.p.tools.is_allowed("shell.exec") && !self.p.cfg.lanes.no_shell
    }

    /// Where the shell runs: the session's folder, or the one it moved to this turn.
    fn shell_home(&self) -> String {
        self.moved_to
            .lock()
            .ok()
            .and_then(|m| m.clone())
            .unwrap_or_else(|| self.p.tools.cwd.clone())
    }

    fn moved(&self, folder: &str) {
        if let Ok(mut m) = self.moved_to.lock() {
            *m = Some(folder.to_string());
        }
    }

    /// Gives this session's shell commands the address of its tool server.
    pub(crate) fn link_shell(&self, url: &str) {
        self.p.shell.set_link(Some(url.to_string()));
    }

    pub(crate) async fn defs(&self) -> Vec<ToolDef> {
        self.defs
            .get_or_init(|| async {
                let (attached, pages) = (crate::desk::attached(), crate::desk::page_tools_ready());
                let mut defs = self.p.tools.defs();
                defs.retain(|d| window_tool_offered(&d.name, attached, pages));
                let deferred = self.relay().await.deferred();
                if !deferred.is_empty() {
                    defs.extend(crate::tools::connector_defs(deferred));
                }
                defs
            })
            .await
            .clone()
    }

    pub async fn call(&self, name: &str, args: &Value) -> (bool, String) {
        let (ok, output, _) = self.call_seeing(name, args).await;
        (ok, output)
    }

    /// A call with the pictures it shows, as MCP content.
    pub(crate) async fn call_seeing(&self, name: &str, args: &Value) -> (bool, String, Vec<Value>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (ok, output) = self.call_as(&id, name, args).await;
        let pictures = self.shown_by(&id);
        (ok, output, pictures)
    }

    async fn call_as(&self, id: &str, name: &str, args: &Value) -> (bool, String) {
        let name = current_name(name);
        // app.do with no action lists the actions: app.actions in the window.
        let name = if name == "app.do"
            && args
                .get("action")
                .and_then(Value::as_str)
                .is_none_or(|a| a.trim().is_empty())
        {
            "app.actions"
        } else {
            name
        };
        let mut args = legacy_args(name, args);
        let fitted = fitted_name(name, &args).map(|(fit, note)| {
            args = fit;
            note
        });
        let args = &args;
        if name == "ui.show_file" {
            return self.show_file(args).await;
        }
        if name == "connector.tools" {
            return self.connector_tools(args).await;
        }
        if name == "connector.call" {
            let (ok, content) = self.connector_call(args).await;
            return (ok, crate::mcp_relay::text_of(&content));
        }
        if is_ui_tool(name) {
            return self.execute_ui_tool(name, args);
        }
        let guarded = async {
            let (denied, warnings) =
                crate::hooks::pre_tool(&self.p.store, &self.p.session_id, name, args).await;
            for w in warnings {
                self.p.sink.emit(RunEvent::Notice { text: w });
            }
            if let Some(reason) = denied {
                return Err(format!("blocked by a workspace hook: {reason}"));
            }
            Ok(self.execute_inner(id, name, args).await)
        };
        let (ok, mut output) = tokio::select! {
            r = guarded => match r {
                Ok(done) => done,
                Err(blocked) => return (false, blocked),
            },
            () = self.p.cancel.cancelled() => {
                return (false, "stopped: the run was cancelled".into());
            }
        };
        if let Some(note) = fitted.filter(|_| ok) {
            output.push_str(&note);
        }
        for n in crate::hooks::post_tool(&self.p.store, &self.p.session_id, name, args, ok, &output)
            .await
        {
            self.p.sink.emit(RunEvent::Notice { text: n });
        }
        (ok, output)
    }

    async fn execute_inner(&self, id: &str, name: &str, args: &Value) -> (bool, String) {
        if is_browser_tool(name) || is_desk_tool(name) {
            if !window_tool_offered(
                name,
                crate::desk::attached(),
                crate::desk::page_tools_ready(),
            ) {
                return (
                    false,
                    format!(
                        "{} needs the Parzi window, and this run has none; do it another way",
                        self.names.short(name)
                    ),
                );
            }
            let every_tab = name == "browser.tabs" && bool_arg(args, "all") == Some(true);
            let allowed = if every_tab {
                self.asked_unless_full(id, name, args).await
            } else if matches!(
                name,
                "browser.open"
                    | "browser.click"
                    | "browser.type"
                    | "browser.press"
                    | "browser.select"
                    | "browser.close"
                    | "desk.screenshot"
                    | "app.do"
                    | "app.click"
                    | "app.type"
            ) {
                self.approved(id, name, args).await
            } else {
                self.enabled(name)
            };
            if let Err(why) = allowed {
                return self.refused(name, why);
            }
            if crate::tools::is_app_tool(name) {
                return self.execute_app(id, name, args).await;
            }
            if is_desk_tool(name) {
                return self.execute_desk(id, name, args).await;
            }
            return self.execute_browser(id, name, args).await;
        }
        if let Some(refused) = self.unavailable(name).await {
            return refused;
        }
        if is_brain_tool(name) {
            if name == "brain.write" || name == "brain.delete" {
                if let Err(why) = self.approved(id, name, args).await {
                    return self.refused(name, why);
                }
            }
            let (name, args) = (name.to_string(), args.clone());
            return tokio::task::spawn_blocking(move || execute_brain(&name, &args))
                .await
                .unwrap_or_else(|e| (false, e.to_string()));
        }
        if is_plan_tool(name) || name == "session.rename" {
            let writes = name != "plan.read";
            if !self.p.tools.is_allowed(name) || (writes && self.p.mode == ApprovalMode::Deny) {
                return denied(name);
            }
            if name == "plan.write" {
                let payload = match widgets::todo(args) {
                    Ok(p) => p,
                    Err(e) => return (false, format!("plan.write: {e}")),
                };
                // With a person to answer, a proposal waits on the session
                // and this turn ends, instead of holding the call open. With
                // nobody to ask, it saves.
                if bool_arg(args, "propose") == Some(true) && self.p.asker.is_some() {
                    return self.propose_plan(&payload);
                }
                return (true, self.save_plan(payload));
            }
            let (store, sid) = (self.p.store.clone(), self.p.session_id.clone());
            let (name, args) = (name.to_string(), args.clone());
            return tokio::task::spawn_blocking(move || {
                crate::plan_tools::execute(&store, &sid, &name, &args)
            })
            .await
            .unwrap_or_else(|e| (false, e.to_string()));
        }
        if is_session_tool(name) {
            if !matches!(name, "session.read" | "session.list" | "session.draft") {
                if let Err(why) = self.approved(id, name, args).await {
                    return self.refused(name, why);
                }
            }
            return self.execute_session_tool(name, args).await;
        }
        if is_question_tool(name) {
            return self.execute_question(id, args).await;
        }
        if is_project_tool(name) {
            if let Err(why) = self.approved(id, name, args).await {
                return self.refused(name, why);
            }
            return self.execute_project(id, name, args).await;
        }
        if is_shell_tool(name) {
            if name == "shell.logs" {
                return self.execute_shell_logs(args).await;
            }
            if !window_tool_offered(name, crate::desk::attached(), false) {
                return (
                    false,
                    format!(
                        "{} needs the Parzi window, and this run has none; tell the person which command to run themselves",
                        self.names.short(name)
                    ),
                );
            }
            if crate::desk::mentions_protected(&command_text(args), &self.shell_home()) {
                return (false, format!("refused: {SECRET_FILE}"));
            }
            if let Err(why) = self.approved(id, name, args).await {
                return self.refused(name, why);
            }
            return self.execute_shell(name, args).await;
        }
        if is_models_tool(name) {
            return (true, self.models_list());
        }
        if is_wait_tool(name) {
            return self.execute_wait(args).await;
        }
        if is_look_tool(name) {
            return self.look(id, args).await;
        }
        if let Err(why) = self.approved(id, name, args).await {
            return self.refused(name, why);
        }
        self.p.tools.execute(name, args).await
    }
}

#[async_trait::async_trait]
impl PermissionGate for ToolHost {
    async fn decide(&self, request: PermissionRequest) -> PermissionDecision {
        self.gate(&request).await
    }
}

#[cfg(test)]
mod tests;
