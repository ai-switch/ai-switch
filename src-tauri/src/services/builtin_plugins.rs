//! Builtin pipeline middleware catalog. The JavaScript runtime that executes
//! these descriptors is installed in C3; this module is the stable contract
//! used by the settings UI and by pack validation.

use crate::error::AppError;
use crate::models::pipeline::PipelineConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginLane {
    Request,
    Response,
    Recovery,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Transform,
    Schedule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConfigField {
    pub key: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinPluginDescriptor {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub lane: PluginLane,
    pub kind: PluginKind,
    pub stage: String,
    #[serde(default)]
    pub config_fields: Vec<PluginConfigField>,
    #[serde(default)]
    pub defaults: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub limitations: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_editor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_limits_editor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_rules: Option<serde_json::Value>,
}

const MANIFEST: &str = include_str!("builtin_plugins/scripts/manifest.json");

pub fn list() -> Vec<BuiltinPluginDescriptor> {
    let mut rows: Vec<BuiltinPluginDescriptor> = serde_json::from_str(MANIFEST)
        .expect("embedded builtin plugin manifest must match its descriptor schema");
    rows.sort_by(|left, right| left.id.cmp(&right.id));
    rows
}

/// Resolve legacy persisted response IDs to the canonical manifest descriptor.
fn manifest_id(id: &str) -> &str {
    match id {
        "builtin.request.imageLimit" | "builtin.request.inlineRemoteImages" => {
            "builtin.request.imageProcessing"
        }
        "builtin.response.plaintextReasoning" => "builtin.request.plaintextReasoning",
        "builtin.response.crossResourceStrip" => "builtin.request.crossResourceStrip",
        "builtin.response.encryptedContentCleanup" => "builtin.request.encryptedContentCleanup",
        _ => id,
    }
}

pub fn get(id: &str) -> Option<BuiltinPluginDescriptor> {
    let mut descriptor = list()
        .into_iter()
        .find(|descriptor| descriptor.id == manifest_id(id))?;
    if descriptor.id != id {
        descriptor.id = id.to_string();
        if id == "builtin.request.imageLimit" || id == "builtin.request.inlineRemoteImages" {
            descriptor.stage = if id.ends_with("imageLimit") {
                "imageLimit"
            } else {
                "inlineRemote"
            }
            .into();
            descriptor.stages = None;
            descriptor.hooks = Some(if id.ends_with("imageLimit") {
                vec!["onRequest".into(), "onFailure".into()]
            } else {
                vec!["onRequest".into()]
            });
            descriptor.defaults.clear();
            if id.ends_with("imageLimit") {
                if let Some(capabilities) = &mut descriptor.capabilities {
                    capabilities.retain(|capability| capability != "network.image");
                }
            }
        }
        if id.starts_with("builtin.response.") {
            descriptor.lane = PluginLane::Response;
            descriptor.stage = "response".into();
            descriptor.stages = None;
            descriptor.hooks = Some(vec!["onResponse".into()]);
            if let Some(capabilities) = &mut descriptor.capabilities {
                for capability in capabilities {
                    if capability == "request.transform" {
                        *capability = "response.transform".into();
                    }
                }
            }
        }
    }
    Some(descriptor)
}

pub fn is_known_builtin(id: &str) -> bool {
    get(id).is_some()
}

pub fn stage_for(id: &str) -> String {
    get(id)
        .map(|descriptor| descriptor.stage)
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn embedded_sources() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "builtin.request.requestHeaders",
            include_str!("builtin_plugins/scripts/builtin.request.requestHeaders.js"),
        ),
        (
            "builtin.request.imageProcessing",
            include_str!("builtin_plugins/scripts/builtin.request.imageProcessing.js"),
        ),
        (
            "builtin.recovery.retry",
            include_str!("builtin_plugins/scripts/builtin.recovery.retry.js"),
        ),
        (
            "builtin.recovery.stream",
            include_str!("builtin_plugins/scripts/builtin.recovery.stream.js"),
        ),
        (
            "builtin.recovery.accountHealth",
            include_str!("builtin_plugins/scripts/builtin.recovery.accountHealth.js"),
        ),
        (
            "builtin.request.plaintextReasoning",
            include_str!("builtin_plugins/scripts/builtin.response.plaintextReasoning.js"),
        ),
        (
            "builtin.request.crossResourceStrip",
            include_str!("builtin_plugins/scripts/builtin.response.crossResourceStrip.js"),
        ),
        (
            "builtin.request.encryptedContentCleanup",
            include_str!("builtin_plugins/scripts/builtin.response.encryptedContentCleanup.js"),
        ),
        (
            "builtin.request.compression",
            include_str!("builtin_plugins/scripts/builtin.request.compression.js"),
        ),
        (
            "builtin.request.contentRejection",
            include_str!("builtin_plugins/scripts/builtin.request.contentRejection.js"),
        ),
        (
            "builtin.request.imageLimit",
            include_str!("builtin_plugins/scripts/builtin.request.imageLimit.js"),
        ),
        (
            "builtin.request.forceReasoning",
            include_str!("builtin_plugins/scripts/builtin.request.forceReasoning.js"),
        ),
        (
            "builtin.request.inlineRemoteImages",
            include_str!("builtin_plugins/scripts/builtin.request.inlineRemoteImages.js"),
        ),
        (
            "builtin.request.turnReminder",
            include_str!("builtin_plugins/scripts/builtin.request.turnReminder.js"),
        ),
        (
            "builtin.request.customToolCompat",
            include_str!("builtin_plugins/scripts/builtin.request.customToolCompat.js"),
        ),
        (
            "builtin.schedule.retry",
            include_str!("builtin_plugins/scripts/builtin.schedule.retry.js"),
        ),
        (
            "builtin.schedule.semanticThreshold",
            include_str!("builtin_plugins/scripts/builtin.schedule.semanticThreshold.js"),
        ),
        (
            "builtin.schedule.cooldown",
            include_str!("builtin_plugins/scripts/builtin.schedule.cooldown.js"),
        ),
        (
            "builtin.schedule.errorStatus",
            include_str!("builtin_plugins/scripts/builtin.schedule.errorStatus.js"),
        ),
        (
            "builtin.schedule.streamPrelude",
            include_str!("builtin_plugins/scripts/builtin.schedule.streamPrelude.js"),
        ),
        (
            "builtin.schedule.streamSalvage",
            include_str!("builtin_plugins/scripts/builtin.schedule.streamSalvage.js"),
        ),
        (
            "builtin.schedule.streamContinue",
            include_str!("builtin_plugins/scripts/builtin.schedule.streamContinue.js"),
        ),
        (
            "builtin.schedule.failover",
            include_str!("builtin_plugins/scripts/builtin.schedule.failover.js"),
        ),
        (
            "builtin.response.plaintextReasoning",
            include_str!("builtin_plugins/scripts/builtin.response.plaintextReasoning.js"),
        ),
        (
            "builtin.response.crossResourceStrip",
            include_str!("builtin_plugins/scripts/builtin.response.crossResourceStrip.js"),
        ),
        (
            "builtin.response.encryptedContentCleanup",
            include_str!("builtin_plugins/scripts/builtin.response.encryptedContentCleanup.js"),
        ),
    ]
}

pub fn embedded_script(id: &str) -> Option<&'static str> {
    embedded_sources()
        .into_iter()
        .find(|(candidate, _)| *candidate == id)
        .map(|(_, script)| script)
}

pub fn validate(pipeline: &PipelineConfig) -> Result<(), AppError> {
    crate::models::pipeline::validate_pipeline(pipeline)?;
    let directions = [
        (PluginLane::Request, Some(&pipeline.request)),
        (PluginLane::Response, Some(&pipeline.response)),
        (PluginLane::Recovery, pipeline.recovery.as_ref()),
    ];
    for (lane, direction) in directions {
        let Some(direction) = direction else { continue };
        for item in &direction.chain {
            let invalid = |code, message| AppError::Validation {
                code,
                message,
                details: Some(item.id.clone()),
                recoverable: true,
            };
            if let Some(id) = item.id.strip_prefix("pack:") {
                crate::models::plugin::validate_pack_id(id)?;
                if item.config.contains_key("script") {
                    return Err(invalid("validation.pipeline.config", "账号不能替换插件包脚本。".into()));
                }
            }
            let Some(descriptor) = super::plugin_middleware::descriptor(&item.id) else {
                // Preserve dormant references when a package is disabled or removed.
                if item.id.starts_with("pack:") { continue; }
                return Err(invalid("validation.pipeline.unknown_plugin", format!("未知插件 {}。", item.id)));
            };
            if descriptor.lane != lane && !(descriptor.lane == PluginLane::Both && lane != PluginLane::Recovery) {
                return Err(invalid("validation.pipeline.unknown_plugin", format!("插件 {} 不属于 {lane:?} 方向。", item.id)));
            }
            super::plugin_contract::validate_config(&descriptor, &item.config)
                .map_err(|message| invalid("validation.pipeline.config", message))?;
            if let (Some(editor), Some(rules)) =
                (descriptor.rule_editor.as_deref(), item.config.get("rules"))
            {
                super::failure_rules::ot::validate_for_editor(editor, rules)
                    .map_err(|message| invalid("validation.pipeline.rules", message))?;
            }
        }
    }
    Ok(())
}

/// V2 policy is owned by enabled script plugins, not stale legacy flags.
pub fn effective_policy(
    config_json: &str,
) -> crate::models::route_credential::RouteCredentialFailurePolicy {
    policy_for_config(config_json, "request")
}

pub fn stream_policy(
    config_json: &str,
) -> crate::models::route_credential::RouteCredentialFailurePolicy {
    policy_for_config(config_json, "stream")
}

fn policy_for_config(
    config_json: &str,
    domain: &str,
) -> crate::models::route_credential::RouteCredentialFailurePolicy {
    use crate::models::pipeline::{has_explicit_pipeline, resolve_pipeline};
    use crate::models::route_credential::RouteCredentialFailurePolicy as Policy;
    if !has_explicit_pipeline(config_json) {
        return Policy::from_config_json(config_json);
    }
    let mut policy = Policy::default();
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
    let Ok(Some(pipeline)) = resolve_pipeline(config_json) else {
        return policy;
    };
    let mut seen = std::collections::HashSet::new();
    for entry in super::plugin_middleware::enabled(&pipeline) {
        if !seen.insert(&entry.id) {
            continue;
        }
        let entries = vec![(
            entry.id.clone(),
            serde_json::Value::Object(entry.config.clone()),
        )];
        let Some(patch) = super::plugin_middleware::policy_chain(
            &entries,
            &serde_json::json!({"domain":domain,"phase":"policy"}),
        ) else {
            continue;
        };
        let Some(patch) = patch.as_object() else {
            continue;
        };
        let mut merged = serde_json::to_value(policy).unwrap_or_default();
        if let Some(map) = merged.as_object_mut() {
            for (key, value) in patch {
                if map.contains_key(key) && !value.is_null() {
                    map.insert(key.clone(), value.clone());
                }
            }
        }
        match serde_json::from_value::<Policy>(merged)
            .ok()
            .filter(|p| p.validate().is_ok())
        {
            Some(next) => policy = next,
            None => super::plugin_host::record_host_diagnostic(
                &entry.id,
                "policy.configure",
                "invalid policy patch",
            ),
        }
    }
    policy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_is_stable_and_validates() {
        let rows = list();
        assert!(rows.len() >= 13);
        assert_eq!(stage_for("builtin.recovery.retry"), "policy");
        assert!(is_known_builtin("builtin.request.compression"));
        assert!(!is_known_builtin("builtin.request.unknown"));
        assert!(embedded_sources().len() >= 25);
        assert!(embedded_script("builtin.recovery.retry").is_some_and(|s| s.contains("policy")));
        assert!(embedded_script("builtin.request.unknown").is_none());
    }

    #[test]
    fn descriptors_match_manifest_and_resolve_embedded_sources() {
        use std::collections::HashSet;

        let manifest: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("builtin_plugins/scripts/manifest.json")).unwrap();
        let catalog = list();
        assert_eq!(manifest.len(), 13);
        assert_eq!(catalog.len(), manifest.len());

        let manifest_ids: HashSet<&str> = manifest
            .iter()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            manifest_ids.len(),
            manifest.len(),
            "manifest ids must be unique"
        );

        let source_ids: HashSet<&str> = embedded_sources().iter().map(|(id, _)| *id).collect();
        assert_eq!(
            source_ids.len(),
            embedded_sources().len(),
            "embedded source ids must be unique"
        );

        for expected in &manifest {
            let id = expected["id"].as_str().unwrap();
            let descriptor =
                get(id).unwrap_or_else(|| panic!("manifest descriptor missing from catalog: {id}"));
            let actual = serde_json::to_value(descriptor).unwrap();

            for field in [
                "id",
                "name",
                "description",
                "lane",
                "kind",
                "stage",
                "config_fields",
                "limitations",
                "api_version",
                "hooks",
                "stages",
                "capabilities",
                "policy_domain",
                "rule_editor",
                "class_limits_editor",
                "legacy_rules",
            ] {
                if let Some(expected_value) = expected.get(field) {
                    assert_eq!(actual.get(field), Some(expected_value), "{id}.{field}");
                }
            }

            let expected_defaults = expected["defaults"].as_object().unwrap();
            let actual_defaults = actual["defaults"].as_object().unwrap();
            for (key, expected_value) in expected_defaults {
                if key == "rules" && expected["rule_editor"].is_string() {
                    continue; // Rules are supplied by the target failure-rules service.
                }
                assert_eq!(
                    actual_defaults.get(key),
                    Some(expected_value),
                    "{id}.defaults.{key}"
                );
            }

            let source =
                embedded_script(id).unwrap_or_else(|| panic!("manifest source missing: {id}"));
            assert!(!source.trim().is_empty(), "embedded source is empty: {id}");
        }

        assert_eq!(stage_for("builtin.request.compression"), "wire");
        assert_eq!(stage_for("builtin.recovery.retry"), "policy");
        assert_eq!(
            embedded_script("builtin.request.plaintextReasoning"),
            embedded_script("builtin.response.plaintextReasoning"),
            "response aliases must keep existing persisted chain ids while routing to the same source",
        );
        let legacy_response = get("builtin.response.plaintextReasoning").unwrap();
        assert_eq!(legacy_response.lane, PluginLane::Response);
        assert_eq!(legacy_response.stage, "response");
        assert_eq!(legacy_response.hooks, Some(vec!["onResponse".into()]));
        assert!(legacy_response
            .capabilities
            .unwrap()
            .contains(&"response.transform".into()));
        assert_eq!(
            stage_for("builtin.request.plaintextReasoning"),
            "postBridgePlaintext"
        );
        assert!(is_known_builtin("builtin.response.plaintextReasoning"));
        assert!(embedded_script("builtin.schedule.retry").is_some());
    }

    #[test]
    fn unknown_builtin_is_rejected() {
        let pipeline: PipelineConfig = serde_json::from_str(
            r#"{"version":2,"request":{"mode":"process","chain":[{"id":"builtin.request.unknown","enabled":true,"config":{}}]},"response":{"mode":"process","chain":[]}}"#,
        )
        .unwrap();
        assert!(validate(&pipeline).is_err());
    }
}

#[cfg(test)]
#[path = "builtin_plugins/real_script_tests.rs"]
mod real_script_tests;
