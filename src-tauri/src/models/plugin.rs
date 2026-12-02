//! Plugin-pack manifest and preset contract for the route pipeline. Kept
//! separate from the external Tauri application plugin registry.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginContributes {
    #[serde(default)]
    pub middleware: Vec<PluginMiddlewareContribution>,
    #[serde(default)]
    pub presets: Vec<ProviderPreset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMiddlewareContribution {
    pub id: String,
    #[serde(default)]
    pub config: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPreset {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub interface_format: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub pipeline: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub contributes: Option<PluginContributes>,
}

pub fn validate_pack_id(id: &str) -> Result<(), AppError> {
    let invalid = id.is_empty()
        || id.len() > 128
        || id.split('.').any(|part| part.is_empty())
        || id == "."
        || id == ".."
        || id.starts_with('.')
        || id.contains("..")
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if invalid {
        return Err(AppError::Validation {
            code: "validation.plugin_pack_id",
            message: "Plugin pack id must be 1-128 characters of [A-Za-z0-9._-]".to_string(),
            details: None,
            recoverable: true,
        });
    }
    Ok(())
}

pub fn parse_manifest(bytes: &[u8]) -> Result<PluginManifest, AppError> {
    let manifest: PluginManifest =
        serde_json::from_slice(bytes).map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_manifest",
            message: format!("Invalid plugin manifest: {error}"),
            details: None,
            recoverable: true,
        })?;
    validate_pack_id(&manifest.id)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trip_and_unknown_fields() {
        let json = br#"{"id":"pack.example","name":"Example","version":"1.0","contributes":{"presets":[{"id":"p1","platform":"claude"}],"middleware":[{"id":"m1","config":{"mode":"auto","unknown":true}}]},"unknown_future_field":42}"#;
        let manifest = parse_manifest(json).unwrap();
        assert_eq!(manifest.id, "pack.example");
        assert_eq!(manifest.contributes.unwrap().presets[0].id, "p1");
    }

    #[test]
    fn pack_id_rejects_path_traversal() {
        assert!(validate_pack_id("good.pack-1").is_ok());
        assert!(parse_manifest(br#"{"id":"../escape","name":"bad"}"#).is_err());
    }
}
