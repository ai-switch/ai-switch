//! Antigravity CLI's documented Gemini API-key mode.
//!
//! Settings do not accept an API key and the CLI deliberately ignores .env.
//! A companion launcher scopes the key/base URL to the child CLI process without
//! mutating shell profiles or global environment variables.
use super::third_party_agents::{object_entry, parse_json, require_model};
use super::{
    base_url_root, existing_text, generated_invalid, invalid_existing_config, RouteConfigInput,
    TargetAdapter, TargetInspection,
};
use crate::{error::AppError, models::platform::PlatformId};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(super) struct AgyAdapter;
pub(super) struct AgyLauncherAdapter;
const LAUNCHER_HEADER: &str = "# AI Switch Antigravity launcher";

impl TargetAdapter for AgyAdapter {
    fn target_key(&self) -> &'static str {
        "agy"
    }
    fn client_key(&self) -> &'static str {
        "agy"
    }
    fn client_display_name(&self) -> &'static str {
        "Antigravity CLI (AGY)"
    }
    fn native(&self) -> bool {
        false
    }
    fn restart_required(&self) -> bool {
        true
    }
    fn requires_client_models(&self) -> bool {
        true
    }
    fn platform(&self) -> PlatformId {
        PlatformId::Gemini
    }
    fn companion_target_keys(&self) -> &'static [&'static str] {
        &["agy_launcher"]
    }
    fn resolve_path(&self, home: &Path) -> PathBuf {
        config_dir(home).join("settings.json")
    }
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        let first = require_model(input)?;
        let mut config = parse_json(path, existing)?;
        let root = config
            .as_object_mut()
            .ok_or_else(|| invalid_existing_config(path, "JSON", "root must be an object"))?;
        let custom = object_entry(root, "customModelsConfig", path)?;
        let models = object_entry(custom, "customModels", path)?;
        // Only replace entries we generated for this endpoint. A user's models,
        // even ones whose key starts similarly, are not ours to discard.
        models.retain(|key, entry| {
            !(key.starts_with("ai-switch-")
                && entry
                    .get("label")
                    .and_then(Value::as_str)
                    .is_some_and(|label| label.starts_with("AI Switch / ")))
        });
        for model in &input.client_models {
            let key = format!("ai-switch-{}", model.id);
            if models.contains_key(&key) {
                return Err(invalid_existing_config(
                    path,
                    "JSON",
                    "custom model key collides with a user entry",
                ));
            }
            models.insert(key, json!({
                "modelName": format!("gemini-api://{}/models/{}", base_url_root(&input.base_url), model.id),
                "label": format!("AI Switch / {}", model.id),
                "maxTokens": model.context_window,
                "toolFormatterType": "TOOL_FORMATTER_TYPE_NONE",
                "modelFeatures": {
                    "supportsImages": model.supports_image_input,
                    "supportsVideo": false, "supportsPdf": false, "supportsAudio": false,
                    "supportsToolCalls": true, "supportsThinking": !model.reasoning_levels.is_empty()
                }
            }));
        }
        root.insert("modelProvider".into(), Value::String("gemini".into()));
        root.insert(
            "model".into(),
            Value::String(format!("AI Switch / {}", first.id)),
        );
        serde_json::to_vec_pretty(&config).map_err(|_| generated_invalid(path, "JSON"))
    }
    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(config) = serde_json::from_slice::<Value>(bytes) else {
            return TargetInspection::invalid();
        };
        if !config.is_object() {
            return TargetInspection::invalid();
        }
        TargetInspection::valid(
            config.get("modelProvider").and_then(Value::as_str) == Some("gemini")
                && config
                    .pointer("/customModelsConfig/customModels")
                    .and_then(Value::as_object)
                    .is_some_and(|models| {
                        models.values().any(|entry| {
                            entry
                                .get("label")
                                .and_then(Value::as_str)
                                .is_some_and(|label| label.starts_with("AI Switch / "))
                        })
                    }),
        )
    }
}

impl TargetAdapter for AgyLauncherAdapter {
    fn target_key(&self) -> &'static str {
        "agy_launcher"
    }
    fn client_key(&self) -> &'static str {
        "agy"
    }
    fn client_display_name(&self) -> &'static str {
        "Antigravity CLI launcher"
    }
    fn native(&self) -> bool {
        false
    }
    fn restart_required(&self) -> bool {
        true
    }
    fn requires_client_models(&self) -> bool {
        false
    }
    fn platform(&self) -> PlatformId {
        PlatformId::Gemini
    }
    fn visible_in_setup(&self) -> bool {
        false
    }
    fn resolve_path(&self, home: &Path) -> PathBuf {
        config_dir(home).join(if cfg!(windows) {
            "ai-switch.ps1"
        } else {
            "ai-switch.sh"
        })
    }
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        if let Some(bytes) = existing {
            let text = existing_text(path, "launcher", bytes)?;
            if !text.trim().is_empty() && text.lines().next() != Some(LAUNCHER_HEADER) {
                return Err(invalid_existing_config(
                    path,
                    "launcher",
                    "refusing to overwrite an unmanaged script",
                ));
            }
        }
        let script = if path.extension().and_then(|ext| ext.to_str()) == Some("ps1") {
            format!("{LAUNCHER_HEADER}\r\n$env:GEMINI_API_KEY = {}\r\n$env:GOOGLE_GEMINI_BASE_URL = {}\r\n& agy @args\r\nexit $LASTEXITCODE\r\n",
                powershell_quote(&input.route_proxy_key), powershell_quote(&base_url_root(&input.base_url)))
        } else {
            format!("{LAUNCHER_HEADER}\nexport GEMINI_API_KEY={}\nexport GOOGLE_GEMINI_BASE_URL={}\nexec agy \"$@\"\n",
                shell_quote(&input.route_proxy_key), shell_quote(&base_url_root(&input.base_url)))
        };
        Ok(script.into_bytes())
    }
    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return TargetInspection::invalid();
        };
        TargetInspection::valid(text.lines().next() == Some(LAUNCHER_HEADER))
    }
}

fn config_dir(home: &Path) -> PathBuf {
    home.join(".gemini").join("antigravity-cli")
}
fn powershell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}
