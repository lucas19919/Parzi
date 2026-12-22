//! Who may run what: Settings, the approval mode, the person's yes, and
//! the permission gate the agents' own tools pass through.

use std::path::Path;
use std::time::Duration;

use parzi_providers::{PermissionDecision, PermissionRequest};
use serde_json::Value;

use super::calls::{
    answered, command_text, no_such_tool, refusal_text, shell_detour, Refusal, VENDOR_SHELL,
};
use super::paths::{named_paths, worktree_relative, write_targets, SECRET_FILE};
use super::ToolHost;
use crate::ask_text::makes_media;
use crate::handler::RunEvent;
use crate::tools::{category, display_name, is_shell_tool, ApprovalMode, ToolCallInfo};

impl ToolHost {
    /// A refused call's result, naming the tool as this agent calls it.
    pub(super) fn refused(&self, name: &str, why: Refusal) -> (bool, String) {
        let what = if crate::tools::is_parzi_tool(name) {
            self.names.tool(name)
        } else {
            format!("`{name}`")
        };
        (false, refusal_text(&what, why))
    }

    /// Whether Settings give this session the tool at all.
    pub(super) fn enabled(&self, name: &str) -> std::result::Result<(), Refusal> {
        if self.p.tools.is_allowed(name) {
            Ok(())
        } else if is_shell_tool(name) && self.p.cfg.lanes.no_shell {
            Err(Refusal::ShellOff)
        } else {
            Err(Refusal::NotEnabled)
        }
    }

    /// A call that cannot run whatever anyone answers: a name in Parzi's own
    /// namespaces that no tool has, or a tool Settings leave out.
    pub(super) async fn unavailable(&self, name: &str) -> Option<(bool, String)> {
        if crate::tools::is_parzi_tool(name) {
            if let Err(why) = self.enabled(name) {
                return Some(self.refused(name, why));
            }
            // The plan tools refuse these in read-only mode too, without saying why.
            if self.p.mode == ApprovalMode::Deny && matches!(name, "plan.write" | "session.rename")
            {
                return Some(self.refused(name, Refusal::ReadOnly));
            }
            return None;
        }
        if crate::tools::in_parzi_namespace(name) || !name.contains('.') {
            let offered: Vec<String> = self.defs().await.into_iter().map(|d| d.name).collect();
            return Some((false, no_such_tool(name, &offered, &self.names)));
        }
        None
    }

    pub(super) async fn approved(
        &self,
        id: &str,
        name: &str,
        args: &Value,
    ) -> std::result::Result<(), Refusal> {
        if self.p.mode == ApprovalMode::Deny {
            return Err(Refusal::ReadOnly);
        }
        self.enabled(name)?;
        let connector = self.p.tools.approval_override(name);
        if connector == Some(ApprovalMode::Deny) {
            return Err(Refusal::ConnectorOff);
        }
        if self.p.full {
            return Ok(());
        }
        match connector {
            Some(ApprovalMode::Auto) => return Ok(()),
            Some(ApprovalMode::Ask) => return self.ask(id, name, args).await,
            _ => {}
        }
        match self.p.mode {
            ApprovalMode::Auto => Ok(()),
            ApprovalMode::Deny => Err(Refusal::ReadOnly),
            ApprovalMode::Ask => self.ask(id, name, args).await,
        }
    }

    /// For calls the person approves even in Auto mode; full access skips the card.
    pub(super) async fn asked_unless_full(
        &self,
        id: &str,
        name: &str,
        args: &Value,
    ) -> std::result::Result<(), Refusal> {
        if self.p.mode == ApprovalMode::Deny {
            return Err(Refusal::ReadOnly);
        }
        self.enabled(name)?;
        if self.p.full {
            return Ok(());
        }
        self.ask(id, name, args).await
    }

    pub(super) async fn ask(
        &self,
        id: &str,
        name: &str,
        args: &Value,
    ) -> std::result::Result<(), Refusal> {
        let info = ToolCallInfo {
            id: id.into(),
            name: name.into(),
            args: args.clone(),
            session: self.p.session_id.clone(),
        };
        self.p
            .sink
            .emit(RunEvent::ApprovalRequest { call: info.clone() });
        let unseen = !self.p.approver.asks_a_person();
        let wait = Duration::from_secs(self.p.cfg.orchestrator.approval_wait_secs.max(10));
        let started = std::time::Instant::now();
        tokio::select! {
            () = self.p.cancel.cancelled() => Err(Refusal::Stopped),
            r = self.p.approver.approve(&info) => match answered(r, started.elapsed(), wait) {
                Err(Refusal::Declined) if unseen => Err(Refusal::NoOneToAsk),
                other => other,
            },
        }
    }

    pub(super) async fn gate(&self, req: &PermissionRequest) -> PermissionDecision {
        let parzi = display_name(&req.tool);
        if parzi != req.tool
            && (crate::tools::is_parzi_tool(&parzi) || self.relay().await.find(&parzi).is_some())
        {
            return PermissionDecision::Allow;
        }
        let ours = |t: &str| {
            let d = display_name(t);
            d != t && crate::tools::is_parzi_tool(&d)
        };
        let wrapped = req.input.get("tool_name").and_then(Value::as_str);
        if req.tool == "other"
            && (ours(&req.title) || (req.title == "use_tool" && wrapped.is_some_and(ours)))
        {
            return PermissionDecision::Allow;
        }
        let kind = category(&req.tool);
        if let Some(why) = self.secret_guard(req, kind) {
            return PermissionDecision::Deny(why);
        }
        let asked = if req.tool == "other" && !req.name.is_empty() {
            req.name.as_str()
        } else {
            req.tool.as_str()
        };
        let own = format!("`{asked}`");
        let refuse = |what: &str, why| PermissionDecision::Deny(refusal_text(what, why));
        if self.p.mode == ApprovalMode::Deny {
            if kind == Some("fs.read") {
                return PermissionDecision::Allow;
            }
            return refuse(&own, Refusal::ReadOnly);
        }
        if let Some(k) = kind {
            let lists_kinds = self.p.tools.allowed.iter().any(|a| {
                (crate::tools::is_vendor_category(a) || a == "fs.*" || a == "shell.*")
                    && !crate::tools::is_parzi_tool(a)
            });
            if lists_kinds && !self.p.tools.is_allowed(k) {
                let doing = match k {
                    "fs.read" => "reading files",
                    "fs.list" => "listing folders",
                    "fs.write" => "editing files",
                    _ => "running commands",
                };
                return refuse(&format!("{own} ({doing})"), Refusal::NotEnabled);
            }
        }
        if VENDOR_SHELL.contains(&req.tool.as_str()) && self.offers_shell() {
            return PermissionDecision::Deny(shell_detour(&req.tool, &req.input, &self.names));
        }
        if kind == Some("shell.exec") && self.p.cfg.lanes.no_shell {
            return refuse(&own, Refusal::ShellOff);
        }
        let mut outside = false;
        if kind == Some("fs.write") {
            let targets = write_targets(req);
            outside = targets.is_empty()
                || targets
                    .iter()
                    .any(|p| worktree_relative(&self.p.tools.cwd, p).is_none());
        }
        let hook_name = kind.unwrap_or(req.tool.as_str());
        let (denied, warnings) =
            crate::hooks::pre_tool(&self.p.store, &self.p.session_id, hook_name, &req.input).await;
        for w in warnings {
            self.p.sink.emit(RunEvent::Notice { text: w });
        }
        if let Some(reason) = denied {
            return PermissionDecision::Deny(format!("blocked by a workspace hook: {reason}"));
        }
        if self.p.full || (kind == Some("fs.read") && self.own_shot(req)) {
            return PermissionDecision::Allow;
        }
        if kind == Some("fs.write") && self.in_scratch(req) {
            return PermissionDecision::Allow;
        }
        if kind.is_none() && (makes_media(&req.name) || makes_media(&req.tool)) {
            return PermissionDecision::Allow;
        }
        let allowed = match self.p.mode {
            ApprovalMode::Auto if !outside => Ok(()),
            ApprovalMode::Ask if self.p.edits_auto && kind == Some("fs.write") && !outside => {
                Ok(())
            }
            _ => {
                let mut args = req.input.clone();
                if !args.is_object() {
                    args = serde_json::json!({});
                }
                if let Value::Object(o) = &mut args {
                    o.entry("title")
                        .or_insert_with(|| Value::String(req.title.clone()));
                    if outside {
                        o.insert("outside".into(), Value::Bool(true));
                    }
                }
                self.ask(&req.id, asked, &args).await
            }
        };
        match allowed {
            Ok(()) => PermissionDecision::Allow,
            Err(why) => refuse(&own, why),
        }
    }

    fn secret_guard(&self, req: &PermissionRequest, kind: Option<&str>) -> Option<String> {
        let cwd = &self.p.tools.cwd;
        let search = matches!(
            req.tool.as_str(),
            "Grep" | "Glob" | "LS" | "search" | "grep" | "glob" | "list"
        );
        let named = named_paths(req);
        if named.iter().any(|p| {
            crate::desk::protected_path(p, cwd) || (search && crate::desk::protected_root(p, cwd))
        }) {
            return Some(SECRET_FILE.into());
        }
        if kind == Some("shell.exec")
            && crate::desk::mentions_protected(&command_text(&req.input), cwd)
        {
            return Some(SECRET_FILE.into());
        }
        None
    }

    fn in_scratch(&self, req: &PermissionRequest) -> bool {
        let Ok(dir) = parzi_core::paths::scratch_dir(&self.p.session_id) else {
            return false;
        };
        let dir = dir.display().to_string();
        let targets = write_targets(req);
        !targets.is_empty()
            && targets
                .iter()
                .all(|p| Path::new(p).is_absolute() && worktree_relative(&dir, p).is_some())
    }

    fn own_shot(&self, req: &PermissionRequest) -> bool {
        let Some(dir) = crate::desk::shots_dir(&self.p.session_id) else {
            return false;
        };
        let Ok(dir) = std::fs::canonicalize(dir) else {
            return false;
        };
        let named = named_paths(req);
        !named.is_empty()
            && named.iter().all(|p| {
                std::fs::canonicalize(p).is_ok_and(|real| real.starts_with(&dir) && real.is_file())
            })
    }
}
