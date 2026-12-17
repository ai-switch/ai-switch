//! Editor-only v1 → v2 migration. The proxy must not replace an unrecognized pipeline.
use super::{
    invalid, AppError, BTreeSet, DirectionConfig, PipelineConfig, PipelineMode, PluginInstance,
};
use crate::models::route_credential::RouteCredentialFailurePolicy;
use serde_json::{json, Value};

const PIPELINE_VERSION: i64 = 2;
const REQUEST_TRANSFORM_PLUGINS: &[&str] = &[
    "builtin.request.compression",
    "builtin.request.contentRejection",
    "builtin.request.imageLimit",
    "builtin.request.forceReasoning",
    "builtin.request.inlineRemoteImages",
    "builtin.request.turnReminder",
    "builtin.request.customToolCompat",
];

const RESPONSE_PLUGINS: &[&str] = &[
    "builtin.response.plaintextReasoning",
    "builtin.response.crossResourceStrip",
    "builtin.response.encryptedContentCleanup",
];

pub(super) fn unsupported() -> AppError {
    invalid(
        "plugin.pipeline_invalid",
        "账号处理链版本或配置异常，请在账号中检查。",
    )
}

pub(super) fn empty_lane() -> DirectionConfig {
    DirectionConfig {
        mode: PipelineMode::Process,
        chain: Vec::new(),
    }
}

pub(crate) fn editable_pipeline(config: &Value) -> Result<PipelineConfig, AppError> {
    if !config.is_object() {
        return Err(unsupported());
    }
    let original = if let Some(raw) = config.get("pipeline") {
        let raw = raw.as_object().ok_or_else(unsupported)?;
        // Account editors must not silently drop a future lane or an unknown instance field.
        if raw.keys().any(|key| {
            !matches!(
                key.as_str(),
                "version" | "catalog_revision" | "request" | "response" | "recovery"
            )
        }) {
            return Err(unsupported());
        }
        let mut value = raw.clone();
        for name in ["request", "response", "recovery"] {
            let lane = value
                .entry(name)
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or_else(unsupported)?;
            if lane
                .keys()
                .any(|key| !matches!(key.as_str(), "mode" | "chain"))
            {
                return Err(unsupported());
            }
            lane.entry("mode").or_insert_with(|| json!("process"));
            for entry in lane
                .get_mut("chain")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let entry = entry.as_object_mut().ok_or_else(unsupported)?;
                if entry
                    .keys()
                    .any(|key| !matches!(key.as_str(), "id" | "enabled" | "config"))
                {
                    return Err(unsupported());
                }
                entry.entry("enabled").or_insert(Value::Bool(true));
            }
        }
        let original: PipelineConfig =
            serde_json::from_value(Value::Object(value)).map_err(|_| unsupported())?;
        if !matches!(original.version, 1 | PIPELINE_VERSION)
            || !matches!(original.catalog_revision, None | Some(0 | 1))
        {
            return Err(unsupported());
        }
        original
    } else {
        legacy_pipeline(config)
    };
    let pipeline = upgrade_catalog(migrate_pipeline(original, config)?, config);
    for lane in [&pipeline.request, &pipeline.response]
        .into_iter()
        .chain(pipeline.recovery.iter())
    {
        let mut seen = BTreeSet::new();
        if lane
            .chain
            .iter()
            .any(|p| p.id.trim().is_empty() || !seen.insert(&p.id))
        {
            return Err(unsupported());
        }
    }
    Ok(pipeline)
}

fn instance(id: &str, enabled: bool, config: Value) -> PluginInstance {
    PluginInstance {
        id: id.to_owned(),
        enabled,
        config: config.as_object().cloned().expect("object config"),
    }
}

fn upgrade_catalog(mut pipeline: PipelineConfig, config: &Value) -> PipelineConfig {
    if pipeline.catalog_revision == Some(1) {
        return pipeline;
    }
    let mut chain = Vec::new();
    let mut merged: Option<usize> = None;
    let has_images = pipeline
        .request
        .chain
        .iter()
        .any(|p| p.id == "builtin.request.imageProcessing");
    let mut redundant = Vec::new();
    for plugin in std::mem::take(&mut pipeline.request.chain) {
        let key = match plugin.id.as_str() {
            "builtin.request.inlineRemoteImages" => "inline_remote",
            "builtin.request.imageLimit" => "trim_old_images",
            _ => {
                chain.push(plugin);
                continue;
            }
        };
        if has_images {
            redundant.push(plugin);
            continue;
        }
        let index=*merged.get_or_insert_with(||{chain.push(instance("builtin.request.imageProcessing",false,json!({"inline_remote":false,"trim_old_images":false,"max_images":10,"legacy_plugins":[]})));chain.len()-1});
        let entry = &mut chain[index];
        entry.enabled |= plugin.enabled;
        entry.config.insert(key.into(), json!(plugin.enabled));
        entry
            .config
            .get_mut("legacy_plugins")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(serde_json::to_value(plugin).unwrap());
    }
    if !redundant.is_empty() {
        if let Some(entry) = chain
            .iter_mut()
            .find(|p| p.id == "builtin.request.imageProcessing")
        {
            let mut old = entry
                .config
                .get("legacy_plugins")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            old.extend(
                redundant
                    .into_iter()
                    .map(|p| serde_json::to_value(p).unwrap()),
            );
            entry.config.insert("legacy_plugins".into(), json!(old));
        }
    }
    if !chain
        .iter()
        .any(|p| p.id == "builtin.request.requestHeaders")
    {
        if let Some(values) = config.get("headers").and_then(Value::as_object) {
            let mut ua = String::new();
            let mut headers = Vec::new();
            for (name, value) in values {
                if let Some(value) = value.as_str().map(str::trim).filter(|v| !v.is_empty()) {
                    if name.eq_ignore_ascii_case("user-agent") {
                        ua = value.into();
                    } else {
                        headers.push(json!({"name":name,"value":value,"operation":"fill"}));
                    }
                }
            }
            if !ua.is_empty() || !headers.is_empty() {
                if pipeline.request.mode == PipelineMode::Passthrough {
                    for p in &mut chain {
                        p.enabled = false;
                    }
                    pipeline.request.mode = PipelineMode::Process;
                }
                chain.push(instance(
                    "builtin.request.requestHeaders",
                    true,
                    json!({"user_agent":ua,"headers":headers}),
                ));
            }
        }
    }
    pipeline.request.chain = chain;
    pipeline.catalog_revision = Some(1);
    pipeline
}

fn migrate_pipeline(
    mut pipeline: PipelineConfig,
    config: &Value,
) -> Result<PipelineConfig, AppError> {
    if pipeline.version == PIPELINE_VERSION {
        return Ok(pipeline);
    }
    let mut policy =
        RouteCredentialFailurePolicy::from_config_value(config).map_err(|_| unsupported())?;
    if pipeline.request.mode == PipelineMode::Passthrough {
        policy = zero_policy(policy);
    } else {
        for plugin in pipeline.request.chain.iter().filter(|p| p.enabled) {
            apply_schedule_fallback(&mut policy, &plugin.id, &plugin.config);
        }
    }
    policy.validate().map_err(|_| unsupported())?;
    let old_request_mode = pipeline.request.mode;
    let old_schedule: Vec<_> = pipeline
        .request
        .chain
        .iter()
        .filter(|p| p.id.starts_with("builtin.schedule."))
        .cloned()
        .collect();
    pipeline
        .request
        .chain
        .retain(|p| !p.id.starts_with("builtin.schedule."));
    if old_request_mode == PipelineMode::Passthrough {
        for p in &mut pipeline.request.chain {
            p.enabled = false;
        }
    }
    let mut response = Vec::new();
    for mut plugin in std::mem::take(&mut pipeline.response.chain) {
        if RESPONSE_PLUGINS.contains(&plugin.id.as_str()) {
            plugin.id = plugin
                .id
                .replacen("builtin.response.", "builtin.request.", 1);
            plugin.enabled &= pipeline.response.mode != PipelineMode::Passthrough;
            if plugin.enabled {
                pipeline.request.mode = PipelineMode::Process;
            }
            pipeline.request.chain.push(plugin);
        } else {
            response.push(plugin);
        }
    }
    pipeline.response.chain = response;
    let mut chain = recovery_plugins(
        policy,
        config.get("pipeline").is_some() || config.get("failure_policy").is_some(),
    );
    if !old_schedule.is_empty() {
        for plugin in &mut chain {
            plugin
                .config
                .insert("legacy_plugins".into(), json!(old_schedule));
        }
    }
    pipeline.recovery = Some(DirectionConfig {
        mode: old_request_mode,
        chain,
    });
    pipeline
        .request
        .chain
        .retain(|p| p.enabled || !untouched_disabled(p));
    pipeline.version = PIPELINE_VERSION;
    Ok(pipeline)
}

fn untouched_disabled(p: &PluginInstance) -> bool {
    let known = REQUEST_TRANSFORM_PLUGINS.contains(&p.id.as_str())
        || [
            "builtin.request.plaintextReasoning",
            "builtin.request.crossResourceStrip",
            "builtin.request.encryptedContentCleanup",
        ]
        .contains(&p.id.as_str());
    known
        && (p.config.is_empty()
            || json!(p.config) == json!({"mode":"off"})
            || json!(p.config) == json!({"text":""})
            || json!(p.config) == json!({"aggressive_strip":false}))
}

fn recovery_plugins(p: RouteCredentialFailurePolicy, legacy: bool) -> Vec<PluginInstance> {
    let mut result = vec![
        instance(
            "builtin.recovery.retry",
            p.retry_count > 0 || p.failover_enabled || p.stream_prelude_wait_ms > 0,
            json!({
                "retry_count":p.retry_count,"retry_interval_ms":p.retry_interval_ms,"max_retry_elapsed_seconds":p.max_retry_elapsed_seconds,
                "capacity_retry_interval_ms":p.capacity_retry_interval_ms,"retry_class_limits":p.retry_class_limits,
                "failover_enabled":p.failover_enabled,"stream_prelude_wait_ms":p.stream_prelude_wait_ms,"legacy_matching":legacy
            }),
        ),
        instance(
            "builtin.recovery.accountHealth",
            p.cooldown_enabled || p.error_status_enabled,
            json!({
                "cooldown_enabled":p.cooldown_enabled,"cooldown_seconds":p.cooldown_seconds,
                "semantic_error_threshold":p.semantic_error_threshold,"error_status_enabled":p.error_status_enabled
            }),
        ),
    ];
    if p.stream_continue_enabled || p.stream_salvage_enabled {
        result.push(instance("builtin.recovery.stream", true, json!({
            "stream_continue_enabled":p.stream_continue_enabled,"stream_continue_max":p.stream_continue_max,
            "stream_salvage_enabled":p.stream_salvage_enabled,"retry_count":p.retry_count,"retry_interval_ms":p.retry_interval_ms,
            "max_retry_elapsed_seconds":p.max_retry_elapsed_seconds,"capacity_retry_interval_ms":p.capacity_retry_interval_ms,
            "retry_class_limits":p.retry_class_limits,"failover_enabled":p.failover_enabled
        })));
    }
    result
}

/// Production migration of accounts created before versioned pipelines.
fn legacy_pipeline(config: &Value) -> PipelineConfig {
    let mut request = Vec::new();
    let mut response = Vec::new();
    let get = |key: &str| config.get(key);
    if let Some(mode) = get("request_brotli_compression").and_then(Value::as_str) {
        if mode != "off" {
            request.push(instance(
                "builtin.request.compression",
                true,
                json!({ "mode": mode }),
            ));
        }
    }
    if get("content_rejection_compat").and_then(Value::as_str) == Some("trim_old_tool_outputs") {
        request.push(instance(
            "builtin.request.contentRejection",
            true,
            json!({}),
        ));
    }
    if get("image_limit_compat").and_then(Value::as_str) == Some("trim_old_images") {
        request.push(instance("builtin.request.imageLimit", true, json!({})));
    }
    if get("force_reasoning_content").and_then(Value::as_bool) == Some(true) {
        request.push(instance("builtin.request.forceReasoning", true, json!({})));
    }
    if get("inline_remote_images").and_then(Value::as_bool) == Some(true) {
        request.push(instance(
            "builtin.request.inlineRemoteImages",
            true,
            json!({}),
        ));
    }
    if get("turn_reminder").and_then(Value::as_bool) == Some(true) {
        request.push(instance(
            "builtin.request.turnReminder",
            true,
            json!({ "text": get("turn_reminder_text").and_then(Value::as_str).unwrap_or("") }),
        ));
    }
    if get("responses_custom_tool_compat").and_then(Value::as_bool) == Some(true) {
        request.push(instance(
            "builtin.request.customToolCompat",
            true,
            json!({}),
        ));
    }
    if let Some(mode) = get("responses_plaintext_reasoning_compat").and_then(Value::as_str) {
        if mode != "off" {
            response.push(instance(
                "builtin.response.plaintextReasoning",
                true,
                json!({ "mode": mode }),
            ));
        }
    }
    if let Some(mode) = get("responses_cross_resource_strip").and_then(Value::as_str) {
        if mode != "off" {
            response.push(instance(
                "builtin.response.crossResourceStrip",
                true,
                json!({ "mode": mode }),
            ));
        }
    }
    if get("request_brotli_compression").is_none()
        && config
            .get("base_url")
            .and_then(Value::as_str)
            .and_then(|s| url::Url::parse(s.trim()).ok())
            .as_ref()
            .is_some_and(crate::services::request_compression::automatic_origin)
    {
        request.push(instance(
            "builtin.request.compression",
            true,
            json!({"mode":"auto"}),
        ));
    }
    if crate::services::responses_cross_resource_strip::enabled(config)
        && get("responses_cross_resource_strip").is_none()
    {
        response.push(instance(
            "builtin.response.crossResourceStrip",
            true,
            json!({"mode":"auto"}),
        ));
    }
    if crate::services::responses_plaintext_reasoning::enabled(config)
        && get("responses_plaintext_reasoning_compat").is_none()
        && !response
            .iter()
            .any(|p| p.id == "builtin.response.plaintextReasoning")
    {
        // explicit off always wins; only the unset/auto case uses the host list
        response.push(instance(
            "builtin.response.plaintextReasoning",
            true,
            json!({ "mode": "auto" }),
        ));
    }
    if get("responses_encrypted_content_cleanup").and_then(Value::as_bool) == Some(true) {
        response.push(instance(
            "builtin.response.encryptedContentCleanup",
            true,
            json!({ "aggressive_strip": get("responses_encrypted_content_aggressive_strip").and_then(Value::as_bool).unwrap_or(false) }),
        ));
    }
    PipelineConfig {
        version: 1,
        catalog_revision: None,
        recovery: None,
        request: DirectionConfig {
            mode: PipelineMode::Process,
            chain: request,
        },
        response: DirectionConfig {
            mode: PipelineMode::Process,
            chain: response,
        },
    }
}

fn zero_policy(mut policy: RouteCredentialFailurePolicy) -> RouteCredentialFailurePolicy {
    policy.retry_count = 0;
    policy.retry_class_limits = Default::default();
    policy.capacity_retry_interval_ms = 0;
    policy.max_retry_elapsed_seconds = 0;
    policy.cooldown_enabled = false;
    policy.error_status_enabled = false;
    policy.stream_continue_enabled = false;
    policy.stream_salvage_enabled = false;
    policy.failover_enabled = false;
    policy.stream_prelude_wait_ms = 0;
    policy
}

fn apply_schedule_fallback(
    policy: &mut RouteCredentialFailurePolicy,
    id: &str,
    fields: &serde_json::Map<String, Value>,
) {
    let u32_cfg = |key: &str, fallback: u32| -> u32 {
        fields
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(fallback)
    };
    match id {
        "builtin.schedule.retry" => {
            policy.retry_count = u32_cfg("retry_count", policy.retry_count);
            policy.retry_interval_ms = u32_cfg("retry_interval_ms", policy.retry_interval_ms);
            policy.max_retry_elapsed_seconds = u32_cfg(
                "max_retry_elapsed_seconds",
                policy.max_retry_elapsed_seconds,
            );
            policy.capacity_retry_interval_ms = u32_cfg(
                "capacity_retry_interval_ms",
                policy.capacity_retry_interval_ms,
            );
            if let Some(limits) = fields.get("retry_class_limits") {
                if let Ok(parsed) = serde_json::from_value(limits.clone()) {
                    policy.retry_class_limits = parsed;
                }
            }
        }
        "builtin.schedule.semanticThreshold" => {
            policy.semantic_error_threshold = u32_cfg("value", policy.semantic_error_threshold)
        }
        "builtin.schedule.cooldown" => {
            policy.cooldown_enabled = true;
            policy.cooldown_seconds = u32_cfg("seconds", policy.cooldown_seconds);
        }
        "builtin.schedule.errorStatus" => policy.error_status_enabled = true,
        "builtin.schedule.streamPrelude" => {
            policy.stream_prelude_wait_ms = u32_cfg("ms", policy.stream_prelude_wait_ms)
        }
        "builtin.schedule.streamSalvage" => policy.stream_salvage_enabled = true,
        "builtin.schedule.streamContinue" => {
            policy.stream_continue_enabled = true;
            policy.stream_continue_max = u32_cfg("max", policy.stream_continue_max);
        }
        "builtin.schedule.failover" => policy.failover_enabled = true,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{builtin_plugins, plugin_middleware};

    #[test]
    fn plugin_migration_legacy_retry_without_explicit_rules_keeps_the_original_classifier() {
        let pipeline = editable_pipeline(&json!({"failure_policy":{"retry_count":4}})).unwrap();
        let event = json!({"phase":"before_output","status":503,"message":"try later"});
        assert!(plugin_middleware::failure_actions(&pipeline, &event, &json!({})).is_empty());
        let mut explicit = pipeline;
        explicit.recovery.as_mut().unwrap().chain[0]
            .config
            .insert("rules".into(), json!([]));
        assert_eq!(
            plugin_middleware::failure_actions(&explicit, &event, &json!({}))[0].1["type"],
            "return"
        );
    }

    #[test]
    fn plugin_migration_v1_request_passthrough_still_allows_unrelated_response_changes() {
        let pipeline = editable_pipeline(&json!({"pipeline":{"version":1,
            "request":{"mode":"passthrough","chain":[{"id":"builtin.schedule.retry","enabled":true,"config":{"retry_count":5}}]},
            "response":{"mode":"process","chain":[]}}})).unwrap();
        let recovery = pipeline.recovery.as_ref().unwrap();
        assert_eq!(recovery.mode, PipelineMode::Passthrough);
        assert!(recovery.chain.iter().all(|item| !item.enabled));
        builtin_plugins::validate(&pipeline).unwrap();
    }

    #[test]
    fn plugin_migration_matches_endpoint_rules_and_rejects_bad_schedule_values() {
        for (url, expected) in [
            ("https://ps.air-outer.com:444/v1", false),
            ("https://PS.AIR-OUTER.COM:443/v1", true),
            ("https://ps.air-outer.com:443@other.invalid", false),
        ] {
            let pipeline = editable_pipeline(&json!({"base_url":url})).unwrap();
            assert_eq!(
                pipeline
                    .request
                    .chain
                    .iter()
                    .any(|item| item.id == "builtin.request.compression"),
                expected,
                "{url}"
            );
        }
        let invalid = json!({"pipeline":{"version":1,"request":{"chain":[
            {"id":"builtin.schedule.retry","config":{"retry_count":50}}]}}});
        assert!(editable_pipeline(&invalid).is_err());
        assert!(editable_pipeline(&json!({"failure_policy":{"retry_count":900}})).is_err());
    }
}
