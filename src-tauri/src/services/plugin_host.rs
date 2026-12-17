//! Restricted middleware host. `invoke` returns a hook outcome with explicit
//! effects; effects are validated before anything is applied, and diagnostics
//! never contain credentials or request bodies.

mod actions;
pub(super) use actions::checked_actions;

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
    #[serde(default)]
    pub bytes: Option<Vec<u8>>,
    #[serde(default)]
    pub headers: Vec<(String, Option<String>)>,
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
    DIAGNOSTICS
        .lock()
        .map(|rows| rows.clone())
        .unwrap_or_default()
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

fn record_diagnostic(id: &str, hook: &str, config: &Value, reason: String) {
    if let Ok(mut rows) = DIAGNOSTICS.lock() {
        rows.push(DiagnosticEntry {
            plugin_id: id.to_string(),
            hook: hook.to_string(),
            action: config
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("script")
                .to_string(),
            allowed: false,
            reason,
        });
        if rows.len() > 200 {
            rows.remove(0);
        }
    }
}

/// Execute a hook for one plugin. Unknown capabilities, wrong-hook actions and
/// oversized payloads fail closed with an empty outcome and zero effects.
pub fn invoke(id: &str, hook: &str, event: &Value, context: &Value, config: &Value) -> HookOutcome {
    if let Some(script) = config.get("script").and_then(Value::as_str) {
        let ot_hook = match hook {
            "request.transform" => Some("onRequest"),
            "response.transform" => Some("onResponse"),
            "stream.transform" => Some("onStreamEvent"),
            "policy" => Some("policy"),
            _ if plugin_contract::ot_hook_kind(hook).is_some() => Some(hook),
            _ => None,
        };
        let has_ot_hook = [
            "function onRequest",
            "function onResponse",
            "function onStreamEvent",
            "function policy",
            "function onFailure",
            "function onComplete",
        ]
        .iter()
        .any(|marker| script.contains(marker));
        if let Some(ot_hook) = ot_hook.filter(|_| has_ot_hook) {
            // An arbitrary config.script must not inherit a builtin's privileges
            // merely by presenting its ID. The descriptor and embedded source
            // together form the trusted binding (including persisted aliases).
            let capabilities = super::builtin_plugins::embedded_script(id)
                .filter(|trusted| *trusted == script)
                .and_then(|_| super::builtin_plugins::get(id))
                .and_then(|descriptor| descriptor.capabilities)
                .unwrap_or_default();
            return match super::plugin_js_host::execute_ot_hook_with_capabilities(
                script,
                ot_hook,
                event,
                context,
                config,
                id,
                &capabilities,
            ) {
                Ok(outcome) => HookOutcome {
                    value: outcome.body,
                    effects: Vec::new(),
                    bytes: outcome.bytes,
                    headers: outcome.headers,
                },
                Err(reason) => {
                    record_diagnostic(id, hook, config, reason);
                    HookOutcome {
                        value: event.clone(),
                        effects: Vec::new(),
                        bytes: None,
                        headers: Vec::new(),
                    }
                }
            };
        }
        let legacy_hook = match hook {
            "onRequest" => "request.transform",
            "onResponse" => "response.transform",
            other => other,
        };
        return match super::plugin_js_host::execute_script(script, legacy_hook, event, config) {
            Ok(outcome) => outcome,
            Err(reason) => {
                record_diagnostic(id, hook, config, reason);
                HookOutcome {
                    value: event.clone(),
                    effects: Vec::new(),
                    bytes: None,
                    headers: Vec::new(),
                }
            }
        };
    }
    let capabilities: Vec<String> = context
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let effects: Vec<HostEffect> = serde_json::from_value(
        config
            .get("effects")
            .cloned()
            .unwrap_or(Value::Array(Vec::new())),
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
        bytes: None,
        headers: Vec::new(),
    }
}

/// The identifiers are from trusted bindings; never record old or new values.
pub(super) fn record_account_override(id: &str, hook: &str, previous: &str, field: &str) {
    if let Ok(mut rows) = DIAGNOSTICS.lock() {
        rows.push(DiagnosticEntry {
            plugin_id: id.into(),
            hook: hook.into(),
            action: "overrode".into(),
            allowed: true,
            reason: format!("后序账号动作覆盖 {previous} 的字段 {field}"),
        });
        if rows.len() > 200 {
            rows.remove(0);
        }
    }
}

/// Native host failures are metadata only. Capability names and reasons come
/// from host constants, never script messages, URLs, headers or rule contents.
pub(super) fn record_host_diagnostic(id: &str, capability: &'static str, reason: &'static str) {
    if let Ok(mut rows) = DIAGNOSTICS.lock() {
        rows.push(DiagnosticEntry {
            plugin_id: id.chars().take(128).collect(),
            hook: "host".to_string(),
            action: capability.to_string(),
            allowed: false,
            reason: reason.to_string(),
        });
        if rows.len() > 200 {
            rows.remove(0);
        }
    }
}

/// Record only the level and plugin identity. Script-provided message content is
/// intentionally discarded because it can contain prompts, credentials or URLs.
pub fn log(id: &str, level: &str, _message: &str) {
    let safe_level = match level.to_ascii_lowercase().as_str() {
        "error" => "error",
        "warn" | "warning" => "warn",
        "debug" => "debug",
        _ => "info",
    };
    if let Ok(mut rows) = DIAGNOSTICS.lock() {
        rows.push(DiagnosticEntry {
            plugin_id: id.chars().take(128).collect(),
            hook: "host.log".to_string(),
            action: "log".to_string(),
            allowed: true,
            reason: safe_level.to_string(),
        });
        if rows.len() > 200 {
            rows.remove(0);
        }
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
    fn plugin_host_dispatches_ot_hook_and_fails_open() {
        let body = serde_json::json!({"prompt": "original"});
        let context = serde_json::json!({"path": "/v1/chat/completions", "secret": "sk-never-log"});
        let config = serde_json::json!({
            "route": "selected",
            "script": "function onRequest(body, ctx) { return {...body, route:ctx.config.route, path:ctx.path}; }"
        });
        let outcome = invoke("test.ot-hook", "onRequest", &body, &context, &config);
        assert_eq!(
            outcome.value,
            serde_json::json!({
                "prompt": "original", "route": "selected", "path": "/v1/chat/completions"
            })
        );

        let failing = serde_json::json!({
            "script": "function onRequest(body, ctx) { throw new Error(ctx.secret); }"
        });
        let outcome = invoke("test.ot-hook", "onRequest", &body, &context, &failing);
        assert_eq!(outcome.value, body);
        assert!(outcome.effects.is_empty());
        for entry in diagnostics() {
            assert!(!serde_json::to_string(&entry)
                .unwrap()
                .contains("sk-never-log"));
        }
    }

    #[test]
    fn ot_host_capabilities_come_from_descriptor_not_script_config() {
        let body = serde_json::json!({});
        let ungranted = serde_json::json!({
            "capabilities": ["codec.brotli"],
            "script": "function onRequest() { return __host.compressBrotli('e30='); }"
        });
        let outcome = invoke(
            "builtin.request.requestHeaders",
            "onRequest",
            &body,
            &context(&[]),
            &ungranted,
        );
        assert_eq!(outcome.value, serde_json::json!("null"));
        assert!(outcome.bytes.is_none());

        let granted = serde_json::json!({
            "mode": "on",
            "script": super::super::builtin_plugins::embedded_script("builtin.request.compression").unwrap()
        });
        let compression_context = serde_json::json!({
            "base_url": "https://upstream.invalid/v1/responses",
            "headers": {"content-type": "application/json"},
            "rawBodyBase64": "e30="
        });
        let outcome = invoke(
            "builtin.request.compression",
            "onRequest",
            &body,
            &compression_context,
            &granted,
        );
        assert!(outcome.bytes.is_some());
        assert_eq!(
            outcome.headers,
            vec![
                ("content-encoding".into(), Some("br".into())),
                ("content-length".into(), None)
            ]
        );
    }

    #[test]
    fn ot_host_rejects_builtin_id_spoofing() {
        let body = serde_json::json!({"original": true});
        let forged = serde_json::json!({
            "capabilities": ["codec.brotli"],
            "script": "function onRequest() { return JSON.parse(__host.compressBrotli('e30=')); }"
        });
        let outcome = invoke(
            "builtin.request.compression",
            "onRequest",
            &body,
            &context(&["codec.brotli"]),
            &forged,
        );
        assert_eq!(outcome.value, body);
        assert!(outcome.bytes.is_none());
        assert!(outcome.headers.is_empty());
    }

    #[test]
    fn plugin_host_keeps_legacy_handle_contract_compatible() {
        let config = serde_json::json!({
            "script": "function handle(event, config) { return {...event, legacy: config.flag}; }",
            "flag": true,
            "capabilities": ["log"]
        });
        let outcome = invoke(
            "test.legacy",
            "request.transform",
            &serde_json::json!({"value": 1}),
            &context(&["log"]),
            &config,
        );
        assert_eq!(
            outcome.value,
            serde_json::json!({"value": 1, "legacy": true})
        );
    }

    #[test]
    fn plugin_host_rejects_missing_capability() {
        let config = serde_json::json!({"action": "http.fetch", "effects": [
            {"action": "http.fetch", "target": "https://example.test"}
        ]});
        let outcome = invoke(
            "pack",
            "request.transform",
            &serde_json::json!({"a": 1}),
            &context(&[]),
            &config,
        );
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_host_rejects_wrong_hook_action() {
        let config = serde_json::json!({"action": "redact"});
        let outcome = invoke(
            "pack",
            "recovery.decide",
            &serde_json::json!({"a": 1}),
            &context(&["log"]),
            &config,
        );
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_host_bounds_execution_and_effects() {
        let effects: Vec<Value> = (0..plugin_actions::MAX_EFFECTS_PER_HOOK + 1)
            .map(|_| serde_json::json!({"action": "log", "target": "x"}))
            .collect();
        let config = serde_json::json!({"action": "log", "effects": effects});
        let outcome = invoke(
            "pack",
            "request.transform",
            &serde_json::json!({}),
            &context(&["log"]),
            &config,
        );
        assert_eq!(outcome.value, Value::Null);
        assert!(outcome.effects.is_empty());
        let forged = serde_json::json!({"action": "log", "effects": [{"action": "credentials.read", "target": "auth.json"}]});
        let outcome = invoke(
            "pack",
            "request.transform",
            &serde_json::json!({}),
            &context(&["credentials.read"]),
            &forged,
        );
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn plugin_diagnostics_and_audit_redact_secrets() {
        let config = serde_json::json!({"action": "log", "effects": [{"action": "log", "target": "sk-synthetic"}]});
        invoke(
            "pack",
            "request.transform",
            &serde_json::json!({"body": "private request"}),
            &context(&["log"]),
            &config,
        );
        let rows = diagnostics();
        let row = rows.last().expect("diagnostic");
        let serialized = serde_json::to_string(row).unwrap();
        assert!(!serialized.contains("private request"));
        assert!(!serialized.contains("sk-synthetic"));
    }
}
