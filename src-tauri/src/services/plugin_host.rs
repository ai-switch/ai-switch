//! Restricted middleware host. `invoke` returns a hook outcome with explicit
//! effects; effects are validated before anything is applied, and diagnostics
//! never contain credentials or request bodies.

use super::plugin_actions::{self, HostEffect};
use super::plugin_contract;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookOutcome {
    pub value: Value,
    pub effects: Vec<HostEffect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticEntry {
    pub plugin_id: String,
    pub hook: String,
    pub action: String,
    pub allowed: bool,
    pub reason: String,
}

static DIAGNOSTICS: Mutex<Vec<DiagnosticEntry>> = Mutex::new(Vec::new());

pub fn diagnostics() -> Vec<DiagnosticEntry> {
    DIAGNOSTICS.lock().map(|rows| rows.clone()).unwrap_or_default()
}

pub fn validate_action(capabilities: &[String], hook: &str, action: &Value) -> Result<(), String> {
    let name = action
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| "action is missing".to_string())?;
    let stage = hook.split('.').next().unwrap_or(hook);
    if !plugin_contract::stage_matches(hook, stage) {
        return Err(format!("action {name} is not allowed in hook {hook}"));
    }
    let permitted: &[&str] = if hook.starts_with("recovery.") {
        &["continue", "retry", "failover", "cooldown", "log"]
    } else if hook.starts_with("response.") {
        &["continue", "redact", "log"]
    } else if hook.starts_with("request.") {
        &["continue", "log", "http.fetch"]
    } else {
        &[]
    };
    if !permitted.contains(&name) {
        return Err(format!("action {name} is not allowed in hook {hook}"));
    }
    if name == "http.fetch" && !plugin_contract::allows("http.fetch") {
        return Err("http.fetch capability is unavailable".to_string());
    }
    Ok(())
}

/// Execute a hook for one plugin. Unknown capabilities, wrong-hook actions and
/// oversized payloads fail closed with an empty outcome and zero effects.
pub fn invoke(
    id: &str,
    hook: &str,
    event: &Value,
    context: &Value,
    config: &Value,
) -> HookOutcome {
    if let Some(script) = config.get("script").and_then(Value::as_str) {
        return match super::plugin_js_host::execute_script(script, hook, event, config) {
            Ok(outcome) => outcome,
            Err(reason) => {
                if let Ok(mut rows) = DIAGNOSTICS.lock() {
                    rows.push(DiagnosticEntry {
                        plugin_id: id.to_string(),
                        hook: hook.to_string(),
                        action: config.get("action").and_then(Value::as_str).unwrap_or("script").to_string(),
                        allowed: false,
                        reason,
                    });
                    if rows.len() > 200 {
                        rows.remove(0);
                    }
                }
                HookOutcome { value: Value::Null, effects: Vec::new() }
            }
        };
    }
    let capabilities: Vec<String> = context
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let effects: Vec<HostEffect> = serde_json::from_value(
        config.get("effects").cloned().unwrap_or(Value::Array(Vec::new())),
    )
    .unwrap_or_default();
    let serialized = serde_json::to_vec(event).unwrap_or_default();
    let action_name = config
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("continue")
        .to_string();
    let action_value = serde_json::json!({ "action": action_name });
    let mut reason = String::new();
    let allowed = if serialized.len() > plugin_actions::MAX_PAYLOAD_BYTES {
        reason = "payload too large".to_string();
        false
    } else if let Err(error) = validate_action(&capabilities, hook, &action_value) {
        reason = error;
        false
    } else {
        match plugin_actions::validate_effects(&effects, &capabilities) {
            Ok(()) => true,
            Err(error) => {
                reason = error;
                false
            }
        }
    };
    let applied_effects = if allowed { effects } else { Vec::new() };
    if let Ok(mut rows) = DIAGNOSTICS.lock() {
        rows.push(DiagnosticEntry {
            plugin_id: id.to_string(),
            hook: hook.to_string(),
            action: action_name,
            allowed,
            reason,
        });
        if rows.len() > 200 {
            rows.remove(0);
        }
    }
    HookOutcome {
        value: if allowed { event.clone() } else { Value::Null },
        effects: applied_effects,
    }
}

/// Persist an allowed effect as metadata only.
pub async fn record_effect(
    pool: &sqlx::SqlitePool,
    entry: &DiagnosticEntry,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO plugin_host_effects (id, occurred_at, plugin_id, hook, action, allowed, reason)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .bind(&entry.plugin_id)
    .bind(&entry.hook)
    .bind(&entry.action)
    .bind(i64::from(entry.allowed))
    .bind(&entry.reason)
    .execute(pool)
    .await
    .map_err(|error| AppError::Database {
        code: "database.plugin_host_effect",
        message: "Could not record plugin effect".to_string(),
        details: Some(error.to_string()),
        recoverable: true,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(capabilities: &[&str]) -> Value {
        serde_json::json!({"capabilities": capabilities})
    }

    #[test]
    fn plugin_host_rejects_missing_capability() {
        let config = serde_json::json!({"action": "http.fetch", "effects": [
            {"action": "http.fetch", "target": "https://example.test"}
        ]});
        let outcome = invoke("pack", "request.transform", &serde_json::json!({"a": 1}), &context(&[]), &config);
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_host_rejects_wrong_hook_action() {
        let config = serde_json::json!({"action": "redact"});
        let outcome = invoke("pack", "recovery.decide", &serde_json::json!({"a": 1}), &context(&["log"]), &config);
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_host_bounds_execution_and_effects() {
        let effects: Vec<Value> = (0..plugin_actions::MAX_EFFECTS_PER_HOOK + 1)
            .map(|_| serde_json::json!({"action": "log", "target": "x"}))
            .collect();
        let config = serde_json::json!({"action": "log", "effects": effects});
        let outcome = invoke("pack", "request.transform", &serde_json::json!({}), &context(&["log"]), &config);
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
        let forged = serde_json::json!({"action": "log", "effects": [{"action": "credentials.read", "target": "auth.json"}]});
        let outcome = invoke("pack", "request.transform", &serde_json::json!({}), &context(&["credentials.read"]), &forged);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_diagnostics_and_audit_redact_secrets() {
        let config = serde_json::json!({"action": "log", "effects": [{"action": "log", "target": "sk-synthetic"}]});
        invoke("pack", "request.transform", &serde_json::json!({"body": "private request"}), &context(&["log"]), &config);
        let rows = diagnostics();
        let row = rows.last().expect("diagnostic");
        let serialized = serde_json::to_string(row).unwrap();
        assert!(!serialized.contains("private request"));
        assert!(!serialized.contains("sk-synthetic"));
    }
}
