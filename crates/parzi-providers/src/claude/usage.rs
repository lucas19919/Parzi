//! The plan's usage windows: read from Anthropic's usage endpoint with
//! Claude Code's own sign-in, and from the rate-limit events a turn streams.

use std::time::Duration;

use serde_json::Value;

use crate::types::UsageWindow;

/// Every window in a `rate_limit_event`, with whether it is used up.
/// The CLI names one window at the top level and lists all of them under
/// `unifiedWindows`; older CLIs send only the top-level one.
/// Claude Code's own sign-in token, as it saves it: the file on Windows and
/// Linux, the keychain on macOS. `None` when signed out or expired (Claude
/// Code refreshes it on its next run).
pub(super) fn oauth_token() -> Option<String> {
    let saved =
        std::fs::read_to_string(dirs::home_dir()?.join(".claude").join(".credentials.json"))
            .ok()
            .or_else(keychain_credentials)?;
    let v: Value = serde_json::from_str(&saved).ok()?;
    let oauth = v.get("claudeAiOauth")?;
    let expires_ms = oauth
        .get("expiresAt")
        .and_then(Value::as_u64)
        .unwrap_or(u64::MAX);
    let now_ms = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
    if expires_ms <= now_ms {
        return None;
    }
    oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

#[cfg(target_os = "macos")]
fn keychain_credentials() -> Option<String> {
    let out = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Claude Code-credentials",
            "-w",
        ])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(not(target_os = "macos"))]
fn keychain_credentials() -> Option<String> {
    None
}

pub(super) enum UsageFetch {
    Ok(Vec<UsageWindow>),
    Unauthorized,
    Unavailable,
}

/// What Claude Code's `/usage` shows: the plan's 5-hour and weekly windows
/// (and any model-only weekly ones), from Anthropic's usage endpoint for
/// signed-in Claude Code. The endpoint is not public API, so anything
/// unexpected reads as no answer rather than an error.
pub(super) fn plan_usage(token: &str) -> UsageFetch {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let mut reply = match agent
        .get("https://api.anthropic.com/api/oauth/usage")
        .header("Authorization", &format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("User-Agent", "claude-code")
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("Claude usage was not read: {e}");
            return UsageFetch::Unavailable;
        }
    };
    let status = reply.status().as_u16();
    if status == 401 {
        return UsageFetch::Unauthorized;
    }
    if !(200..300).contains(&status) {
        return UsageFetch::Unavailable;
    }
    let Ok(text) = reply
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()
    else {
        return UsageFetch::Unavailable;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return UsageFetch::Unavailable;
    };
    let windows = oauth_windows(&v);
    if windows.is_empty() {
        UsageFetch::Unavailable
    } else {
        UsageFetch::Ok(windows)
    }
}

pub(super) fn oauth_windows(v: &Value) -> Vec<UsageWindow> {
    let mut out = plan_windows(v);
    // Extra usage beyond the plan, when it is on: a monthly spending limit.
    if let Some(extra) = v
        .get("extra_usage")
        .filter(|e| e.get("is_enabled").and_then(Value::as_bool) == Some(true))
    {
        if let Some(used) = extra.get("utilization").and_then(Value::as_f64) {
            out.push(UsageWindow {
                label: "Monthly extra".into(),
                used_percent: used.clamp(0.0, 100.0),
                resets_at: None,
                ..Default::default()
            });
        }
    }
    out
}

fn plan_windows(v: &Value) -> Vec<UsageWindow> {
    // The model-only weekly windows limit just those models.
    let named = [
        ("five_hour", "Session", ""),
        ("seven_day", "Weekly", ""),
        ("seven_day_opus", "Weekly Opus", "opus"),
        ("seven_day_sonnet", "Weekly Sonnet", "sonnet"),
    ];
    named
        .iter()
        .filter_map(|(key, label, model)| {
            let w = v.get(*key).filter(|w| w.is_object())?;
            let used = w.get("utilization").and_then(Value::as_f64)?;
            let resets_at = w
                .get("resets_at")
                .and_then(Value::as_str)
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .and_then(|t| u64::try_from(t.timestamp()).ok());
            Some(UsageWindow {
                label: (*label).to_string(),
                used_percent: used.clamp(0.0, 100.0),
                resets_at,
                models: if model.is_empty() {
                    vec![]
                } else {
                    vec![(*model).to_string()]
                },
            })
        })
        .collect()
}

pub(super) fn usage_windows(info: &Value) -> Vec<(UsageWindow, bool)> {
    let one = |kind: &str, w: &Value| {
        let rejected = w.get("status").and_then(Value::as_str) == Some("rejected");
        let used = w
            .get("utilization")
            .and_then(Value::as_f64)
            .or(rejected.then_some(1.0))?;
        Some((
            UsageWindow {
                label: window_label(kind),
                used_percent: (used * 100.0).clamp(0.0, 100.0),
                resets_at: w.get("resetsAt").and_then(Value::as_u64),
                models: window_models(kind),
            },
            rejected,
        ))
    };
    if let Some(all) = info.get("unifiedWindows").and_then(Value::as_object) {
        return all.iter().filter_map(|(k, w)| one(k, w)).collect();
    }
    info.get("rateLimitType")
        .and_then(Value::as_str)
        .and_then(|k| one(k, info))
        .into_iter()
        .collect()
}

fn window_label(kind: &str) -> String {
    match kind {
        "five_hour" => "Session".to_string(),
        "seven_day" => "Weekly".to_string(),
        "seven_day_opus" => "Weekly Opus".to_string(),
        "seven_day_sonnet" => "Weekly Sonnet".to_string(),
        other => other.replace('_', " "),
    }
}

/// A model-only window limits just that model.
fn window_models(kind: &str) -> Vec<String> {
    match kind {
        "seven_day_opus" => vec!["opus".into()],
        "seven_day_sonnet" => vec!["sonnet".into()],
        _ => vec![],
    }
}
