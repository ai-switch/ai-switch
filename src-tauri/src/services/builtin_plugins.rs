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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinPluginDescriptor {
    pub id: String,
    pub name: String,
    pub lane: PluginLane,
    pub kind: PluginKind,
    #[serde(default)]
    pub config_fields: Vec<PluginConfigField>,
    #[serde(default)]
    pub limitations: String,
}

fn descriptor(id: &str, name: &str, lane: PluginLane, kind: PluginKind) -> BuiltinPluginDescriptor {
    BuiltinPluginDescriptor {
        id: id.to_string(),
        name: name.to_string(),
        lane,
        kind,
        config_fields: Vec::new(),
        limitations: String::new(),
    }
}

pub fn list() -> Vec<BuiltinPluginDescriptor> {
    use PluginKind::{Schedule, Transform};
    use PluginLane::{Recovery, Request, Response};
    let mut rows = vec![
        descriptor("builtin.request.compression", "请求压缩", Request, Transform),
        descriptor("builtin.request.contentRejection", "请求内容拒绝", Request, Transform),
        descriptor("builtin.request.imageLimit", "图片数量限制", Request, Transform),
        descriptor("builtin.request.forceReasoning", "强制推理", Request, Transform),
        descriptor("builtin.request.inlineRemoteImages", "内联远程图片", Request, Transform),
        descriptor("builtin.request.turnReminder", "轮次提醒", Request, Transform),
        descriptor("builtin.request.customToolCompat", "自定义工具兼容", Request, Transform),
        descriptor("builtin.response.plaintextReasoning", "明文推理还原", Response, Transform),
        descriptor("builtin.response.crossResourceStrip", "跨资源剥离", Response, Transform),
        descriptor("builtin.response.encryptedContentCleanup", "加密内容清理", Response, Transform),
        descriptor("builtin.recovery.retry", "失败重试", Recovery, Schedule),
        descriptor("builtin.recovery.accountHealth", "账号健康", Recovery, Schedule),
        descriptor("builtin.recovery.stream", "流式恢复", Recovery, Schedule),
    ];
    rows.sort_by(|left, right| left.id.cmp(&right.id));
    rows
}

pub fn get(id: &str) -> Option<BuiltinPluginDescriptor> {
    list().into_iter().find(|descriptor| descriptor.id == id)
}

pub fn is_known_builtin(id: &str) -> bool {
    get(id).is_some()
}

pub fn stage_for(id: &str) -> String {
    get(id)
        .map(|descriptor| match descriptor.lane {
            PluginLane::Request => "request".to_string(),
            PluginLane::Response => "response".to_string(),
            PluginLane::Recovery => "recovery".to_string(),
        })
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn embedded_sources() -> Vec<(&'static str, &'static str)> {
    // Small, capability-free scripts executed by the restricted QuickJS host.
    vec![
        (
            "builtin.request.compression",
            "function handle(event, config) { if (config && config.mode === 'off') return event; return { ...event, compression_hint: 'auto' }; }",
        ),
        (
            "builtin.response.plaintextReasoning",
            "function handle(event) { return event; }",
        ),
        (
            "builtin.recovery.retry",
            "function handle(event, config) { return { ...event, retry_budget: config && config.retry_count || 0 }; }",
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
    let unknown = pipeline
        .request
        .chain
        .iter()
        .chain(pipeline.response.chain.iter())
        .chain(pipeline.recovery.iter().flat_map(|stage| stage.chain.iter()))
        .find(|item| item.id.starts_with("builtin.") && !is_known_builtin(&item.id));
    match unknown {
        Some(item) => Err(AppError::Validation {
            code: "validation.plugin_unknown_builtin",
            message: format!("Unknown builtin plugin: {}", item.id),
            details: None,
            recoverable: true,
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_is_stable_and_validates() {
        let rows = list();
        assert!(rows.len() >= 13);
        assert_eq!(stage_for("builtin.recovery.retry"), "recovery");
        assert!(is_known_builtin("builtin.request.compression"));
        assert!(!is_known_builtin("builtin.request.unknown"));
        assert_eq!(embedded_sources().len(), 3);
        assert!(embedded_script("builtin.recovery.retry").is_some_and(|s| s.contains("handle")));
        assert!(embedded_script("builtin.request.unknown").is_none());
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
