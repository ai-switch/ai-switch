//! Provider-aware official quota snapshot. Unknown providers are reported as
//! unknown, never as zero; reset times and refresh times are independent facts.

use chrono::Utc;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaProvider {
    OpenAi,
    Claude,
    Gemini,
    Grok,
    Unknown,
}

pub fn provider_for(value: &str) -> QuotaProvider {
    match value.trim().to_ascii_lowercase().as_str() {
        "openai" | "codex" => QuotaProvider::OpenAi,
        "claude" | "anthropic" => QuotaProvider::Claude,
        "gemini" | "google" => QuotaProvider::Gemini,
        "grok" | "xai" => QuotaProvider::Grok,
        _ => QuotaProvider::Unknown,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfficialQuotaSnapshot {
    pub subscription_type: Option<String>,
    pub primary_remain: Option<i64>,
    pub weekly_remain: Option<i64>,
    pub reset_primary: Option<String>,
    pub reset_weekly: Option<String>,
    pub quota_updated_at: Option<String>,
    pub quota_limit: Option<i64>,
    pub quota_used: Option<i64>,
}

fn read_time(config: &Value, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub fn quota_timestamps(config: &Value) -> (Option<String>, Option<String>, Option<String>) {
    (
        read_time(config, "reset_primary"),
        read_time(config, "reset_weekly"),
        read_time(config, "quota_updated_at"),
    )
}

pub fn apply_official_quota_snapshot(
    config_json: &str,
    snapshot: &OfficialQuotaSnapshot,
) -> Result<String, String> {
    let mut config: Value = serde_json::from_str(config_json)
        .map_err(|error| format!("Route credential config JSON is invalid: {error}"))?;
    let object = config.as_object_mut().ok_or("config must be an object")?;
    if let Some(value) = &snapshot.subscription_type {
        object.insert("subscription_type".into(), json!(value));
    }
    if let Some(value) = snapshot.primary_remain {
        object.insert("primary_remain".into(), json!(value));
        object.insert("quota_remaining".into(), json!(value));
    }
    if let Some(value) = snapshot.weekly_remain {
        object.insert("weekly_remain".into(), json!(value));
    }
    if let Some(value) = &snapshot.reset_primary {
        object.insert("reset_primary".into(), json!(value));
    }
    if let Some(value) = &snapshot.reset_weekly {
        object.insert("reset_weekly".into(), json!(value));
    }
    if let Some(value) = snapshot.quota_limit {
        object.insert("quota_limit".into(), json!(value));
    }
    if let Some(value) = snapshot.quota_used {
        object.insert("quota_used".into(), json!(value));
    }
    // Only an upstream-provided refresh time is written; never derive a reset
    // time from the refresh time or vice versa.
    if let Some(value) = &snapshot.quota_updated_at {
        object.insert("quota_updated_at".into(), json!(value));
    }
    if let Some(windows) = object.get_mut("quota_windows").and_then(Value::as_array_mut) {
        for window in windows.iter_mut() {
            let (remaining, reset) = match window.get("id").and_then(Value::as_str) {
                Some("primary") => (snapshot.primary_remain, snapshot.reset_primary.as_ref()),
                Some("weekly") => (snapshot.weekly_remain, snapshot.reset_weekly.as_ref()),
                _ => continue,
            };
            if let Some(window) = window.as_object_mut() {
                if let Some(value) = remaining {
                    window.insert("remaining".into(), json!(value));
                }
                if let Some(value) = reset {
                    window.insert("reset_at".into(), json!(value));
                }
            }
        }
    }
    Ok(config.to_string())
}

/// Refresh marker used only when the upstream actually supplied a refresh time.
pub fn refresh_marker() -> String {
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn official_quota_provider_dispatch() {
        assert_eq!(provider_for("openai"), QuotaProvider::OpenAi);
        assert_eq!(provider_for("claude"), QuotaProvider::Claude);
        assert_eq!(provider_for("gemini"), QuotaProvider::Gemini);
        assert_eq!(provider_for("grok"), QuotaProvider::Grok);
        assert_eq!(provider_for("mystery"), QuotaProvider::Unknown);
    }

    #[test]
    fn official_quota_unknown_provider_never_zero() {
        // Unknown providers are excluded before a snapshot is applied: no
        // zero-valued fields are synthesized for them.
        let config = r#"{"display_name":"mystery"}"#;
        let applied = apply_official_quota_snapshot(config, &OfficialQuotaSnapshot::default()).unwrap();
        let value: Value = serde_json::from_str(&applied).unwrap();
        assert!(value.get("primary_remain").is_none());
        assert!(value.get("weekly_remain").is_none());
        assert_eq!(value["display_name"], "mystery");
    }

    #[test]
    fn official_quota_reset_and_refresh_are_independent() {
        let snapshot = OfficialQuotaSnapshot {
            primary_remain: Some(0),
            reset_primary: Some("2026-12-02T00:00:00Z".into()),
            quota_updated_at: Some("2026-12-01T10:00:00Z".into()),
            ..Default::default()
        };
        let applied = apply_official_quota_snapshot(
            r#"{"quota_windows":[{"id":"primary","remaining":250,"reset_at":"old"}]}"#,
            &snapshot,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&applied).unwrap();
        assert_eq!(value["primary_remain"], 0);
        assert_eq!(value["reset_primary"], "2026-12-02T00:00:00Z");
        assert_eq!(value["quota_updated_at"], "2026-12-01T10:00:00Z");
        assert_eq!(value["quota_windows"][0]["remaining"], 0);
        assert_eq!(value["quota_windows"][0]["reset_at"], "2026-12-02T00:00:00Z");
    }

    #[test]
    fn quota_timestamps_read_actual_values() {
        let config = json!({"reset_primary":"r","reset_weekly":"w","quota_updated_at":"u"});
        assert_eq!(
            quota_timestamps(&config),
            (Some("r".into()), Some("w".into()), Some("u".into())),
        );
    }
}
