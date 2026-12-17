use super::{RouteConfigInput, TargetAdapter, TargetInspection};
use crate::{error::AppError, models::platform::PlatformId};
use std::path::{Path, PathBuf};
use serde_json::{json, Map, Value};

pub(super) struct GeminiEnvAdapter;

impl TargetAdapter for GeminiEnvAdapter {
    fn target_key(&self) -> &'static str {
        "gemini_cli_env"
    }
    fn client_key(&self) -> &'static str {
        "gemini_cli"
    }
    fn client_display_name(&self) -> &'static str {
        "Gemini CLI environment"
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
        home.join(".gemini").join(".env")
    }

    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        let text = match existing {
            Some(bytes) => std::str::from_utf8(bytes)
                .map_err(|_| invalid(path, "file must be UTF-8"))?
                .to_string(),
            None => String::new(),
        };
        let entries = parse_env_entries(&text).map_err(|error| invalid(path, error))?;
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let had_trailing = text.ends_with('\n');
        let mut out = unmanaged_text(&entries);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(&format!(
            "GOOGLE_GEMINI_BASE_URL=\"{}\"{newline}GEMINI_API_KEY=\"{}\"",
            escape(&input.base_url),
            escape(&input.route_proxy_key)
        ));
        if had_trailing {
            out.push_str(newline);
        }
        Ok(out.into_bytes())
    }

    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return TargetInspection::invalid();
        };
        let Ok(entries) = parse_env_entries(text) else {
            return TargetInspection::invalid();
        };
        let has_base = entries
            .iter()
            .any(|entry| entry.key == Some("GOOGLE_GEMINI_BASE_URL"));
        let has_key = entries
            .iter()
            .any(|entry| entry.key == Some("GEMINI_API_KEY"));
        TargetInspection::valid(has_base && has_key)
    }
}

pub(crate) fn clear_managed_values(existing: Option<&[u8]>) -> Result<Vec<u8>, AppError> {
    let path = Path::new(".gemini/.env");
    let text = match existing {
        Some(bytes) => std::str::from_utf8(bytes)
            .map_err(|_| invalid(path, "file must be UTF-8"))?
            .to_string(),
        None => String::new(),
    };
    let entries = parse_env_entries(&text).map_err(|error| invalid(path, error))?;
    Ok(unmanaged_text(&entries).into_bytes())
}

struct EnvEntry<'a> {
    key: Option<&'a str>,
    raw: &'a str,
}

fn unmanaged_text(entries: &[EnvEntry<'_>]) -> String {
    entries
        .iter()
        .filter(|entry| !matches!(entry.key, Some("GEMINI_API_KEY" | "GOOGLE_GEMINI_BASE_URL")))
        .map(|entry| entry.raw)
        .collect()
}

// Scan logical assignments rather than physical lines: a quoted value can
// contain comments and assignment-looking lines that must not be edited.
// Raw spans retain the user's exact whitespace, comments and newline bytes.
fn parse_env_entries(text: &str) -> Result<Vec<EnvEntry<'_>>, &'static str> {
    if text.contains('\0') {
        return Err("file contains a NUL byte");
    }
    let bytes = text.as_bytes();
    let mut entries = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let line_end = text[start..]
            .find('\n')
            .map_or(text.len(), |offset| start + offset);
        let line = &text[start..line_end];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            let end = if line_end < text.len() {
                line_end + 1
            } else {
                line_end
            };
            entries.push(EnvEntry {
                key: None,
                raw: &text[start..end],
            });
            start = end;
            continue;
        }
        let equals = line.find('=').ok_or("expected KEY=value assignment")?;
        let key = line[..equals].trim();
        let key = key.strip_prefix("export ").unwrap_or(key).trim();
        if !valid_key(key) {
            return Err("environment variable name is invalid");
        }
        let value = &line[equals + 1..];
        let value_start = start + equals + 1 + value.len() - value.trim_start().len();
        let mut end = line_end;
        if let Some(&quote @ (b'\'' | b'"' | b'`')) = bytes.get(value_start) {
            let mut cursor = value_start + 1;
            let mut close = None;
            while cursor < text.len() {
                match bytes[cursor] {
                    b'\\' => cursor += 2,
                    byte if byte == quote => {
                        close = Some(cursor);
                        break;
                    }
                    _ => cursor += 1,
                }
            }
            let close = close.ok_or("unterminated quoted environment value")?;
            end = text[close + 1..]
                .find('\n')
                .map_or(text.len(), |offset| close + 1 + offset);
            let trailing = text[close + 1..end].trim();
            if !trailing.is_empty() && !trailing.starts_with('#') {
                return Err("unexpected text after quoted environment value");
            }
        }
        if end < text.len() {
            end += 1;
        }
        entries.push(EnvEntry {
            key: Some(key),
            raw: &text[start..end],
        });
        start = end;
    }
    Ok(entries)
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}
fn invalid(path: &Path, details: &str) -> AppError {
    AppError::Validation {
        code: "validation.route_config_existing_invalid",
        message: format!("Cannot safely update Gemini CLI environment file: {details}"),
        details: Some(path.display().to_string()),
        recoverable: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> RouteConfigInput {
        RouteConfigInput {
            base_url: "http://127.0.0.1:29527".into(),
            route_proxy_key: "secret.local.gemini_cli".into(),
            route_proxy_key_aliases: vec![],
            claude_env: Default::default(),
            client_models: vec![],
            codex_keep_login_state: false,
            codex_default_model: None,
        }
    }
    #[test]
    fn updates_only_managed_dotenv_values_and_preserves_comments() {
        let adapter = GeminiEnvAdapter;
        let path = Path::new(".gemini/.env");
        let old = b"# user comment\nOTHER='keep'\nGEMINI_API_KEY=old\n";
        let rendered = adapter.render(path, Some(old), &input()).unwrap();
        let text = String::from_utf8(rendered.clone()).unwrap();
        assert!(text.contains("# user comment"));
        assert!(text.contains("OTHER='keep'"));
        assert!(text.contains("GEMINI_API_KEY=\"secret.local.gemini_cli\""));
        assert_eq!(
            adapter.render(path, Some(&rendered), &input()).unwrap(),
            rendered
        );
    }
    #[test]
    fn refuses_malformed_dotenv_and_inspects_managed_files() {
        let adapter = GeminiEnvAdapter;
        let path = Path::new(".gemini/.env");
        assert!(adapter.render(path, Some(b"BAD LINE"), &input()).is_err());
        assert!(
            adapter
                .inspect(path, Some(b"GEMINI_API_KEY=x\nGOOGLE_GEMINI_BASE_URL=y"))
                .managed
        );
    }

    #[test]
    fn clears_only_gemini_route_values_and_preserves_crlf_and_rejects_nul() {
        let existing = b"# user\r\nOTHER=keep\r\nexport GEMINI_API_KEY=route-key\r\nGOOGLE_GEMINI_BASE_URL=https://route.example\r\n";
        assert_eq!(
            clear_managed_values(Some(existing)).unwrap(),
            b"# user\r\nOTHER=keep\r\n"
        );
        assert!(clear_managed_values(Some(b"OTHER=keep\0bad")).is_err());
    }

    fn malformed_values() -> [&'static str; 7] {
        [
            "OTHER=\"unterminated\n",
            "GEMINI_API_KEY='unterminated\nGOOGLE_GEMINI_BASE_URL=route\n",
            "OTHER=`unterminated\n",
            r#"OTHER="escaped ending\""#,
            "OTHER=\"closed\" trailing\n",
            "OTHER=\"first\nsecond\n",
            "OTHER='closed'\nGOOGLE_GEMINI_BASE_URL=\"unterminated",
        ]
    }

    #[test]
    fn refuses_unclosed_or_ambiguous_quoted_values_before_rendering() {
        for existing in malformed_values() {
            let error = GeminiEnvAdapter
                .render(
                    Path::new(".gemini/.env"),
                    Some(existing.as_bytes()),
                    &input(),
                )
                .expect_err("malformed quotes must not be rewritten");
            assert!(matches!(
                error,
                AppError::Validation {
                    code: "validation.route_config_existing_invalid",
                    ..
                }
            ));
        }
    }

    #[test]
    fn malformed_quoted_values_are_not_reported_as_valid_configuration() {
        for existing in malformed_values() {
            let inspection =
                GeminiEnvAdapter.inspect(Path::new(".gemini/.env"), Some(existing.as_bytes()));
            assert_eq!(inspection.file_status, "invalid");
            assert!(!inspection.managed);
        }
    }

    #[test]
    fn refuses_malformed_quotes_before_clearing_managed_values() {
        for existing in malformed_values() {
            assert!(clear_managed_values(Some(existing.as_bytes())).is_err());
        }
    }

    #[test]
    fn preserves_valid_quoted_comments_escapes_and_unquoted_apostrophes() {
        let existing = b"# keep\r\nexport OTHER=\"quoted # value\\\" tail\" # comment \"\r\nNAME=O'Reilly # unbalanced comment '\r\nJSON={\"ok\":true}\r\nEMPTY= # comment `\r\n";
        let rendered = GeminiEnvAdapter
            .render(Path::new(".gemini/.env"), Some(existing), &input())
            .unwrap();
        assert!(rendered.starts_with(existing));
        assert_eq!(clear_managed_values(Some(&rendered)).unwrap(), existing);
        assert_eq!(
            GeminiEnvAdapter
                .render(Path::new(".gemini/.env"), Some(&rendered), &input())
                .unwrap(),
            rendered
        );
    }

    #[test]
    fn preserves_multiline_values_without_treating_their_contents_as_assignments() {
        let existing = b"# keep\r\nOTHER=\"first\r\nGEMINI_API_KEY=inside-double\r\nlast\"\r\nSINGLE='first\r\nGOOGLE_GEMINI_BASE_URL=inside-single\r\nlast'\r\nTICK=`first\nGEMINI_API_KEY=inside-backtick\nlast`\n";
        let mut with_managed = existing.to_vec();
        with_managed.extend_from_slice(b"GEMINI_API_KEY=old\nGOOGLE_GEMINI_BASE_URL=old\n");
        assert_eq!(clear_managed_values(Some(&with_managed)).unwrap(), existing);
        let rendered = GeminiEnvAdapter
            .render(Path::new(".gemini/.env"), Some(&with_managed), &input())
            .unwrap();
        assert!(rendered.starts_with(existing));
        assert_eq!(
            GeminiEnvAdapter
                .render(Path::new(".gemini/.env"), Some(&rendered), &input())
                .unwrap(),
            rendered
        );
        let inspection = GeminiEnvAdapter.inspect(Path::new(".gemini/.env"), Some(existing));
        assert_eq!(inspection.file_status, "unmanaged");
        assert!(!inspection.managed);
        assert!(
            GeminiEnvAdapter
                .inspect(Path::new(".gemini/.env"), Some(&rendered))
                .managed
        );
    }

    #[test]
    fn escaped_managed_values_remain_valid_and_idempotent() {
        let mut settings = input();
        settings.route_proxy_key = "fake\\path\"quoted\nline\rreturn".into();
        let rendered = GeminiEnvAdapter
            .render(Path::new(".gemini/.env"), None, &settings)
            .unwrap();
        let text = std::str::from_utf8(&rendered).unwrap();
        assert!(text.contains(r#"GEMINI_API_KEY="fake\\path\"quoted\nline\rreturn""#));
        assert!(
            GeminiEnvAdapter
                .inspect(Path::new(".gemini/.env"), Some(&rendered))
                .managed
        );
        assert_eq!(
            GeminiEnvAdapter
                .render(Path::new(".gemini/.env"), Some(&rendered), &settings)
                .unwrap(),
            rendered
        );
        assert!(clear_managed_values(Some(&rendered)).unwrap().is_empty());
    }

    #[tokio::test]
    async fn malformed_quoted_companion_aborts_group_without_modifying_either_file() {
        use super::super::{RouteConfigPathContext, TargetAdapterRegistry};
        use crate::services::config_write_service::{
            ConfigWriteCoordinator, ConfigWriteRequest, ConfigWriteRuntimeState,
        };
        let root = tempfile::tempdir().unwrap();
        let paths = crate::paths::AppPaths::from_data_dir(root.path().join("app-data"));
        paths.ensure().await.unwrap();
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        crate::database::repositories::target_repository::TargetRepository::ensure_defaults(&pool)
            .await
            .unwrap();
        let home = root.path().join("home");
        let gemini = home.join(".gemini");
        tokio::fs::create_dir_all(&gemini).await.unwrap();
        let original_settings =
            br#"{"security":{"auth":{"selectedType":"oauth-personal"}},"userSetting":"keep"}"#;
        let original_env = b"# preserve\r\nOTHER=\"unterminated\r\n";
        tokio::fs::write(gemini.join("settings.json"), original_settings)
            .await
            .unwrap();
        tokio::fs::write(gemini.join(".env"), original_env)
            .await
            .unwrap();
        let registry = TargetAdapterRegistry::new();
        let requests = ["gemini_cli", "gemini_cli_env"]
            .into_iter()
            .map(|target| ConfigWriteRequest {
                adapter: registry.by_target_key(target).unwrap(),
                home: home.clone(),
                input: input(),
                path_context: RouteConfigPathContext::default(),
            })
            .collect();
        assert!(ConfigWriteCoordinator::write_group(
            &paths,
            &pool,
            &ConfigWriteRuntimeState::default(),
            requests
        )
        .await
        .is_err());
        assert_eq!(
            tokio::fs::read(gemini.join("settings.json")).await.unwrap(),
            original_settings
        );
        assert_eq!(
            tokio::fs::read(gemini.join(".env")).await.unwrap(),
            original_env
        );
    }
}

// The standalone Gemini setup command uses the same parser as grouped writes.
pub fn merge_env(existing: &str, base_url: &str, api_key: &str) -> Result<String, String> {
    let input = RouteConfigInput {
        base_url: base_url.to_string(),
        route_proxy_key: api_key.to_string(),
        route_proxy_key_aliases: Vec::new(),
        claude_env: Default::default(),
        client_models: Vec::new(),
        codex_keep_login_state: false,
        codex_default_model: None,
    };
    let bytes = GeminiEnvAdapter
        .render(Path::new(".gemini/.env"), Some(existing.as_bytes()), &input)
        .map_err(|err| err.to_string())?;
    String::from_utf8(bytes).map_err(|err| err.to_string())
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
mod host_tests {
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
