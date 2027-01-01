//! The models an agent lists: the cache on disk, and the families that list
//! each effort as a model of its own.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;

use crate::types::ModelInfo;

pub(super) fn default_efforts() -> Vec<String> {
    ["low", "medium", "high", "xhigh", "max"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn models_cache(agent: &str) -> Option<PathBuf> {
    Some(
        parzi_core::paths::cache_dir()
            .ok()?
            .join("models")
            .join(format!("{agent}.json")),
    )
}

pub fn cached_models(agent: &str) -> Vec<ModelInfo> {
    models_cache(agent)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// How long a cached model list is trusted before it is quietly re-learned in the background.
const MODEL_RELEARN_EVERY: Duration = Duration::from_secs(24 * 3600);

/// True at most once per MODEL_RELEARN_EVERY per agent, when its cached model list is older than
/// that.
pub(super) fn cache_stale(agent: &'static str) -> bool {
    static RELEARN_AT: OnceLock<Mutex<HashMap<&'static str, std::time::Instant>>> = OnceLock::new();
    let old = models_cache(agent)
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age >= MODEL_RELEARN_EVERY);
    if !old {
        return false;
    }
    let mut at = RELEARN_AT
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = std::time::Instant::now();
    if at
        .get(agent)
        .is_some_and(|t| now.duration_since(*t) < MODEL_RELEARN_EVERY)
    {
        return false;
    }
    at.insert(agent, now);
    true
}

pub(super) fn remember_models(agent: &str, models: &[ModelInfo]) {
    let (Some(path), false) = (models_cache(agent), models.is_empty()) else {
        return;
    };
    let Ok(text) = serde_json::to_string(models) else {
        return;
    };
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    let _ = parzi_core::atomic_write(&path, text.as_bytes());
}

/// Efforts an agent can spell into its model names, lowest first.
const LEVELS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];

/// "Gemini 4 Neon (High)" listed as `gemini-4-neon-high` is Gemini 4 Neon at
/// high effort: (`gemini-4-neon`, "Gemini 4 Neon", "high").
fn split_variant(id: &str, name: &str) -> Option<(String, String, &'static str)> {
    let open = name.rfind(" (")?;
    let level = name[open + 2..].strip_suffix(')')?.to_lowercase();
    let level = *LEVELS.iter().find(|l| **l == level)?;
    let base = id.strip_suffix(&format!("-{level}"))?;
    Some((base.to_string(), name[..open].to_string(), level))
}

/// An agent that lists every effort as a model of its own (Antigravity) shows
/// one model per family, with those efforts; `variant_for` picks the one to run.
pub(super) fn collapse_variants(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let split: Vec<_> = models
        .iter()
        .map(|m| split_variant(&m.id, &m.name))
        .collect();
    let count = |base: &str| split.iter().flatten().filter(|(b, _, _)| b == base).count();
    let mut out: Vec<ModelInfo> = vec![];
    for (m, s) in models.into_iter().zip(&split) {
        let Some((base, name, level)) = s.as_ref().filter(|(b, _, _)| count(b) > 1) else {
            out.push(m);
            continue;
        };
        let at = match out.iter().position(|o| o.variants && &o.id == base) {
            Some(at) => at,
            None => {
                out.push(ModelInfo {
                    id: base.clone(),
                    name: name.clone(),
                    context_limit: m.context_limit,
                    images: m.images,
                    pdf: m.pdf,
                    audio: m.audio,
                    video: m.video,
                    reasoning: m.reasoning,
                    tools: m.tools,
                    variants: true,
                    ..Default::default()
                });
                out.len() - 1
            }
        };
        let family = &mut out[at];
        family.is_default |= m.is_default;
        family.efforts.push((*level).to_string());
    }
    for m in out.iter_mut().filter(|m| m.variants) {
        m.efforts
            .sort_by_key(|e| LEVELS.iter().position(|l| l == e));
    }
    out
}

/// The model id a turn runs: a family's variant at the chosen effort (or medium, or its lowest,
/// when that effort isn't one it has); any other id as it is.
pub(super) fn variant_for(models: &[ModelInfo], id: &str, effort: Option<&str>) -> Option<String> {
    let family = models.iter().find(|m| m.variants && m.id == id)?;
    let has = |e: &str| family.efforts.iter().any(|x| x == e);
    let level = effort
        .filter(|e| has(e))
        .or_else(|| has("medium").then_some("medium"))
        .or_else(|| family.efforts.first().map(String::as_str))?;
    Some(format!("{id}-{level}"))
}

pub(super) fn session_models(session: &Value) -> Vec<ModelInfo> {
    collapse_variants(listed_models(session))
}

fn listed_models(session: &Value) -> Vec<ModelInfo> {
    let model = |id: &str, name: Option<&str>, current: Option<&str>| {
        let lower = id.to_lowercase();
        let is_gemini = lower.contains("gemini");
        let is_claude = lower.contains("claude");
        ModelInfo {
            id: id.to_string(),
            name: name.unwrap_or(id).to_string(),
            is_default: current == Some(id),
            efforts: default_efforts(),
            context_limit: if is_gemini {
                Some(1_000_000)
            } else if is_claude {
                Some(200_000)
            } else {
                None
            },
            images: (is_gemini || is_claude).then_some(true),
            pdf: (is_gemini || is_claude).then_some(true),
            audio: is_gemini
                .then_some(true)
                .or_else(|| is_claude.then_some(false)),
            video: is_gemini
                .then_some(true)
                .or_else(|| is_claude.then_some(false)),
            reasoning: (is_gemini || is_claude).then_some(true),
            tools: Some(true),
            ..Default::default()
        }
    };
    if let Some(list) = session
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
    {
        let current = session
            .pointer("/models/currentModelId")
            .and_then(Value::as_str);
        return list
            .iter()
            .filter_map(|m| {
                let id = m.get("modelId")?.as_str()?;
                Some(model(id, m.get("name").and_then(Value::as_str), current))
            })
            .collect();
    }
    let Some(option) = session
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|opts| {
            opts.iter()
                .find(|o| o.get("id").and_then(Value::as_str) == Some("model"))
        })
    else {
        return vec![];
    };
    let current = option.get("currentValue").and_then(Value::as_str);
    option
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m.get("value")?.as_str()?;
            Some(model(id, m.get("name").and_then(Value::as_str), current))
        })
        .collect()
}
