//! Host capability whitelist and descriptor validation. Unknown capabilities
//! are denied; no filesystem or credential effect is implicitly available.

use crate::services::builtin_plugins::BuiltinPluginDescriptor;

pub const CAPABILITIES: &[&str] = &[
    "log",
    "http.fetch",
    "config.read",
    "config.write",
    "metrics.read",
];

pub const REQUEST_HOOKS: &[&str] = &["request.transform", "request.schedule"];
pub const RESPONSE_HOOKS: &[&str] = &["response.transform"];
pub const RECOVERY_HOOKS: &[&str] = &["recovery.decide", "stream.resume"];

pub fn allows(capability: &str) -> bool {
    CAPABILITIES.contains(&capability)
}

pub fn stage_matches(hook: &str, stage: &str) -> bool {
    match stage {
        "request" => REQUEST_HOOKS.contains(&hook),
        "response" => RESPONSE_HOOKS.contains(&hook),
        "recovery" => RECOVERY_HOOKS.contains(&hook),
        _ => false,
    }
}

pub fn validate_descriptor(descriptor: &BuiltinPluginDescriptor) -> Result<(), String> {
    if descriptor.id.trim().is_empty() {
        return Err("descriptor id is empty".to_string());
    }
    let allowed_lane = matches!(
        descriptor.lane,
        crate::services::builtin_plugins::PluginLane::Request
            | crate::services::builtin_plugins::PluginLane::Response
            | crate::services::builtin_plugins::PluginLane::Recovery
    );
    if !allowed_lane {
        return Err("descriptor lane is not supported".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_whitelist_is_explicit() {
        assert!(allows("log"));
        assert!(!allows("credentials.read"));
        assert!(!allows("fs.read"));
        assert!(stage_matches("request.transform", "request"));
        assert!(!stage_matches("request.transform", "response"));
    }
}
