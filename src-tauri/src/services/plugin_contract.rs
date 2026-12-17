//! Host capability whitelist and descriptor validation. Unknown capabilities
//! are denied; no filesystem or credential effect is implicitly available.

use crate::services::builtin_plugins::BuiltinPluginDescriptor;
use serde_json::{Map, Value};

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

pub fn validate_descriptor(d: &BuiltinPluginDescriptor) -> Result<(), String> {
    const CAPABILITIES: &[&str] = &[
        "request.transform",
        "response.transform",
        "stream.transform",
        "policy.configure",
        "retry.request",
        "stream.continue",
        "account.read",
        "account.write",
        "state.read",
        "state.write",
        "codec.brotli",
        "network.image",
        "diagnostics.log",
    ];
    const STAGES: &[&str] = &[
        "policy", "perAttempt", "inlineRemote", "imageLimit", "preBridge", "forceReasoning",
        "postBridgeCross", "postBridgePlaintext", "postBridgeEncrypted", "postBridgeReminder",
        "wire", "retryRecovery", "response",
    ];
    let hooks = d.hooks.as_deref().unwrap_or_default();
    let capabilities = d.capabilities.as_deref().unwrap_or_default();
    if d.api_version.unwrap_or(1) != 1 || d.id.trim().is_empty() || d.config_fields.len() > 64
        || hooks.is_empty() || hooks.len() > 16 || hooks.iter().any(|h| ot_hook_kind(h).is_none())
        || capabilities.len() > 32 || capabilities.iter().any(|c| !CAPABILITIES.contains(&c.as_str()))
        || std::iter::once(&d.stage).chain(d.stages.iter().flatten()).any(|s| !STAGES.contains(&s.as_str()))
        || [d.policy_domain.as_deref(), d.rule_editor.as_deref()].into_iter().flatten()
            .any(|s| !matches!(s, "" | "retry" | "health" | "stream"))
        || d.defaults.contains_key("script") || d.config_fields.iter().any(|field| field.key == "script") {
        return Err("不支持的中间件版本、阶段、能力或参数。".into());
    }
    validate_config(d, &d.defaults)?;
    if let (Some(editor), Some(rules)) = (d.rule_editor.as_deref(), d.defaults.get("rules")) {
        super::failure_rules::ot::validate_for_editor(editor, rules)?;
    }
    Ok(())
}

/// Validate configured fields against the same descriptor the UI renders.
pub(super) fn validate_config(
    descriptor: &BuiltinPluginDescriptor,
    config: &Map<String, Value>,
) -> Result<(), String> {
    for field in &descriptor.config_fields {
        let Some(value) = config
            .get(&field.key)
            .or_else(|| descriptor.defaults.get(&field.key))
        else {
            continue;
        };
        match field.kind.as_str() {
            "userAgent" => {
                let agent = value.as_str().ok_or("User-Agent 必须是文本")?;
                axum::http::HeaderValue::from_str(agent)
                    .map_err(|_| "User-Agent 包含无效请求头字符")?;
            }
            "headers" => validate_headers(value)?,
            "number" if field.min.is_some() || field.max.is_some() => {
                let number = value
                    .as_u64()
                    .ok_or_else(|| format!("{} 必须是非负整数", field.label))?;
                if field
                    .min
                    .as_ref()
                    .and_then(Value::as_u64)
                    .is_some_and(|min| number < min)
                    || field
                        .max
                        .as_ref()
                        .and_then(Value::as_u64)
                        .is_some_and(|max| number > max)
                {
                    return Err(format!("{} 超出允许范围", field.label));
                }
            }
            "bool" if !value.is_boolean() => return Err(format!("{} 必须是开关值", field.label)),
            _ => {}
        }
    }
    if descriptor
        .capabilities
        .iter()
        .flatten()
        .any(|cap| cap == "policy.configure")
    {
        // Deserialization applies the normal policy defaults and ignores non-policy keys.
        let policy: crate::models::route_credential::RouteCredentialFailurePolicy =
            serde_json::from_value(Value::Object(config.clone())).map_err(|e| e.to_string())?;
        policy.validate()?;
    }
    Ok(())
}

fn validate_headers(value: &Value) -> Result<(), String> {
    use axum::http::{HeaderName, HeaderValue};
    let rows = value.as_array().ok_or("请求头规则必须是数组")?;
    if rows.len() > 64 {
        return Err("最多 64 条请求头规则".into());
    }
    let mut names = std::collections::HashSet::new();
    for row in rows {
        let name = row["name"].as_str().unwrap_or_default().trim();
        let header = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("请求头名称无效：{name}"))?;
        let operation = row["operation"].as_str().unwrap_or("fill");
        if !matches!(operation, "fill" | "set" | "remove") {
            return Err("请求头操作无效".into());
        }
        if matches!(
            header.as_str(),
            "host"
                | "content-length"
                | "content-encoding"
                | "transfer-encoding"
                | "connection"
                | "accept-encoding"
        ) || (operation != "fill" && super::plugin_middleware::sensitive_header(name))
        {
            return Err(format!("{name} 由宿主管理，不能执行此操作"));
        }
        if !names.insert(header) {
            return Err(format!("请求头重复：{name}"));
        }
        if operation != "remove" {
            let text = row["value"].as_str().ok_or("请求头值必须是文本")?;
            if text.len() > 8192 {
                return Err("请求头值不能超过 8192 字节".into());
            }
            HeaderValue::from_str(text).map_err(|_| format!("请求头 {name} 的值无效"))?;
        }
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
