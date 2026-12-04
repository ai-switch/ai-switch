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

pub const OT_HOST_CAPABILITIES: &[&str] = &[
    "codec.brotli",
    "network.image",
    "diagnostics.log",
    "policy.configure",
];

pub const REQUEST_HOOKS: &[&str] = &["request.transform", "request.schedule"];
pub const RESPONSE_HOOKS: &[&str] = &["response.transform"];
pub const RECOVERY_HOOKS: &[&str] = &["recovery.decide", "stream.resume"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtHookKind {
    Policy,
    Request,
    Response,
    StreamEvent,
    Lifecycle,
}

pub fn ot_hook_kind(hook: &str) -> Option<OtHookKind> {
    match hook {
        "policy" => Some(OtHookKind::Policy),
        "onRequest" => Some(OtHookKind::Request),
        "onResponse" => Some(OtHookKind::Response),
        "onStreamEvent" => Some(OtHookKind::StreamEvent),
        "onRequestHeaders" | "onResponseHeaders" | "onFailure" | "onComplete" => {
            Some(OtHookKind::Lifecycle)
        }
        _ => None,
    }
}

pub fn allows(capability: &str) -> bool {
    CAPABILITIES.contains(&capability)
}

/// Host APIs that have an external effect or privileged computation are tied
/// to the same capability names declared by builtin and pack manifests.
pub fn host_capability_allowed(capabilities: &[String], capability: &str) -> bool {
    OT_HOST_CAPABILITIES.contains(&capability)
        && capabilities.iter().any(|granted| granted == capability)
}

pub fn stage_matches(hook: &str, stage: &str) -> bool {
    let ot_kind = ot_hook_kind(hook);
    match stage {
        "request" => REQUEST_HOOKS.contains(&hook) || ot_kind == Some(OtHookKind::Request),
        "response" => RESPONSE_HOOKS.contains(&hook) || ot_kind == Some(OtHookKind::Response),
        "stream" => ot_kind == Some(OtHookKind::StreamEvent),
        "policy" => ot_kind == Some(OtHookKind::Policy),
        "recovery" => {
            RECOVERY_HOOKS.contains(&hook)
                || matches!(ot_kind, Some(OtHookKind::Policy | OtHookKind::StreamEvent))
        }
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
    fn ot_hook_contract_and_capability_whitelist_are_explicit() {
        assert!(allows("log"));
        assert!(!allows("credentials.read"));
        assert!(!allows("fs.read"));
        assert!(host_capability_allowed(
            &["codec.brotli".into()],
            "codec.brotli"
        ));
        assert!(!host_capability_allowed(
            &["codec.brotli".into()],
            "network.image"
        ));
        assert!(!host_capability_allowed(&["fs.read".into()], "fs.read"));
        assert!(stage_matches("request.transform", "request"));
        assert!(!stage_matches("request.transform", "response"));
        assert!(stage_matches("policy", "policy"));
        assert!(stage_matches("onRequest", "request"));
        assert!(stage_matches("onResponse", "response"));
        assert!(stage_matches("onStreamEvent", "stream"));
        assert!(!stage_matches("onResponse", "request"));
        assert!(!stage_matches("policy", "request"));
    }
}
