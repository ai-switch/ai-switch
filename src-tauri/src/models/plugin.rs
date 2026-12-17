//! Plugin-pack manifest and preset contract for the route pipeline. Kept
//! separate from the external Tauri application plugin registry.

use crate::error::AppError;
use crate::services::builtin_plugins::BuiltinPluginDescriptor;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderScript {
    pub file: String,
    pub api_version: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginContributes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_script: Option<ProviderScript>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<crate::models::account_provider::ProviderDeclaration>>,
    #[serde(default)]
    pub middleware: Option<MiddlewareDeclaration>,
    #[serde(default)]
    pub provider_presets: Vec<ProviderPreset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MiddlewareDeclaration {
    Script {
        file: String,
        #[serde(default)]
        descriptor: Option<Box<BuiltinPluginDescriptor>>,
    },
    // Standalone manifests previously carried metadata only, not executable code.
    Metadata(Vec<PluginMiddlewareContribution>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMiddlewareContribution {
    pub id: String,
    #[serde(default)]
    pub config: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderPreset {
    pub id: String,
    pub platform: String,
    pub label: String,
    pub provider: String,
    pub default_name: String,
    pub base_url: String,
    pub interface_format: String,
    pub model_mappings: Vec<PluginMapping>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginMapping {
    pub from: String,
    pub to: String,
}

fn validate_provider_presets(presets: &[ProviderPreset]) -> Result<(), AppError> {
    let invalid = |code, message: &str| AppError::Validation {
        code,
        message: message.into(),
        details: None,
        recoverable: true,
    };
    if presets.len() > 50 {
        return Err(invalid(
            "plugin.too_many_presets",
            "每个插件最多声明 50 个供应商预设。",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let valid_text = |text: &str, max| !text.trim().is_empty() && text.len() <= max;
    for preset in presets {
        if !valid_text(&preset.id, 64)
            || !preset
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        {
            return Err(invalid("plugin.preset_id_invalid", "供应商预设 ID 无效。"));
        }
        if !seen.insert(&preset.id) {
            return Err(invalid(
                "plugin.duplicate_preset",
                "插件内存在重复的供应商预设 ID。",
            ));
        }
        crate::models::platform::PlatformId::parse(&preset.platform)?;
        if !matches!(
            preset.interface_format.as_str(),
            "openai" | "openai-responses" | "anthropic" | "gemini"
        ) {
            return Err(invalid(
                "plugin.interface_format_invalid",
                "供应商预设的接口格式不被支持。",
            ));
        }
        if !valid_text(&preset.label, 160)
            || !valid_text(&preset.provider, 120)
            || !valid_text(&preset.default_name, 120)
        {
            return Err(invalid(
                "plugin.preset_label_invalid",
                "预设标签、供应商名称或默认账号名无效。",
            ));
        }
        if !url::Url::parse(&preset.base_url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
        }) {
            return Err(invalid(
                "plugin.base_url_invalid",
                "供应商预设仅支持不含账号密码或片段的 HTTP(S) 地址。",
            ));
        }
        if preset.model_mappings.len() > 100 {
            return Err(invalid(
                "plugin.too_many_mappings",
                "每个供应商预设最多声明 100 条模型映射。",
            ));
        }
        if preset
            .model_mappings
            .iter()
            .any(|row| !valid_text(&row.from, 256) || !valid_text(&row.to, 256))
        {
            return Err(invalid(
                "plugin.mapping_invalid",
                "预设模型别名和上游模型名不能为空或超过 256 字节。",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    #[serde(default = "version_one")]
    pub schema_version: u32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub contributes: PluginContributes,
}

pub const MANIFEST_MAX_BYTES: usize = 256 * 1024;

fn version_one() -> u32 {
    1
}

impl PluginManifest {
    pub fn middleware_descriptor(&self) -> Option<BuiltinPluginDescriptor> {
        let MiddlewareDeclaration::Script { descriptor, .. } =
            self.contributes.middleware.as_ref()?
        else {
            return None;
        };
        let mut descriptor = descriptor.as_deref().cloned().unwrap_or_else(|| {
            // An older script without a descriptor may only transform JSON bodies.
            serde_json::from_value(serde_json::json!({
                "id": self.id, "name": self.name, "description": self.description,
                "api_version":1,"lane":"both", "kind":"transform", "stage":"perAttempt",
                "stages":["perAttempt","response"],"hooks":["onRequest","onResponse"],
                "capabilities":["request.transform","response.transform"]
            }))
            .expect("static middleware descriptor")
        });
        descriptor.id = format!("pack:{}", self.id);
        descriptor.name = self.name.clone();
        Some(descriptor)
    }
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
    let invalid = |message: &str| AppError::Validation {
        code: "validation.plugin_pack_manifest",
        message: message.into(),
        details: None,
        recoverable: true,
    };
    if bytes.len() > MANIFEST_MAX_BYTES {
        return Err(invalid("插件清单超过 256 KiB。"));
    }
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("插件清单不是有效 JSON。"))?;
    let v2 = value["schema_version"] == 2;
    if !v2
        && value
            .get("contributes")
            .is_some_and(|c| c.get("providers").is_some() || c.get("provider_script").is_some())
    {
        return Err(invalid("只有 V2 插件可以声明供应商。"));
    }
    if v2 {
        let only = |obj: &Value, keys: &[&str]| {
            obj.as_object()
                .is_some_and(|map| map.keys().all(|k| keys.contains(&k.as_str())))
        };
        let c = &value["contributes"];
        if !only(
            &value,
            &[
                "schema_version",
                "id",
                "name",
                "version",
                "description",
                "author",
                "license",
                "contributes",
            ],
        ) || !only(
            c,
            &[
                "providers",
                "provider_presets",
                "provider_script",
                "middleware",
            ],
        ) || c
            .get("middleware")
            .is_some_and(|m| !m.is_null() && !only(m, &["file", "descriptor"]))
            || ["author", "license", "version"]
                .iter()
                .any(|k| value[*k].as_str().is_none_or(|s| s.trim().is_empty()))
            || value["description"].as_str().is_none_or(|s| s.len() > 2000)
        {
            return Err(invalid("V2 插件清单字段无效。"));
        }
    }
    let manifest: PluginManifest =
        serde_json::from_value(value).map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_manifest",
            message: format!("Invalid plugin manifest: {error}"),
            details: None,
            recoverable: true,
        })?;
    validate_pack_id(&manifest.id)?;
    if !matches!(manifest.schema_version, 1 | 2)
        || manifest.id.starts_with("builtin.")
        || manifest.name.trim().is_empty()
        || manifest.name.len() > 120
        || manifest.version.len() > 64
        || manifest.description.len() > 2048
        || manifest.author.len() > 120
        || manifest.license.len() > 64
    {
        return Err(invalid("插件清单版本或元数据无效。"));
    }
    if let Some(MiddlewareDeclaration::Script { file, descriptor }) =
        manifest.contributes.middleware.as_ref()
    {
        if file != "middleware.js" {
            return Err(invalid("中间件文件只能是 middleware.js。"));
        }
        if let Some(d) = descriptor {
            crate::services::plugin_contract::validate_descriptor(d)
                .map_err(|msg| invalid(&msg))?;
        }
    }
    validate_provider_presets(&manifest.contributes.provider_presets)?;
    crate::models::account_provider::validate_declarations(&manifest)?;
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
        let contributions = manifest.contributes;
        assert!(
            matches!(&contributions.middleware, Some(MiddlewareDeclaration::Metadata(items)) if items[0].config["unknown"] == true)
        );
        // A summary-only `presets` key does not define any usable OT presets.
        assert!(contributions.provider_presets.is_empty());
        assert!(serde_json::to_value(contributions)
            .unwrap()
            .get("presets")
            .is_none());
    }

    #[test]
    fn pack_id_rejects_path_traversal() {
        assert!(validate_pack_id("good.pack-1").is_ok());
        assert!(parse_manifest(br#"{"id":"../escape","name":"bad"}"#).is_err());
    }
}
