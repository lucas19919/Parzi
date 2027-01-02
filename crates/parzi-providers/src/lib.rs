mod acp;
mod billing;
mod registry;

pub use acp::{cached_models, drop_live_in, drop_parked};
mod claude;
mod codex;
pub mod jsonrpc;
mod plan_limits;
pub mod process;
mod setup;
mod types;

use std::sync::Arc;

use base64::Engine as _;
use parzi_core::config::{Billing, ParziConfig};

pub use types::{
    now_secs, ErrorClass, EventTx, ModelInfo, PermissionDecision, PermissionGate,
    PermissionRequest, Provider, ProviderError, ProviderEvent, ProviderStatus, State, ToolServer,
    TurnEnd, TurnSpec, UsageWindow,
};

pub const PROVIDERS: &[&str] = &[
    "claude",
    "codex",
    "opencode",
    "grok",
    "antigravity",
    "cursor",
    "acp",
];

pub use billing::{save_key, saved_keys};
pub use registry::{parse_registry, registry_url, RegistryAgent};

pub fn display_name(id: &str) -> &'static str {
    match canonical_id(id) {
        Some("claude") => "Claude",
        Some("codex") => "Codex",
        Some("opencode") => "OpenCode",
        Some("grok") => "Grok",
        Some("antigravity") => "Antigravity",
        Some("cursor") => "Cursor",
        Some("acp") => "ACP",
        _ => "Unknown",
    }
}

pub fn canonical_id(id: &str) -> Option<&'static str> {
    match id {
        "claude" | "claude-code" | "anthropic" => Some("claude"),
        "codex" | "openai" => Some("codex"),
        "opencode" => Some("opencode"),
        "grok" | "xai" | "grok-cli" => Some("grok"),
        "antigravity" => Some("antigravity"),
        "cursor" => Some("cursor"),
        "acp" => Some("acp"),
        _ => None,
    }
}

pub fn split_spec(spec: &str) -> Option<(&'static str, Option<String>)> {
    let (p, m) = match spec.split_once('/') {
        Some((p, m)) => (p, Some(m.trim().to_string()).filter(|m| !m.is_empty())),
        None => (spec, None),
    };
    Some((canonical_id(p.trim())?, m))
}

fn binary(id: &str, cfg: &ParziConfig) -> String {
    cfg.providers
        .get(id)
        .map(|e| e.binary.clone())
        .unwrap_or_default()
}

fn billing(id: &str, cfg: &ParziConfig) -> Billing {
    cfg.providers.get(id).map(|e| e.billing).unwrap_or_default()
}

pub fn provider(id: &str, cfg: &ParziConfig) -> Option<Arc<dyn Provider>> {
    let id = canonical_id(id)?;
    let bills = billing(id, cfg);
    let binary = binary(id, cfg);
    Some(match id {
        claude::ID => Arc::new(claude::Claude::new(&binary, bills)),
        codex::ID => Arc::new(codex::Codex::new(&binary, bills)),
        "acp" => {
            let entry = cfg.provider("acp");
            Arc::new(acp::Acp::custom(&binary, &entry.args, &entry.label))
        }
        other => Arc::new(acp::Acp::new(acp::agent(other)?, &binary, bills)),
    })
}

pub fn install_script(id: &str) -> Option<String> {
    setup::install_script(canonical_id(id)?)
}

pub fn login_script(id: &str, cfg: &ParziConfig) -> Option<String> {
    let id = canonical_id(id)?;
    setup::login_script(id, &binary(id, cfg), billing(id, cfg))
}

/// Starts an agent ahead of a message. `sid`: the agent's own session the message will go on,
/// if any; `folder`: where it will work, when that is known.
pub fn warm(id: &str, cfg: &ParziConfig, sid: Option<&str>, folder: Option<&std::path::Path>) {
    if let Some((id, agent)) = canonical_id(id).and_then(|id| Some((id, acp::agent(id)?))) {
        acp::Acp::new(agent, &binary(id, cfg), billing(id, cfg)).warm(sid, folder);
    }
}

pub async fn sign_in(
    id: &str,
    cfg: &ParziConfig,
    started: impl FnOnce() + Send,
) -> Result<(), ProviderError> {
    let Some((id, agent)) = canonical_id(id).and_then(|id| Some((id, acp::agent(id)?))) else {
        return Err(ProviderError::new(
            ErrorClass::BadRequest,
            format!("{} signs in with its own command", display_name(id)),
        ));
    };
    acp::Acp::new(agent, &binary(id, cfg), billing(id, cfg))
        .sign_in(started)
        .await
}

/// Whether a picture in a tool's result reaches the agent's model. Checked
/// with each: Antigravity drops it, and one never checked counts as if it did.
#[must_use]
pub fn sees_tool_pictures(id: &str) -> bool {
    matches!(canonical_id(id), Some("claude" | "codex" | "opencode"))
}

/// The media type of a picture agents take, by its name and size.
fn picture_type(path: &std::path::Path) -> Option<&'static str> {
    const MAX: u64 = 20 * 1024 * 1024;
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let media = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    };
    (std::fs::metadata(path).ok()?.len() <= MAX).then_some(media)
}

/// A file that can go to an agent as a picture.
#[must_use]
pub fn is_picture(path: &std::path::Path) -> bool {
    picture_type(path).is_some()
}

/// A picture as agents take it: its media type and its bytes in base64.
#[must_use]
pub fn image_base64(path: &std::path::Path) -> Option<(String, String)> {
    let media = picture_type(path)?;
    let bytes = std::fs::read(path).ok()?;
    Some((
        media.to_string(),
        base64::engine::general_purpose::STANDARD.encode(bytes),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_split_on_the_first_slash_only() {
        assert_eq!(
            split_spec("claude/opus[1m]"),
            Some(("claude", Some("opus[1m]".into())))
        );
        assert_eq!(
            split_spec("opencode/anthropic/claude-sonnet-4-5"),
            Some(("opencode", Some("anthropic/claude-sonnet-4-5".into())))
        );
        assert_eq!(split_spec("codex"), Some(("codex", None)));
        assert_eq!(
            split_spec("xai/grok-4"),
            Some(("grok", Some("grok-4".into())))
        );
        assert_eq!(
            split_spec("claude-code/sonnet"),
            Some(("claude", Some("sonnet".into())))
        );
        assert_eq!(split_spec("ollama/llama3"), None);
        assert_eq!(split_spec("auto"), None);
    }

    #[test]
    fn every_roster_id_builds_a_driver() {
        let cfg = ParziConfig::default();
        for id in PROVIDERS {
            let p = provider(id, &cfg).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(p.id(), *id);
            assert_ne!(display_name(id), "Unknown");
        }
    }
}

#[cfg(test)]
mod live_usage {
    /// Reads this machine's real plan limits from each agent that has a reading; prints the
    /// windows only. `cargo test -p parzi-providers live_usage -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "reads the signed-in accounts over the network"]
    async fn live_usage() {
        let cfg = parzi_core::config::ParziConfig::default();
        for id in ["claude", "codex", "grok", "opencode", "antigravity"] {
            let p = super::provider(id, &cfg).expect("on the roster");
            match p.usage().await {
                Some(windows) => {
                    for w in windows {
                        println!(
                            "{id} {}: {:.0}% resets {:?}",
                            w.label, w.used_percent, w.resets_at
                        );
                    }
                }
                None => println!("{id}: no reading"),
            }
        }
    }
}
