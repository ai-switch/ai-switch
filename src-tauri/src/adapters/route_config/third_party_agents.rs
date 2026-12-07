//! Native configuration writers for third-party coding agents on the unified pool.
//!
//! These targets do not create route-pool identities: they use the existing
//! Codex pool, but write each client's own provider/model schema.
use super::{
    base_url_with_v1, existing_text, generated_invalid, invalid_existing_config, ClientModel,
    RouteConfigInput, TargetAdapter, TargetInspection,
};
use crate::{error::AppError, models::platform::PlatformId};
use serde_json::{Map as JsonMap, Value as JsonValue};
use serde_yaml::{Mapping as YamlMap, Value as YamlValue};
use std::path::{Path, PathBuf};
use toml_edit::{value as toml_value, Document as DocumentMut, Item, Table, TableLike};

pub(super) struct PiAdapter;
pub(super) struct KimiCodeAdapter;
pub(super) struct MiniMaxAgentAdapter;

impl TargetAdapter for PiAdapter {
    fn target_key(&self) -> &'static str {
        "pi"
    }
    fn client_key(&self) -> &'static str {
        "pi"
    }
    fn client_display_name(&self) -> &'static str {
        "Pi"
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
        PlatformId::Codex
    }
    fn direct_api_interface_format(&self) -> &'static str {
        "openai"
    }
    fn resolve_path(&self, home: &Path) -> PathBuf {
        // Honor real user overrides, but never let an inherited environment
        // redirect fixture-home writes outside their temporary directory.
        let is_user_home = directories::BaseDirs::new()
            .is_some_and(|dirs| super::client_home::same_path(home, dirs.home_dir()));
        let dir = is_user_home
            .then(|| std::env::var_os("PI_CODING_AGENT_DIR"))
            .flatten()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".pi").join("agent"));
        dir.join("models.json")
    }
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        require_model(input)?;
        let mut config = parse_json(path, existing)?;
        let root = config
            .as_object_mut()
            .ok_or_else(|| invalid_existing_config(path, "JSON", "root value must be an object"))?;
        let providers = object_entry(root, "providers", path)?;
        let provider = object_entry(providers, "ai-switch", path)?;
        provider.insert(
            "baseUrl".into(),
            JsonValue::String(base_url_with_v1(&input.base_url)),
        );
        provider.insert("api".into(), JsonValue::String("openai-completions".into()));
        provider.insert(
            "apiKey".into(),
            JsonValue::String(input.route_proxy_key.clone()),
        );
        provider.insert("authHeader".into(), JsonValue::Bool(true));
        provider.insert(
            "models".into(),
            JsonValue::Array(input.client_models.iter().map(pi_model).collect()),
        );
        serde_json::to_vec_pretty(&config).map_err(|_| generated_invalid(path, "JSON"))
    }
    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(config) = serde_json::from_slice::<JsonValue>(bytes) else {
            return TargetInspection::invalid();
        };
        if !config.is_object() {
            return TargetInspection::invalid();
        }
        TargetInspection::valid(
            config
                .pointer("/providers/ai-switch")
                .is_some_and(JsonValue::is_object),
        )
    }
}

fn pi_model(model: &ClientModel) -> JsonValue {
    let mut entry = JsonMap::new();
    entry.insert("id".into(), JsonValue::String(model.id.clone()));
    entry.insert(
        "contextWindow".into(),
        JsonValue::from(model.context_window),
    );
    entry.insert("maxTokens".into(), JsonValue::from(model.max_output_tokens));
    let mut input = vec![JsonValue::String("text".into())];
    if model.supports_image_input {
        input.push(JsonValue::String("image".into()));
    }
    entry.insert("input".into(), JsonValue::Array(input));
    if !model.reasoning_levels.is_empty() {
        entry.insert("reasoning".into(), JsonValue::Bool(true));
    }
    JsonValue::Object(entry)
}

impl TargetAdapter for KimiCodeAdapter {
    fn target_key(&self) -> &'static str {
        "kimi_code"
    }
    fn client_key(&self) -> &'static str {
        "kimi_code"
    }
    fn client_display_name(&self) -> &'static str {
        "Kimi Code"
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
        PlatformId::Codex
    }
    fn direct_api_interface_format(&self) -> &'static str {
        "openai"
    }
    fn resolve_path(&self, home: &Path) -> PathBuf {
        let kimi = home.join(".kimi");
        let toml = kimi.join("config.toml");
        if !toml.exists() && kimi.join("config.json").exists() {
            kimi.join("config.json")
        } else {
            toml
        }
    }
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            return render_kimi_json(path, existing, input);
        }
        let first = require_model(input)?;
        let raw = match existing {
            Some(bytes) => existing_text(path, "TOML", bytes)?,
            None => "",
        };
        let mut doc = raw
            .parse::<DocumentMut>()
            .map_err(|_| invalid_existing_config(path, "TOML", "syntax is invalid"))?;
        let providers = toml_object_entry(doc.as_table_mut(), "providers", path)?;
        let provider = toml_object_entry(providers, "ai-switch", path)?;
        provider.insert("type", toml_value("openai_legacy"));
        provider.insert("base_url", toml_value(base_url_with_v1(&input.base_url)));
        provider.insert("api_key", toml_value(input.route_proxy_key.clone()));
        let models = toml_object_entry(doc.as_table_mut(), "models", path)?;
        let stale: Vec<String> = models
            .iter()
            .filter(|(_, entry)| entry.get("provider").and_then(Item::as_str) == Some("ai-switch"))
            .map(|(key, _)| key.to_owned())
            .collect();
        for key in stale {
            models.remove(&key);
        }
        for model in &input.client_models {
            let key = kimi_model_key(&model.id);
            if models.contains_key(&key) {
                return Err(invalid_existing_config(
                    path,
                    "TOML",
                    "managed model ID collides with another provider",
                ));
            }
            let mut entry = Table::new();
            entry["provider"] = toml_value("ai-switch");
            entry["model"] = toml_value(model.id.clone());
            entry["max_context_size"] = toml_value(model.context_window as i64);
            let capabilities = kimi_capabilities(model);
            if !capabilities.is_empty() {
                let mut array = toml_edit::Array::new();
                for capability in capabilities {
                    array.push(capability);
                }
                entry["capabilities"] = toml_value(array);
            }
            models.insert(&key, Item::Table(entry));
        }
        let desired = doc
            .get("default_model")
            .and_then(Item::as_str)
            .filter(|key| {
                input
                    .client_models
                    .iter()
                    .any(|model| kimi_model_key(&model.id) == *key)
            })
            .map(str::to_owned)
            .unwrap_or_else(|| kimi_model_key(&first.id));
        doc["default_model"] = toml_value(desired);
        let rendered = doc.to_string();
        rendered
            .parse::<DocumentMut>()
            .map_err(|_| generated_invalid(path, "TOML"))?;
        Ok(rendered.into_bytes())
    }
    fn inspect(&self, path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(raw) = std::str::from_utf8(bytes) else {
            return TargetInspection::invalid();
        };
        if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            let Ok(config) = serde_json::from_str::<JsonValue>(raw) else {
                return TargetInspection::invalid();
            };
            if !config.is_object() {
                return TargetInspection::invalid();
            }
            return TargetInspection::valid(
                config
                    .pointer("/providers/ai-switch")
                    .is_some_and(JsonValue::is_object),
            );
        }
        let Ok(doc) = raw.parse::<DocumentMut>() else {
            return TargetInspection::invalid();
        };
        TargetInspection::valid(
            doc.get("providers")
                .and_then(|p| p.get("ai-switch"))
                .is_some_and(|item| item.as_table_like().is_some()),
        )
    }
}

fn kimi_model_key(id: &str) -> String {
    format!("ai-switch-{id}")
}

fn kimi_capabilities(model: &ClientModel) -> Vec<&'static str> {
    let mut caps = Vec::new();
    if !model.reasoning_levels.is_empty() {
        caps.push("thinking");
    }
    if model.supports_image_input {
        caps.push("image_in");
    }
    caps
}

fn render_kimi_json(
    path: &Path,
    existing: Option<&[u8]>,
    input: &RouteConfigInput,
) -> Result<Vec<u8>, AppError> {
    let first = require_model(input)?;
    let mut config = parse_json(path, existing)?;
    let root = config
        .as_object_mut()
        .ok_or_else(|| invalid_existing_config(path, "JSON", "root value must be an object"))?;
    let providers = object_entry(root, "providers", path)?;
    let provider = object_entry(providers, "ai-switch", path)?;
    provider.insert("type".into(), JsonValue::String("openai_legacy".into()));
    provider.insert(
        "base_url".into(),
        JsonValue::String(base_url_with_v1(&input.base_url)),
    );
    provider.insert(
        "api_key".into(),
        JsonValue::String(input.route_proxy_key.clone()),
    );
    let models = object_entry(root, "models", path)?;
    models
        .retain(|_, entry| entry.get("provider").and_then(JsonValue::as_str) != Some("ai-switch"));
    for model in &input.client_models {
        let key = kimi_model_key(&model.id);
        if models.contains_key(&key) {
            return Err(invalid_existing_config(
                path,
                "JSON",
                "managed model ID collides with another provider",
            ));
        }
        let entry = serde_json::json!({"provider":"ai-switch","model":model.id,"max_context_size":model.context_window,"capabilities":kimi_capabilities(model)});
        models.insert(key, entry);
    }
    let desired = root
        .get("default_model")
        .and_then(JsonValue::as_str)
        .filter(|key| {
            input
                .client_models
                .iter()
                .any(|model| kimi_model_key(&model.id) == *key)
        })
        .map(str::to_owned)
        .unwrap_or_else(|| kimi_model_key(&first.id));
    root.insert("default_model".into(), JsonValue::String(desired));
    serde_json::to_vec_pretty(&config).map_err(|_| generated_invalid(path, "JSON"))
}

fn toml_object_entry<'a>(
    table: &'a mut dyn TableLike,
    key: &str,
    path: &Path,
) -> Result<&'a mut dyn TableLike, AppError> {
    if !table.contains_key(key) {
        table.insert(key, Item::Table(Table::new()));
    }
    table
        .get_mut(key)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| invalid_existing_config(path, "TOML", &format!("{key} must be a table")))
}

pub(super) fn require_model(input: &RouteConfigInput) -> Result<&ClientModel, AppError> {
    input
        .client_models
        .first()
        .ok_or_else(|| AppError::Validation {
            code: "config.pool_models_empty",
            message: "The pool has no available model for this client".into(),
            details: None,
            recoverable: true,
        })
}

impl TargetAdapter for MiniMaxAgentAdapter {
    fn target_key(&self) -> &'static str {
        "minimax_agent"
    }
    fn client_key(&self) -> &'static str {
        "minimax_agent"
    }
    fn client_display_name(&self) -> &'static str {
        "MiniMax Agent"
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
        PlatformId::Codex
    }
    fn direct_api_interface_format(&self) -> &'static str {
        "openai"
    }
    fn resolve_path(&self, home: &Path) -> PathBuf {
        home.join(".mini-agent").join("config").join("config.yaml")
    }
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        let model = require_model(input)?;
        let mut config = match existing {
            Some(bytes) => {
                let text = existing_text(path, "YAML", bytes)?;
                if text.trim().is_empty() {
                    YamlValue::Mapping(YamlMap::new())
                } else {
                    serde_yaml::from_str(text)
                        .map_err(|_| invalid_existing_config(path, "YAML", "syntax is invalid"))?
                }
            }
            None => YamlValue::Mapping(YamlMap::new()),
        };
        let root = config
            .as_mapping_mut()
            .ok_or_else(|| invalid_existing_config(path, "YAML", "root value must be a mapping"))?;
        root.insert(yaml_key("api_key"), yaml_string(&input.route_proxy_key));
        root.insert(
            yaml_key("api_base"),
            yaml_string(&base_url_with_v1(&input.base_url)),
        );
        root.insert(yaml_key("provider"), yaml_string("openai"));
        root.insert(yaml_key("model"), yaml_string(&model.id));
        let raw = match existing {
            Some(bytes) => existing_text(path, "YAML", bytes)?,
            None => "",
        };
        // Patch just the four scalar settings instead of serializing the whole
        // YAML document (which would strip user comments and formatting).
        let changes = [
            ("api_key", input.route_proxy_key.clone()),
            ("api_base", base_url_with_v1(&input.base_url)),
            ("provider", "openai".to_owned()),
            ("model", model.id.clone()),
        ];
        let rendered = patch_yaml_scalars(raw, &changes, path)?;
        let reparsed: YamlValue = serde_yaml::from_str(&rendered).map_err(|_| {
            invalid_existing_config(path, "YAML", "cannot safely patch managed scalar settings")
        })?;
        if reparsed != config {
            return Err(invalid_existing_config(
                path,
                "YAML",
                "managed scalar settings use unsupported YAML layout",
            ));
        }
        Ok(rendered.into_bytes())
    }
    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return TargetInspection::invalid();
        };
        let Ok(config) = serde_yaml::from_str::<YamlValue>(text) else {
            return TargetInspection::invalid();
        };
        if !config.is_mapping() {
            return TargetInspection::invalid();
        }
        let managed = config
            .get("api_key")
            .and_then(YamlValue::as_str)
            .is_some_and(|key| key.ends_with(".minimax_agent"));
        TargetInspection::valid(managed)
    }
}

pub(super) fn parse_json(path: &Path, existing: Option<&[u8]>) -> Result<JsonValue, AppError> {
    match existing {
        Some(bytes) => {
            let text = existing_text(path, "JSON", bytes)?;
            if text.trim().is_empty() {
                return Ok(JsonValue::Object(JsonMap::new()));
            }
            serde_json::from_str(text)
                .map_err(|_| invalid_existing_config(path, "JSON", "syntax is invalid"))
        }
        None => Ok(JsonValue::Object(JsonMap::new())),
    }
}
pub(super) fn object_entry<'a>(
    object: &'a mut JsonMap<String, JsonValue>,
    key: &str,
    path: &Path,
) -> Result<&'a mut JsonMap<String, JsonValue>, AppError> {
    if !object.contains_key(key) {
        object.insert(key.to_string(), JsonValue::Object(JsonMap::new()));
    }
    object
        .get_mut(key)
        .and_then(JsonValue::as_object_mut)
        .ok_or_else(|| invalid_existing_config(path, "JSON", &format!("{key} must be an object")))
}
/// Preserve every unmanaged physical line. Unusual multiline/flow layouts
/// are rejected by the semantic comparison in render, never silently mangled.
fn patch_yaml_scalars(
    raw: &str,
    changes: &[(&str, String)],
    path: &Path,
) -> Result<String, AppError> {
    let newline = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut seen = std::collections::HashSet::new();
    let mut output = String::new();
    let serialize = |key: &str, val: &str| -> Result<String, AppError> {
        let mut entry = YamlMap::new();
        entry.insert(yaml_key(key), yaml_string(val));
        serde_yaml::to_string(&entry)
            .map(|text| text.trim_end_matches('\n').to_owned())
            .map_err(|_| generated_invalid(path, "YAML"))
    };
    for line in raw.split_inclusive('\n') {
        let key = if line.starts_with([' ', '\t', '#']) {
            None
        } else {
            line.split_once(':')
                .map(|(key, _)| key.trim().trim_matches(['\"', '\'']))
        };
        if let Some((key, val)) = changes.iter().find(|(name, _)| Some(*name) == key) {
            output.push_str(&serialize(key, val)?);
            output.push_str(newline);
            seen.insert(*key);
        } else {
            output.push_str(line);
        }
    }
    for (key, val) in changes {
        if !seen.contains(key) {
            if !output.is_empty() && !output.ends_with('\n') {
                output.push_str(newline);
            }
            output.push_str(&serialize(key, val)?);
            output.push_str(newline);
        }
    }
    Ok(output)
}

fn yaml_key(key: &str) -> YamlValue {
    YamlValue::String(key.to_string())
}
fn yaml_string(value: &str) -> YamlValue {
    YamlValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::route_config::ClaudeEnvPlan;

    fn input() -> RouteConfigInput {
        RouteConfigInput {
            codex_default_model: None,
            base_url: "http://127.0.0.1:29527/".into(),
            route_proxy_key: "sk-fixture.minimax_agent".into(),
            route_proxy_key_aliases: Vec::new(),
            claude_env: ClaudeEnvPlan::default(),
            codex_keep_login_state: false,
            client_models: vec![ClientModel {
                id: "Account/gpt-6.2".into(),
                context_window: 200_000,
                max_output_tokens: 32_000,
                reasoning_levels: vec!["high".into()],
                supports_image_input: true,
            }],
        }
    }

    #[test]
    fn new_agent_configs_are_idempotent_and_report_managed_status() {
        for (adapter, name) in [
            (&PiAdapter as &dyn TargetAdapter, "models.json"),
            (&KimiCodeAdapter, "config.toml"),
            (&KimiCodeAdapter, "config.json"),
            (&MiniMaxAgentAdapter, "config.yaml"),
        ] {
            let path = Path::new(name);
            assert_eq!(adapter.inspect(path, None).file_status, "missing");
            let once = adapter.render(path, None, &input()).unwrap();
            let twice = adapter.render(path, Some(&once), &input()).unwrap();
            assert_eq!(once, twice, "{name}");
            assert_eq!(
                adapter.inspect(path, Some(&once)).file_status,
                "managed",
                "{name}"
            );
            let mut empty = input();
            empty.client_models.clear();
            assert!(adapter.render(path, None, &empty).is_err(), "{name}");
        }
    }

    #[test]
    fn malformed_agent_configs_are_refused_not_overwritten_or_panicked() {
        for (adapter, name, bad) in [
            (&PiAdapter as &dyn TargetAdapter, "models.json", "[]"),
            (&PiAdapter, "models.json", "{\"providers\":42}"),
            (
                &PiAdapter,
                "models.json",
                "{\"providers\":{\"ai-switch\":[]}}",
            ),
            (&KimiCodeAdapter, "config.toml", "providers = 42"),
            (
                &KimiCodeAdapter,
                "config.toml",
                "[providers]\nai-switch = 42",
            ),
            (&KimiCodeAdapter, "config.toml", "models = 42"),
            (&KimiCodeAdapter, "config.json", "[]"),
            (&KimiCodeAdapter, "config.json", "{\"providers\":42}"),
            (&KimiCodeAdapter, "config.json", "{\"models\":42}"),
            (&MiniMaxAgentAdapter, "config.yaml", "[]"),
            (&MiniMaxAgentAdapter, "config.yaml", "key: ["),
        ] {
            assert!(
                adapter
                    .render(Path::new(name), Some(bad.as_bytes()), &input())
                    .is_err(),
                "{name}: {bad}"
            );
        }
    }

    #[test]
    fn kimi_retains_other_provider_models_and_writes_both_capabilities() {
        let existing = br#"{"default_model":"personal","providers":{"personal":{"type":"kimi"}},"models":{"personal":{"provider":"personal","model":"kimi"},"ai-switch-keep":{"provider":"personal","model":"mine"},"obsolete":{"provider":"ai-switch","model":"stale"}}}"#;
        let bytes = KimiCodeAdapter
            .render(Path::new("config.json"), Some(existing), &input())
            .unwrap();
        let config: JsonValue = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(config["models"]["ai-switch-keep"]["provider"], "personal");
        assert!(config["models"].get("obsolete").is_none());
        assert_eq!(
            config["models"]["ai-switch-Account/gpt-6.2"]["capabilities"],
            serde_json::json!(["thinking", "image_in"])
        );
        let toml = String::from_utf8(
            KimiCodeAdapter
                .render(Path::new("config.toml"), None, &input())
                .unwrap(),
        )
        .unwrap();
        let doc = toml.parse::<toml::Value>().unwrap();
        assert_eq!(
            doc["models"]["ai-switch-Account/gpt-6.2"]["model"].as_str(),
            Some("Account/gpt-6.2")
        );
    }

    #[test]
    fn kimi_legacy_json_is_used_without_shadowing_its_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let kimi_dir = temp.path().join(".kimi");
        std::fs::create_dir_all(&kimi_dir).unwrap();
        std::fs::write(kimi_dir.join("config.json"), b"{}").unwrap();
        assert_eq!(
            KimiCodeAdapter.resolve_path(temp.path()),
            kimi_dir.join("config.json")
        );
        std::fs::write(kimi_dir.join("config.toml"), b"# migrated").unwrap();
        assert_eq!(
            KimiCodeAdapter.resolve_path(temp.path()),
            kimi_dir.join("config.toml")
        );
    }

    #[test]
    fn minimax_preserves_comments_and_unmanaged_sections() {
        let raw = b"# user notes\nworkspace_dir: ./work # workspace comment\n# keep retry configuration\nretry:\n  enabled: true\napi_key: old\napi_base: https://example.com\nprovider: anthropic\nmodel: old\n";
        let bytes = MiniMaxAgentAdapter
            .render(Path::new("config.yaml"), Some(raw), &input())
            .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("# user notes\nworkspace_dir: ./work # workspace comment\n# keep retry configuration\nretry:\n  enabled: true\n"));
    }

    #[test]
    fn pi_writes_v1_and_model_vision_metadata_and_keeps_other_providers() {
        let bytes = PiAdapter
            .render(
                Path::new("models.json"),
                Some(br#"{"providers":{"custom":{"baseUrl":"keep"}}}"#),
                &input(),
            )
            .unwrap();
        let config: JsonValue = serde_json::from_slice(&bytes).unwrap();
        let provider = &config["providers"]["ai-switch"];
        assert_eq!(provider["baseUrl"], "http://127.0.0.1:29527/v1");
        assert_eq!(provider["api"], "openai-completions");
        assert_eq!(provider["authHeader"], true);
        assert_eq!(
            provider["models"][0]["input"],
            serde_json::json!(["text", "image"])
        );
        assert_eq!(provider["models"][0]["maxTokens"], 32_000);
        assert_eq!(config["providers"]["custom"]["baseUrl"], "keep");
    }
}
