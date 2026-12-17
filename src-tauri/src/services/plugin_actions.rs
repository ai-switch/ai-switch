//! Host effects requested by middleware. Every effect is explicit and can be
//! denied before any state changes.

mod account_events;
pub(crate) use account_events::AccountHooks;

use std::collections::BTreeMap;
use std::path::PathBuf;

// The last disable epoch of each installation, keyed by workspace + package.
// Only in-flight scopes need it; durable account grants survive a global toggle.
pub(crate) static LIFECYCLE: tokio::sync::RwLock<BTreeMap<PathBuf, uuid::Uuid>> =
    tokio::sync::RwLock::const_new(BTreeMap::new());

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostEffect {
    pub action: String,
    #[serde(default)]
    pub target: String,
}

pub const MAX_EFFECTS_PER_HOOK: usize = 16;
pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;

/// Actions that can never be granted regardless of declared capabilities.
const FORBIDDEN: &[&str] = &[
    "credentials.read",
    "credentials.write",
    "fs.read",
    "fs.write",
    "process.exec",
    "env.read",
];

pub fn validate_effects(effects: &[HostEffect], capabilities: &[String]) -> Result<(), String> {
    if effects.len() > MAX_EFFECTS_PER_HOOK {
        return Err("too many effects".to_string());
    }
    for effect in effects {
        if FORBIDDEN.contains(&effect.action.as_str()) {
            return Err(format!("forbidden action: {}", effect.action));
        }
        let capability = match effect.action.as_str() {
            "log" => "log",
            "http.fetch" => "http.fetch",
            "config.read" => "config.read",
            "config.write" => "config.write",
            "metrics.read" => "metrics.read",
            other => return Err(format!("unknown action: {other}")),
        };
        if !capabilities.iter().any(|item| item == capability) {
            return Err(format!("missing capability: {capability}"));
        }
    }
    Ok(())
}

pub fn effect_value(effects: &[HostEffect]) -> Value {
    serde_json::to_value(effects).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_effects_are_rejected_without_state_change() {
        let effects = vec![HostEffect { action: "credentials.read".into(), target: "auth.json".into() }];
        assert!(validate_effects(&effects, &["credentials.read".into()]).is_err());
        let too_many: Vec<HostEffect> = (0..MAX_EFFECTS_PER_HOOK + 1)
            .map(|_| HostEffect { action: "log".into(), target: "x".into() })
            .collect();
        assert!(validate_effects(&too_many, &["log".into()]).is_err());
    }

    #[test]
    fn allowed_effects_need_matching_capability() {
        let effects = vec![HostEffect { action: "http.fetch".into(), target: "https://example.test".into() }];
        assert!(validate_effects(&effects, &["log".into()]).is_err());
        assert!(validate_effects(&effects, &["http.fetch".into()]).is_ok());
    }
}
