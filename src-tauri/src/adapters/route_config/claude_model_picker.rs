//! Merge automatically generated Claude Code picker rows without owning user rows.
use super::invalid_existing_config;
use crate::error::AppError;
use serde_json::{Map, Value};
use std::path::Path;

/// Own exact generated rows, not the entire picker or arbitrary matching IDs.
/// If a user edits a generated row, it becomes manual and survives future writes.
pub(super) fn merge_model_picker(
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
    let models = models
        .iter()
        .map(|model| model.trim())
        .filter(|model| !model.is_empty())
        .collect::<std::collections::BTreeSet<_>>();
    if models.is_empty() && previous.is_empty() {
        return Ok(());
    }

    // Work on copies so malformed user containers are rejected without replacing
    // them. The caller's coordinator will also leave the settings file untouched.
    let mut picker = match root.get("modelPicker") {
        Some(value) => value.as_object().cloned().ok_or_else(|| {
            invalid_existing_config(path, "JSON", "modelPicker must be an object")
        })?,
        None => Map::new(),
    };
    let mut options = match picker.get("options") {
        Some(value) => value.as_array().cloned().ok_or_else(|| {
            invalid_existing_config(path, "JSON", "modelPicker.options must be an array")
        })?,
        None => Vec::new(),
    };
    let mut metadata = match root.get("aiSwitch") {
        Some(value) => value
            .as_object()
            .cloned()
            .ok_or_else(|| invalid_existing_config(path, "JSON", "aiSwitch must be an object"))?,
        None => Map::new(),
    };
    options.retain(|option| !previous.contains(option));
    let mut seen = options
        .iter()
        .filter_map(|option| option.get("model").and_then(Value::as_str))
        .map(str::to_string)
        .collect::<std::collections::HashSet<_>>();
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
        metadata.insert(
            "managedModelPickerOptions".to_string(),
            Value::Array(generated),
        );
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

    fn generated(model: &str) -> Value {
        json!({"model": model, "label": model, "description": "via AI Switch"})
    }

    #[test]
    fn appends_unique_sorted_models_after_manual_rows() {
        let manual = json!({"model":"manual","label":"My own model","extra":true});
        let mut config = json!({"modelPicker":{"options":[manual.clone()]}});
        merge(&mut config, &[" b ", "a", "a", "", "manual"]).unwrap();
        assert_eq!(
            config["modelPicker"]["options"],
            json!([manual, generated("a"), generated("b")])
        );
        assert_eq!(
            config["aiSwitch"]["managedModelPickerOptions"],
            json!([generated("a"), generated("b")])
        );
        let first = config.clone();
        merge(&mut config, &["a", "b", "manual"]).unwrap();
        assert_eq!(config, first);
    }

    #[test]
    fn removes_only_exact_generated_snapshots_on_refresh() {
        let manual = json!({"model":"manual","label":"Personal"});
        let mut config = json!({
            "modelPicker":{"replaceBuiltInOptions":false,"options":[manual.clone(),generated("old")]},
            "aiSwitch":{"routeProxy":{"enabled":true},"managedModelPickerOptions":[generated("old")]},
        });
        merge(&mut config, &["new"]).unwrap();
        assert_eq!(
            config["modelPicker"]["options"],
            json!([manual, generated("new")])
        );
        assert_eq!(config["aiSwitch"]["routeProxy"]["enabled"], true);
        assert_eq!(config["modelPicker"]["replaceBuiltInOptions"], false);
    }

    #[test]
    fn user_edited_generated_rows_become_manual_and_are_not_duplicated() {
        let edited =
            json!({"model":"same","label":"My edited label","description":"via AI Switch"});
        let mut config = json!({
            "modelPicker":{"options":[edited.clone()]},
            "aiSwitch":{"managedModelPickerOptions":[generated("same")]},
        });
        merge(&mut config, &["same", "new"]).unwrap();
        assert_eq!(
            config["modelPicker"]["options"],
            json!([edited.clone(), generated("new")])
        );
        assert_eq!(
            config["aiSwitch"]["managedModelPickerOptions"],
            json!([generated("new")])
        );
        merge(&mut config, &[]).unwrap();
        assert_eq!(config["modelPicker"]["options"], json!([edited]));
        assert!(
            config["aiSwitch"]
                .get("managedModelPickerOptions")
                .is_none()
        );
    }

    #[test]
    fn empty_catalog_removes_a_fully_generated_picker() {
        let mut config = json!({
            "modelPicker":{"options":[generated("old")]},
            "aiSwitch":{"managedModelPickerOptions":[generated("old")]},
        });
        merge(&mut config, &[]).unwrap();
        assert!(config.get("modelPicker").is_none());
        assert!(
            config["aiSwitch"]
                .get("managedModelPickerOptions")
                .is_none()
        );
    }

    #[test]
    fn empty_catalog_leaves_an_unmanaged_picker_untouched() {
        let mut config =
            json!({"modelPicker":{"replaceBuiltInOptions":true,"options":[]},"theme":"dark"});
        let original = config.clone();
        merge(&mut config, &[]).unwrap();
        assert_eq!(config, original);
        let mut fresh = json!({"theme":"dark"});
        merge(&mut fresh, &[]).unwrap();
        assert_eq!(fresh, json!({"theme":"dark"}));
    }

    #[test]
    fn preserves_an_explicit_replace_builtin_flag() {
        let mut config = json!({"modelPicker":{"replaceBuiltInOptions":true,"options":[]}});
        merge(&mut config, &["coder"]).unwrap();
        assert_eq!(config["modelPicker"]["replaceBuiltInOptions"], true);
        assert_eq!(
            config["modelPicker"]["options"],
            json!([generated("coder")])
        );
    }

    #[test]
    fn invalid_picker_containers_are_rejected_without_replacing_them() {
        for invalid in [json!([]), json!("custom"), json!({"options":{}})] {
            let mut config = json!({"modelPicker":invalid});
            let original = config.clone();
            assert!(merge(&mut config, &["coder"]).is_err());
            assert_eq!(config, original);
        }
    }
}

#[cfg(test)]
mod host_tests {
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
