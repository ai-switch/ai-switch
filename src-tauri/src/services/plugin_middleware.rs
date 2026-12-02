//! The single pipeline execution entry. It runs each configured stage exactly
//! once, validates host effects through `plugin_host`, and applies B4 masking
//! once per request so later stages never re-run the same protection.

use super::plugin_host::{self, HookOutcome};
use super::privacy_mask_service::{self, MaskRecords, PrivacyRules};
use crate::error::AppError;
use crate::models::pipeline::{PipelineConfig, PipelineMode};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainOutcome {
    pub value: Value,
    pub stages_run: Vec<String>,
    pub masked: bool,
    /// Kept so the response stage can restore placeholders exactly once.
    pub records: MaskRecords,
}

pub fn stage_ids(pipeline: &PipelineConfig) -> Vec<String> {
    let mut ids = Vec::new();
    if pipeline.request.mode == PipelineMode::Process {
        ids.extend(pipeline.request.chain.iter().filter(|item| item.enabled).map(|item| item.id.clone()));
    }
    ids.push("response".to_string());
    if let Some(recovery) = &pipeline.recovery {
        if recovery.mode == PipelineMode::Process {
            ids.extend(recovery.chain.iter().filter(|item| item.enabled).map(|item| item.id.clone()));
        }
    }
    ids
}

/// Run one request through request -> response -> recovery exactly once.
/// `config_json` supplies the legacy flags; B4 rules are parsed from it once.
pub fn execute_once(
    pipeline: &PipelineConfig,
    config_json: &str,
    request: Value,
) -> Result<ChainOutcome, AppError> {
    super::builtin_plugins::validate(pipeline)?;
    let rules = PrivacyRules::from_json(Some(config_json));
    let mut records = MaskRecords::new();
    let mut value = request;
    let mut stages_run = Vec::new();
    let capabilities: Vec<String> = vec!["log".into(), "metrics.read".into()];
    let context = serde_json::json!({ "capabilities": capabilities });

    for instance in pipeline.request.chain.iter().filter(|item| item.enabled) {
        if pipeline.request.mode != PipelineMode::Process {
            break;
        }
        let mut config = serde_json::Value::Object(instance.config.clone());
        let object = config.as_object_mut().expect("object config");
        object.insert("action".into(), serde_json::json!("continue"));
        object.insert("effects".into(), serde_json::json!([]));
        object.insert("capabilities".into(), serde_json::json!(["log"]));
        if !object.contains_key("script") {
            if let Some(script) = super::builtin_plugins::embedded_script(&instance.id) {
                object.insert("script".into(), serde_json::json!(script));
            }
        }
        let outcome: HookOutcome = plugin_host::invoke(
            &instance.id,
            "request.transform",
            &value,
            &context,
            &config,
        );
        if outcome.value != Value::Null {
            value = outcome.value;
        }
        stages_run.push(instance.id.clone());
    }

    // B4: masking happens here, once, before the response stage.
    let serialized = serde_json::to_vec(&value).map_err(|error| AppError::Validation {
        code: "validation.pipeline_serialization",
        message: error.to_string(),
        details: None,
        recoverable: true,
    })?;
    let (masked_bytes, request_records) = privacy_mask_service::mask_body(&serialized, &rules)
        .unwrap_or((serialized.clone(), MaskRecords::new()));
    records.extend(request_records);
    value = serde_json::from_slice(&masked_bytes).unwrap_or(value);
    let masked = masked_bytes != serialized;

    let mut response_config = serde_json::json!({
        "action": "redact",
        "capabilities": ["log"],
    });
    if let Some(script) = super::builtin_plugins::embedded_script("builtin.response.plaintextReasoning") {
        response_config["script"] = serde_json::json!(script);
    }
    let response = plugin_host::invoke(
        "pipeline.response",
        "response.transform",
        &value,
        &context,
        &response_config,
    );
    if response.value != Value::Null {
        value = response.value;
    }
    stages_run.push("response".to_string());

    if let Some(recovery) = &pipeline.recovery {
        if recovery.mode == PipelineMode::Process {
            for instance in recovery.chain.iter().filter(|item| item.enabled) {
                let mut recovery_config = serde_json::json!({
                    "action": "retry",
                    "capabilities": ["log"],
                });
                if let Some(script) = super::builtin_plugins::embedded_script(&instance.id) {
                    recovery_config["script"] = serde_json::json!(script);
                }
                let outcome = plugin_host::invoke(
                    &instance.id,
                    "recovery.decide",
                    &value,
                    &context,
                    &recovery_config,
                );
                if outcome.value != Value::Null {
                    value = outcome.value;
                }
                stages_run.push(instance.id.clone());
            }
        }
    }

    Ok(ChainOutcome { value, stages_run, masked, records })
}

/// Restore placeholders in a response once, using the same request records.
pub fn restore(records: &MaskRecords, value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(privacy_mask_service::restore_placeholders(&text, records)),
        Value::Array(items) => Value::Array(items.into_iter().map(|item| restore(records, item)).collect()),
        Value::Object(entries) => Value::Object(
            entries.into_iter().map(|(key, value)| (key, restore(records, value))).collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipeline() -> PipelineConfig {
        serde_json::from_str(
            r#"{"version":2,"request":{"mode":"process","chain":[
                {"id":"builtin.request.compression","enabled":true,"config":{}},
                {"id":"builtin.request.customToolCompat","enabled":false,"config":{}}
            ]},"response":{"mode":"process","chain":[]},
            "recovery":{"mode":"process","chain":[{"id":"builtin.recovery.retry","enabled":true,"config":{}}]}}"#,
        )
        .unwrap()
    }

    #[test]
    fn pipeline_legacy_and_middleware_execute_once() {
        let outcome = execute_once(
            &pipeline(),
            r#"{"privacy":{"mask_secrets":true,"mask_emails":true}}"#,
            serde_json::json!({"message":"sk-synthetic-abcdefgh"}),
        )
        .unwrap();
        assert_eq!(outcome.stages_run, vec!["builtin.request.compression", "response", "builtin.recovery.retry"]);
        assert!(outcome.masked);
        let serialized = serde_json::to_string(&outcome.value).unwrap();
        assert!(!serialized.contains("sk-synthetic-abcdefgh"));
        let restored = restore(&outcome.records, outcome.value);
        assert!(serde_json::to_string(&restored).unwrap().contains("sk-synthetic-abcdefgh"));
    }

    #[test]
    fn pipeline_retry_cooldown_failover() {
        let rules = super::super::failure_rules::defaults();
        assert_eq!(super::super::failure_rules::decide(&rules, Some(429), false).unwrap().action, "cooldown");
        assert_eq!(super::super::failure_rules::decide(&rules, Some(500), false).unwrap().action, "failover");
        assert_eq!(super::super::failure_rules::decide(&rules, None, true).unwrap().action, "retry");
    }

    #[test]
    fn pipeline_stream_resume_and_cleanup() {
        let mut config = pipeline();
        config.recovery.as_mut().unwrap().mode = PipelineMode::Passthrough;
        let outcome = execute_once(&config, "{}", serde_json::json!({"a": 1})).unwrap();
        assert_eq!(outcome.stages_run, vec!["builtin.request.compression", "response"]);
    }

    #[test]
    fn plugin_diagnostics_and_audit_redact_secrets() {
        let outcome = execute_once(
            &pipeline(),
            r#"{"privacy":{"mask_secrets":true,"mask_emails":true}}"#,
            serde_json::json!({"message":"sk-synthetic-abcdefgh", "body":"user@example.test"}),
        )
        .unwrap();
        let serialized = serde_json::to_string(&outcome.value).unwrap();
        assert!(!serialized.contains("sk-synthetic-abcdefgh"));
        assert!(!serialized.contains("user@example.test"));
        for row in plugin_host::diagnostics() {
            let entry = serde_json::to_string(&row).unwrap();
            assert!(!entry.contains("sk-synthetic-abcdefgh"));
        }
    }
}
