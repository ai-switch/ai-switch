//! Merge generated Claude Code `/model` picker rows without owning user rows.
//! A generated row that the user edits becomes manual and survives future writes.

use crate::error::AppError;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// Own only the exact rows this module generated previously.
pub(crate) fn merge_model_picker(
    root: &mut Map<String, Value>,
    models: &[String],
    path: &Path,
) -> Result<(), AppError> {
    let previous = root
        .get("aiSwitch")
        .and_then(|value| value.get("managedModelPickerOptions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let models: BTreeSet<&str> = models
        .iter()
        .map(|model| model.trim())
        .filter(|model| !model.is_empty())
        .collect();
    if models.is_empty() && previous.is_empty() {
        return Ok(());
    }

    let invalid = |message: &str| AppError::Validation {
        code: "validation.claude_model_picker_config",
        message: format!("{message}: {}", path.display()),
        details: None,
        recoverable: true,
    };
    let mut picker = match root.get("modelPicker") {
        Some(value) => value.as_object().cloned().ok_or_else(|| invalid("modelPicker must be an object"))?,
        None => Map::new(),
    };
    let mut options = match picker.get("options") {
        Some(value) => value.as_array().cloned().ok_or_else(|| invalid("modelPicker.options must be an array"))?,
        None => Vec::new(),
    };
    let mut metadata = match root.get("aiSwitch") {
        Some(value) => value.as_object().cloned().ok_or_else(|| invalid("aiSwitch must be an object"))?,
        None => Map::new(),
    };
    options.retain(|option| !previous.contains(option));
    let mut seen: HashSet<String> = options
        .iter()
        .filter_map(|option| option.get("model").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    let mut generated = Vec::new();
    for model in models {
        if seen.insert(model.to_string()) {
            let option = serde_json::json!({
                "model": model,
                "label": model,
                "description": "via AI Switch",
            });
            options.push(option.clone());
            generated.push(option);
        }
    }
    if !previous.is_empty() && options.is_empty() && picker.keys().all(|key| key == "options") {
        root.remove("modelPicker");
    } else {
        picker.insert("options".to_string(), Value::Array(options));
        root.insert("modelPicker".to_string(), Value::Object(picker));
    }
    if generated.is_empty() {
        metadata.remove("managedModelPickerOptions");
    } else {
        metadata.insert("managedModelPickerOptions".to_string(), Value::Array(generated));
    }
    if !metadata.is_empty() || root.contains_key("aiSwitch") {
        root.insert("aiSwitch".to_string(), Value::Object(metadata));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merge(config: &mut Value, models: &[&str]) -> Result<(), AppError> {
        merge_model_picker(
            config.as_object_mut().unwrap(),
            &models.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
            Path::new("settings.json"),
        )
    }

    #[test]
    fn claude_model_picker_uses_mapped_pool_and_slot() {
        let manual = json!({"model":"manual","label":"My own model","extra":true});
        let mut config = json!({"modelPicker":{"options":[manual.clone()]}});
        merge(&mut config, &[" b ", "a", "a", "", "manual"]).unwrap();
        let options = config["modelPicker"]["options"].as_array().unwrap();
        let generated: Vec<&str> = config["aiSwitch"]["managedModelPickerOptions"]
            .as_array().unwrap().iter()
            .map(|option| option["model"].as_str().unwrap()).collect();
        assert_eq!(generated, vec!["a", "b"]);
        assert!(options.iter().any(|option| *option == manual));
        assert_eq!(options.iter().filter(|option| option["model"] == "a").count(), 1);
    }

    #[test]
    fn claude_model_picker_excludes_disabled_or_removed_accounts() {
        // Callers pass only currently enabled slot models; an empty set removes
        // previously generated rows and invents nothing.
        let mut config = json!({"modelPicker":{"options":[
            {"model":"a","label":"a","description":"via AI Switch"}
        ]},"aiSwitch":{"managedModelPickerOptions":[
            {"model":"a","label":"a","description":"via AI Switch"}
        ]}});
        merge(&mut config, &[]).unwrap();
        let options = config
            .get("modelPicker")
            .and_then(|value| value.get("options"))
            .and_then(Value::as_array);
        assert!(options.is_none() || options.is_some_and(Vec::is_empty));
        let managed = config
            .get("aiSwitch")
            .and_then(|value| value.get("managedModelPickerOptions"));
        assert!(managed.is_none() || managed.and_then(Value::as_array).is_some_and(Vec::is_empty));
    }

    #[test]
    fn claude_model_picker_write_is_idempotent() {
        let mut config = json!({"customRoot": 42, "modelPicker": {"options": []}});
        merge(&mut config, &["a", "b"]).unwrap();
        let once = config.clone();
        merge(&mut config, &["a", "b"]).unwrap();
        assert_eq!(config, once);
        assert_eq!(config["customRoot"], 42);
    }

    #[test]
    fn claude_model_picker_conflict_preserves_original() {
        let mut config = json!({"modelPicker": "not-an-object"});
        let before = config.clone();
        assert!(merge(&mut config, &["a"]).is_err());
        assert_eq!(config, before);
    }
}
