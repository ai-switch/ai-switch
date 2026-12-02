//! Pipeline configuration types and the single resolution boundary shared by
//! desktop and web. Unknown config keys are preserved on the JSON side.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineMode {
    Process,
    Passthrough,
}

impl Default for PipelineMode {
    fn default() -> Self {
        Self::Process
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInstance {
    pub id: String,
    pub enabled: bool,
    #[serde(default)]
    pub config: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectionConfig {
    pub mode: PipelineMode,
    #[serde(default)]
    pub chain: Vec<PluginInstance>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineConfig {
    pub version: i64,
    #[serde(default)]
    pub catalog_revision: Option<i64>,
    pub request: DirectionConfig,
    pub response: DirectionConfig,
    #[serde(default)]
    pub recovery: Option<DirectionConfig>,
}

pub fn has_explicit_pipeline(config_json: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(config_json) else {
        return false;
    };
    value
        .get("pipeline")
        .and_then(Value::as_object)
        .is_some_and(|pipeline| pipeline.get("version").and_then(Value::as_i64) == Some(2))
}

/// Resolve the persisted pipeline, treating malformed JSON as "no pipeline"
/// rather than rewriting user config with an empty default.
pub fn resolve_pipeline(config_json: &str) -> Result<Option<PipelineConfig>, AppError> {
    let value: Value = serde_json::from_str(config_json).map_err(|error| AppError::Validation {
        code: "validation.pipeline_config_invalid",
        message: format!("Account config is not valid JSON: {error}"),
        details: None,
        recoverable: true,
    })?;
    match value.get("pipeline") {
        None | Some(Value::Null) => Ok(None),
        Some(raw) => serde_json::from_value::<PipelineConfig>(raw.clone())
            .map(Some)
            .map_err(|error| AppError::Validation {
                code: "validation.pipeline_config_invalid",
                message: format!("Pipeline config is invalid: {error}"),
                details: None,
                recoverable: true,
            }),
    }
}

pub fn validate_pipeline(pipeline: &PipelineConfig) -> Result<(), AppError> {
    let invalid = pipeline
        .request
        .chain
        .iter()
        .chain(pipeline.response.chain.iter())
        .chain(pipeline.recovery.iter().flat_map(|stage| stage.chain.iter()))
        .find(|item| item.id.trim().is_empty());
    if let Some(item) = invalid {
        return Err(AppError::Validation {
            code: "validation.pipeline_instance_id",
            message: "Pipeline instance has an empty id".to_string(),
            details: Some(format!("enabled={}", item.enabled)),
            recoverable: true,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_instances_keep_order_and_id() {
        let json = r#"{"pipeline":{"version":2,"request":{"mode":"process","chain":[
            {"id":"a","enabled":false,"config":{"x":1}},
            {"id":"b","enabled":true,"config":{}},
            {"id":"a","enabled":false,"config":{"x":2}}
        ]},"response":{"mode":"passthrough","chain":[]}}}"#;
        let pipeline = resolve_pipeline(json).unwrap().unwrap();
        validate_pipeline(&pipeline).unwrap();
        let ids: Vec<(&str, bool)> = pipeline
            .request
            .chain
            .iter()
            .map(|item| (item.id.as_str(), item.enabled))
            .collect();
        assert_eq!(ids, vec![("a", false), ("b", true), ("a", false)]);
        assert_eq!(pipeline.request.chain[0].config["x"], 1);
        assert_eq!(pipeline.request.chain[2].config["x"], 2);
    }

    #[test]
    fn passthrough_directions_remain_distinct() {
        let json = r#"{"pipeline":{"version":2,"request":{"mode":"passthrough","chain":[]},"response":{"mode":"process","chain":[]},"recovery":{"mode":"passthrough","chain":[]}}}"#;
        let pipeline = resolve_pipeline(json).unwrap().unwrap();
        assert_eq!(pipeline.request.mode, PipelineMode::Passthrough);
        assert_eq!(pipeline.response.mode, PipelineMode::Process);
        assert_eq!(pipeline.recovery.unwrap().mode, PipelineMode::Passthrough);
    }

    #[test]
    fn missing_or_malformed_pipeline_is_not_silently_defaulted() {
        assert!(resolve_pipeline(r#"{"headers":{"x":"y"}}"#).unwrap().is_none());
        assert!(resolve_pipeline("not json").is_err());
        assert!(!has_explicit_pipeline(r#"{"pipeline":{"version":1}}"#));
    }
}
