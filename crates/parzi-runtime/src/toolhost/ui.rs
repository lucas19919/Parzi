//! What an agent puts in the thread: the ui tools, its plan, and
//! artifact cards.

use parzi_core::store::Event;
use parzi_core::{artifacts, widgets};
use serde_json::Value;

use super::paths::worktree_relative;
use super::ToolHost;
use crate::handler::RunEvent;

impl ToolHost {
    /// Keeps a proposed plan on the session for the person to answer and
    /// tells the agent to end its turn.
    pub(super) fn propose_plan(&self, payload: &Value) -> (bool, String) {
        let Some(mut plan) =
            parzi_core::store::SessionPlan::from_payload(payload).filter(|p| !p.items.is_empty())
        else {
            return (false, "plan.write: a proposal needs steps".into());
        };
        self.sanitize_plan_doc(&mut plan);
        if let Err(e) = self.p.store.set_proposal(&self.p.session_id, Some(plan)) {
            return (false, e.to_string());
        }
        self.p.sink.emit(RunEvent::Refreshed);
        (
            true,
            "Proposed. The person sees your plan now. End your turn here and do not start the work: their answer (use it, not now, or changes) comes as their next message.".into(),
        )
    }

    pub(super) fn execute_ui_tool(&self, name: &str, args: &Value) -> (bool, String) {
        let widget = |fence: &str, payload: Value| {
            let _ = self.p.store.append(
                &self.p.session_id,
                &Event::Widget {
                    fence: fence.into(),
                    payload,
                },
            );
            (true, "rendered".to_string())
        };
        match name {
            "ui.show_artifact" => match self.store_artifact(args) {
                Ok(msg) => (true, msg),
                Err(e) => (false, e),
            },
            "ui.offer_replies" => match widgets::replies(args) {
                Ok((payload, cut)) => {
                    widget("parzi-replies", payload);
                    let mut said = String::from("the buttons show under your reply; a click arrives as the person's next message");
                    if !cut.is_empty() {
                        said.push_str(&format!(
                            ". Shortened to fit a button: {}. Next time keep labels to one to four words and put the rest in message",
                            cut.join("; ")
                        ));
                    }
                    (true, said)
                }
                Err(e) => (false, e),
            },
            _ => (false, format!("unknown ui tool `{name}`")),
        }
    }

    /// Saves a checklist payload as this session's plan: on the session, in
    /// the transcript (so its history shows), and live in the thread.
    pub(super) fn save_plan(&self, payload: Value) -> String {
        let cleared = payload["items"].as_array().is_some_and(Vec::is_empty);
        let _ = self.p.store.append(
            &self.p.session_id,
            &Event::Widget {
                fence: "parzi-todo".into(),
                payload: payload.clone(),
            },
        );
        let mut plan = parzi_core::store::SessionPlan::from_payload(&payload);
        if let Some(ref mut p) = plan {
            self.sanitize_plan_doc(p);
        }
        if let Err(e) = self.p.store.set_plan(&self.p.session_id, plan) {
            tracing::warn!(session = %self.p.session_id, "plan not saved: {e}");
        }
        self.p.sink.emit(RunEvent::Todo { todo: payload });
        if cleared {
            "the plan is cleared".into()
        } else {
            "the plan is saved on this session and shows in the thread".into()
        }
    }

    fn sanitize_plan_doc(&self, plan: &mut parzi_core::store::SessionPlan) {
        let Some(raw) = plan.doc.as_deref().map(str::trim).filter(|d| !d.is_empty()) else {
            return;
        };
        if parzi_core::paths::is_network_path(raw)
            || crate::desk::protected_path(raw, &self.p.tools.cwd)
        {
            plan.doc = None;
            return;
        }
        let in_worktree = worktree_relative(&self.p.tools.cwd, raw).is_some();
        let candidate = std::path::Path::new(&self.p.tools.cwd).join(raw);
        let real = std::fs::canonicalize(&candidate).ok();
        let in_dir = |dir: std::path::PathBuf| {
            real.as_ref().is_some_and(|r| {
                std::fs::canonicalize(dir)
                    .ok()
                    .is_some_and(|base| r.starts_with(&base))
            })
        };
        let in_scratch = parzi_core::paths::scratch_dir(&self.p.session_id)
            .ok()
            .is_some_and(in_dir);
        let in_session = parzi_core::paths::sessions_dir()
            .ok()
            .is_some_and(|d| in_dir(d.join(&self.p.session_id)));
        let in_brain = parzi_core::paths::brain_dir().ok().is_some_and(in_dir);
        if !(in_worktree || in_scratch || in_session || in_brain) {
            tracing::warn!(session = %self.p.session_id, "dropped plan.doc outside workspace and scratch");
            plan.doc = None;
        }
    }

    fn store_artifact(&self, args: &Value) -> std::result::Result<String, String> {
        // Agents publish in parallel: reading the next version and appending must be one step.
        static PUBLISH: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one_at_a_time = PUBLISH
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut candidate = artifacts::validate_artifact(args).map_err(|e| e.to_string())?;
        if candidate.kind == "image" {
            candidate.content = self.keep_image(candidate.content.trim())?;
        }
        let existing = self.existing_artifacts(&candidate.id);
        if artifacts::is_unchanged(&candidate, &existing) {
            return Ok(format!(
                "artifact {} unchanged (no new version)",
                candidate.id
            ));
        }
        candidate.version = artifacts::next_version(&candidate.id, &existing);
        let payload = serde_json::to_value(&candidate).map_err(|e| e.to_string())?;
        self.p
            .store
            .append(
                &self.p.session_id,
                &Event::Artifact {
                    id: candidate.id.clone(),
                    title: candidate.title.clone(),
                    artifact_kind: candidate.kind.clone(),
                    version: candidate.version,
                    payload: payload.clone(),
                },
            )
            .map_err(|e| e.to_string())?;
        self.p.sink.emit(RunEvent::Artifact {
            id: candidate.id.clone(),
            title: candidate.title.clone(),
            artifact_kind: candidate.kind.clone(),
            version: candidate.version,
            payload,
        });
        Ok(format!(
            "rendered artifact {} v{}",
            candidate.id, candidate.version
        ))
    }

    /// Copies a picture into the session, so its card outlives the file it came
    /// from. Named by its bytes, so publishing the same picture twice is one file.
    fn keep_image(&self, raw: &str) -> std::result::Result<String, String> {
        const MAX_BYTES: u64 = 8 * 1024 * 1024;
        if parzi_core::paths::is_network_path(raw) {
            return Err("images on network paths are not kept; copy it to this computer".into());
        }
        let source = std::path::Path::new(&self.p.tools.cwd).join(raw);
        let meta = std::fs::metadata(&source).map_err(|e| format!("{raw}: {e}"))?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err(format!("{raw} is not an image file of at most 8 MiB"));
        }
        let bytes = std::fs::read(&source).map_err(|e| format!("{raw}: {e}"))?;
        let ext = source
            .extension()
            .map_or_else(String::new, |e| e.to_string_lossy().to_ascii_lowercase());
        let drawing = ext == "svg" && parzi_core::context::is_svg_text(&bytes);
        if !drawing && !parzi_core::context::is_image_bytes(&bytes) {
            return Err(format!(
                "{raw} is not a picture Parzi shows (png, jpg, webp, gif or svg)"
            ));
        }
        let kept = self
            .p
            .store
            .artifact_dir(&self.p.session_id)
            .join(format!("{}.{ext}", parzi_core::hash::fnv_hex(&bytes)));
        if !kept.exists() {
            parzi_core::atomic_write(&kept, &bytes).map_err(|e| e.to_string())?;
        }
        Ok(kept.to_string_lossy().into_owned())
    }

    fn existing_artifacts(&self, id: &str) -> Vec<artifacts::ArtifactV1> {
        let slug = artifacts::slugify_id(id);
        let events = self.p.store.events(&self.p.session_id).unwrap_or_default();
        events
            .into_iter()
            .filter_map(|e| match e {
                Event::Artifact { id, payload, .. } if id == slug => {
                    serde_json::from_value(payload).ok()
                }
                _ => None,
            })
            .collect()
    }
}
