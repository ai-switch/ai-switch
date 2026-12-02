//! Gemini CLI `.env` and `settings.json` merge helpers. Managed keys are
//! replaced; comments, unknown keys and unmanaged entries are preserved.

use serde_json::{json, Map, Value};

const MANAGED: &[&str] = &["GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY"];

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// Replace only the two managed keys, keeping comments and other entries.
pub fn merge_env(existing: &str, base_url: &str, api_key: &str) -> Result<String, String> {
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    let mut seen = [false; 2];
    for line in &mut lines {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            return Err("invalid .env line".to_string());
        };
        let key = key.trim().to_string();
        if key.is_empty() || !key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
            return Err("invalid .env key".to_string());
        }
        for (index, managed) in MANAGED.iter().enumerate() {
            if key == *managed {
                let value = if index == 0 { base_url } else { api_key };
                *line = format!("{key}=\"{}\"", escape(value));
                seen[index] = true;
            }
        }
    }
    let mut out = lines;
    for (index, managed) in MANAGED.iter().enumerate() {
        if !seen[index] {
            let value = if index == 0 { base_url } else { api_key };
            out.push(format!("{managed}=\"{}\"", escape(value)));
        }
    }
    Ok(out.join("\n") + "\n")
}

pub fn merge_settings(existing: &str, base_url: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(existing).map_err(|error| error.to_string())?;
    let mut object = value.as_object().cloned().ok_or("settings must be an object")?;
    let mut env = object
        .get("env")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or(Map::new());
    env.insert("GOOGLE_GEMINI_BASE_URL".into(), json!(base_url));
    object.insert("env".into(), Value::Object(env));
    serde_json::to_string_pretty(&Value::Object(object)).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_env_merge_preserves_comments_and_quotes() {
        let existing = "# user comment\nKEEP_ME=unchanged\nGEMINI_API_KEY=\"old\"\n";
        let merged = merge_env(existing, "http://127.0.0.1:43111", "sk-\"quoted\"").unwrap();
        assert!(merged.contains("# user comment"));
        assert!(merged.contains("KEEP_ME=unchanged"));
        assert!(merged.contains("GOOGLE_GEMINI_BASE_URL=\"http://127.0.0.1:43111\""));
        assert!(merged.contains("sk-\\\"quoted\\\""));
        assert_eq!(merged.matches("GEMINI_API_KEY=").count(), 1);
    }

    #[test]
    fn gemini_env_merge_is_idempotent() {
        let once = merge_env("# c\n", "http://a", "sk-1").unwrap();
        let twice = merge_env(&once, "http://a", "sk-1").unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn gemini_env_rejects_malformed_files() {
        assert!(merge_env("not an env line", "a", "b").is_err());
        assert!(merge_settings("[]", "http://a").is_err());
    }

    #[test]
    fn gemini_settings_merge_keeps_unknown_fields() {
        let merged = merge_settings(
            r#"{"theme":"dark","env":{"OTHER":"keep","GEMINI_API_KEY":"old"}}"#,
            "http://a",
        )
        .unwrap();
        let value: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["env"]["OTHER"], "keep");
        assert_eq!(value["env"]["GOOGLE_GEMINI_BASE_URL"], "http://a");
    }
}
