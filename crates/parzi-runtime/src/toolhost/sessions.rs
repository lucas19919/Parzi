//! The session tools, ask.user and the models list: work handed to other
//! sessions, and questions for the person.

use parzi_core::context::InterKind;
use parzi_core::error::Result;
use parzi_core::text::clip;
use serde_json::Value;

use super::ToolHost;
use crate::handler::SpawnSpec;
use crate::tools::{bool_arg, int_arg, ApprovalMode, AskRequest};

impl ToolHost {
    /// `session.draft`: work for later, in the caller's project and folder,
    /// on the caller's model. Nothing runs.
    fn draft_session(&self, args: &Value) -> (bool, String) {
        let text = |k: &str| {
            args.get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        };
        let (title, brief) = (text("title"), text("brief"));
        if title.is_empty() || brief.is_empty() {
            return (false, "session.draft needs a `title` and a `brief`".into());
        }
        let title: String = title.chars().take(80).collect();
        let plan = args.get("plan").and_then(|p| {
            parzi_core::store::SessionPlan::from_payload(&serde_json::json!({ "items": p }))
        });
        let me = match self.p.store.get(&self.p.session_id) {
            Ok(m) => m,
            Err(e) => return (false, e.to_string()),
        };
        match self
            .p
            .store
            .create_draft(&title, &me.project, &me.model, &me.cwd, &brief, plan)
        {
            Ok(d) => (
                true,
                format!(
                    "drafted \"{}\" ({}); the person sees it under Drafts and starts it when they choose",
                    d.title, d.id
                ),
            ),
            Err(e) => (false, e.to_string()),
        }
    }

    pub(super) async fn execute_session_tool(&self, name: &str, args: &Value) -> (bool, String) {
        if name == "session.draft" {
            return self.draft_session(args);
        }
        let Some(bridge) = &self.p.harness else {
            return (false, "session tools unavailable in this run".into());
        };
        let sid = &self.p.session_id;
        let str_arg = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let flag = |k: &str, dflt: bool| bool_arg(args, k).unwrap_or(dflt);
        let out: Result<String> = match name {
            "session.spawn" => {
                let title = str_arg("title").unwrap_or_else(|| "subsession".into());
                let prompt = str_arg("prompt").unwrap_or_default();
                if prompt.trim().is_empty() {
                    return (false, "session.spawn needs a `prompt`".into());
                }
                bridge
                    .spawn(
                        sid,
                        SpawnSpec {
                            title,
                            prompt,
                            is_subsession: flag("is_subsession", true),
                            model: str_arg("model").filter(|s| !s.trim().is_empty()),
                            wait: flag("wait", true),
                            mode_override: Some(self.child_mode().into()),
                            effort: str_arg("effort").filter(|s| !s.trim().is_empty()),
                            approver: Some(self.p.approver.clone()),
                            plan: args.get("plan").and_then(|p| {
                                parzi_core::store::SessionPlan::from_payload(
                                    &serde_json::json!({ "items": p }),
                                )
                            }),
                        },
                    )
                    .await
            }
            "session.send" => {
                let target = str_arg("session_id").unwrap_or_default();
                let message = str_arg("message").unwrap_or_default();
                if target.trim().is_empty() || message.trim().is_empty() {
                    return (false, "session.send needs `session_id` + `message`".into());
                }
                let kind = InterKind::parse(&str_arg("kind").unwrap_or_default());
                bridge
                    .send_message(
                        sid,
                        &target,
                        &message,
                        kind,
                        flag("wait", false),
                        str_arg("effort").filter(|s| !s.trim().is_empty()),
                    )
                    .await
            }
            "session.read" => {
                let target = str_arg("session_id").unwrap_or_default();
                if target.trim().is_empty() {
                    return (false, "session.read needs `session_id`".into());
                }
                let tail = int_arg(args, "tail_events").map(|n| (n.min(60)) as usize);
                bridge.read_session(sid, &target, tail).await
            }
            "session.list" => {
                bridge
                    .list_sessions(sid, flag("only_subsessions", false))
                    .await
            }
            _ => return (false, format!("unknown session tool `{name}`")),
        };
        // No toast for a spawn or a message to a subagent: the step already
        // shows in the thread, and a toast per subagent was noise.
        match out {
            Ok(text) => (true, text),
            Err(e) => (false, e.to_string()),
        }
    }

    /// The parent's own mode, always named: left out, a child would take the
    /// default from Settings, which can ask less than its parent does.
    fn child_mode(&self) -> &'static str {
        if self.p.full {
            "full"
        } else if self.p.edits_auto {
            "edits"
        } else {
            match self.p.mode {
                ApprovalMode::Auto => "auto",
                ApprovalMode::Ask => "ask",
                ApprovalMode::Deny => "deny",
            }
        }
    }

    pub(super) fn models_list(&self) -> String {
        let statuses = self
            .p
            .harness
            .as_ref()
            .map(|h| h.provider_statuses())
            .unwrap_or_default();
        let own = self
            .p
            .store
            .get(&self.p.session_id)
            .map(|m| m.model)
            .unwrap_or_default();
        crate::bench::text(&self.p.cfg, &statuses, &own)
    }

    pub(super) async fn execute_question(&self, id: &str, args: &Value) -> (bool, String) {
        let question = args
            .get("question")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if question.is_empty() {
            return (false, "ask.user needs a `question`".into());
        }
        let (options, details): (Vec<String>, Vec<String>) = args
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|o| {
                let label = o
                    .as_str()
                    .or_else(|| o.get("label").and_then(Value::as_str))?
                    .trim();
                let about = o.get("description").and_then(Value::as_str).unwrap_or("");
                (!label.is_empty()).then(|| (label.to_string(), clip(about.trim(), 300)))
            })
            .take(6)
            .unzip();
        let multi = bool_arg(args, "multi").unwrap_or(false);
        let kind = match args.get("kind").and_then(Value::as_str).map(str::trim) {
            Some(k @ ("file" | "image" | "text")) if options.is_empty() => k.to_string(),
            _ => String::new(),
        };
        let Some(asker) = &self.p.asker else {
            return (
                true,
                "there is no one to ask — decide yourself and say what you assumed".into(),
            );
        };
        let req = AskRequest {
            id: id.into(),
            question: question.to_string(),
            options,
            details,
            multi,
            kind,
            session: self.p.session_id.clone(),
        };
        let answer = asker.ask(&req).await;
        (true, answer)
    }
}
