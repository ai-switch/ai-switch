//! Detect an already-logged-in vendor CLI credentials file and import it
//! through the same official-account path as Codex OAuth. Detection never
//! reads the file contents and import is always explicit.

use crate::error::AppError;
use crate::services::codex_oauth::credential::import_account;
use crate::services::codex_oauth::ImportedCodexAccount;
use crate::services::cpa_import_service::parse_cpa_text;
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionVendor {
    Claude,
    Copilot,
    Gemini,
    Grok,
}

impl SubscriptionVendor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Copilot => "copilot",
            Self::Gemini => "gemini",
            Self::Grok => "grok",
        }
    }

    fn candidates(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &[".claude/.credentials.json", ".claude/credentials.json"],
            Self::Copilot => &[".copilot/auth.json", ".config/github-copilot/apps.json"],
            Self::Gemini => &[".gemini/oauth_creds.json"],
            Self::Grok => &[".grok/auth.json", ".xai/auth.json"],
        }
    }

    fn type_hint(self) -> Option<&'static str> {
        match self {
            Self::Claude => None,
            Self::Copilot => Some("codex"),
            Self::Gemini => Some("gemini"),
            Self::Grok => Some("grok"),
        }
    }
}

fn home_dir() -> Result<PathBuf, AppError> {
    BaseDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .ok_or_else(|| AppError::Validation {
            code: "validation.home_dir_unavailable",
            message: "Could not resolve the user home directory".to_string(),
            details: None,
            recoverable: true,
        })
}

/// Resolve the first existing path relative to `home` without reading it.
pub fn detect_subscription_login_for_home(
    vendor: SubscriptionVendor,
    home: &Path,
) -> Option<String> {
    vendor
        .candidates()
        .iter()
        .map(|relative| home.join(relative))
        .find(|path| path.is_file())
        .map(|path| path.display().to_string())
}

pub fn detect_subscription_login(vendor: SubscriptionVendor) -> Result<Option<String>, AppError> {
    Ok(detect_subscription_login_for_home(vendor, &home_dir()?))
}

fn typed_payload(vendor: SubscriptionVendor, text: &str) -> Result<String, AppError> {
    if vendor == SubscriptionVendor::Grok {
        let value: Value = serde_json::from_str(text).map_err(|_| prepare_error())?;
        if value.as_object().is_some_and(|object| {
            object
                .keys()
                .any(|key| key.starts_with("https://auth.x.ai::"))
        }) {
            return Ok(crate::services::codex_oauth::prepare_grok_login(text)?.to_string());
        }
    }
    let invalid = || AppError::Validation {
        code: "validation.subscription_login_invalid",
        message: "Login file is not valid JSON".to_string(),
        details: None,
        recoverable: true,
    };
    let Some(hint) = vendor.type_hint() else {
        return Ok(text.to_string());
    };
    let mut value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    if let Value::Object(object) = &mut value {
        object.entry("type").or_insert_with(|| json!(hint));
    }
    serde_json::to_string(&value).map_err(|_| invalid())
}

fn prepare_error() -> AppError {
    AppError::Validation {
        code: "validation.subscription_login_invalid",
        message: "Could not prepare local login credentials".into(),
        details: None,
        recoverable: true,
    }
}
async fn prepare_subscription_login_at(
    vendor: SubscriptionVendor,
    path: &Path,
) -> Result<Vec<Value>, AppError> {
    use tokio::io::AsyncReadExt;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| prepare_error())?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| prepare_error())?;
    if bytes.len() > 1024 * 1024 {
        return Err(prepare_error());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| prepare_error())?;
    let typed = typed_payload(vendor, text).map_err(|_| prepare_error())?;
    let credentials = parse_cpa_text(&typed).map_err(|_| prepare_error())?;
    credentials
        .iter()
        .map(|credential| {
            let mut payload =
                crate::services::codex_oauth::credential::prepared_payload(credential)?;
            if vendor == SubscriptionVendor::Copilot {
                payload["auth_kind"] = json!("copilot");
            }
            Ok(payload)
        })
        .collect()
}
/// Read-only preparation; only explicit account-save may persist this draft.
pub async fn prepare_subscription_login_core(
    vendor: SubscriptionVendor,
) -> Result<Vec<Value>, AppError> {
    let path = detect_subscription_login(vendor)?.ok_or_else(prepare_error)?;
    prepare_subscription_login_at(vendor, Path::new(&path)).await
}

/// Explicit import only. The source credentials file is read, never rewritten.
pub async fn import_subscription_login_core(
    pool: &SqlitePool,
    vendor: SubscriptionVendor,
    batch_name: &str,
    path: Option<&str>,
) -> Result<Vec<ImportedCodexAccount>, AppError> {
    if batch_name.trim().is_empty() {
        return Err(AppError::Validation {
            code: "validation.batch_name_required",
            message: "Batch name is required".to_string(),
            details: None,
            recoverable: true,
        });
    }
    let path = match path {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(detect_subscription_login(vendor)?.ok_or_else(|| {
            AppError::Validation {
                code: "validation.subscription_login_not_found",
                message: format!(
                    "No {} login file found. Log in with the vendor CLI first.",
                    vendor.as_str()
                ),
                details: None,
                recoverable: true,
            }
        })?),
    };
    let text = tokio::fs::read_to_string(&path)
        .await
        .map_err(|error| AppError::Filesystem {
            code: "filesystem.subscription_login_unreadable",
            message: format!("Could not read {}: {error}", path.display()),
            details: None,
            recoverable: true,
        })?;
    let typed = typed_payload(vendor, &text)?;
    let credentials = parse_cpa_text(&typed)?;
    let mut imported = Vec::new();
    for mut credential in credentials {
        if vendor == SubscriptionVendor::Copilot {
            if let Ok(mut config) = serde_json::from_str::<Value>(&credential.config_json) {
                if let Some(object) = config.as_object_mut() {
                    object.insert("auth_kind".to_string(), json!("copilot"));
                    object.insert(
                        "token_endpoint".to_string(),
                        json!("https://github.com/login/oauth/access_token"),
                    );
                }
                credential.config_json = config.to_string();
            }
        }
        imported.push(import_account(pool, batch_name, credential).await?);
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_hint_is_injected_without_overwriting_an_explicit_one() {
        let typed = typed_payload(SubscriptionVendor::Gemini, r#"{"access_token":"a"}"#).unwrap();
        let value: Value = serde_json::from_str(&typed).unwrap();
        assert_eq!(value["type"], "gemini");
        let explicit = typed_payload(
            SubscriptionVendor::Gemini,
            r#"{"type":"grok","access_token":"a"}"#,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&explicit).unwrap();
        assert_eq!(value["type"], "grok");
    }

    #[test]
    fn claude_native_shape_is_left_untouched() {
        let raw = r#"{"claudeAiOauth":{"accessToken":"a"}}"#;
        assert_eq!(typed_payload(SubscriptionVendor::Claude, raw).unwrap(), raw);
    }

    #[test]
    fn candidates_are_relative_to_home() {
        for vendor in [
            SubscriptionVendor::Claude,
            SubscriptionVendor::Copilot,
            SubscriptionVendor::Gemini,
            SubscriptionVendor::Grok,
        ] {
            assert!(vendor
                .candidates()
                .iter()
                .all(|path| !Path::new(path).is_absolute()));
        }
    }

    #[tokio::test]
    async fn subscription_import_requires_valid_vendor_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("bad-login.json");
        tokio::fs::write(&path, "not json").await.unwrap();
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let error = import_subscription_login_core(
            &pool,
            SubscriptionVendor::Gemini,
            "batch",
            Some(&path.display().to_string()),
        )
        .await
        .expect_err("invalid file must be rejected");
        assert!(format!("{error:?}").contains("subscription_login_invalid"));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn subscription_detect_does_not_import() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let file = home.join(".gemini/oauth_creds.json");
        tokio::fs::create_dir_all(file.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&file, r#"{"access_token":"synthetic"}"#)
            .await
            .unwrap();
        let detected = detect_subscription_login_for_home(SubscriptionVendor::Gemini, home);
        assert_eq!(detected, Some(file.display().to_string()));
        assert!(detect_subscription_login_for_home(SubscriptionVendor::Claude, home).is_none());
        // Detection only touches the filesystem; no database is involved.
        assert_eq!(file.metadata().unwrap().len(), 28);
    }
}

#[cfg(test)]
mod grok_auth_store_tests {
    use super::*;
    #[test]
    fn actual_official_grok_store_is_normalized_before_import() {
        let raw = r#"{"https://auth.x.ai::b1a00492-073a-47ea-816f-4c329264a828":{"auth_mode":"oauth2","key":"fixture-access","refresh_token":"fixture-refresh"}}"#;
        let typed = typed_payload(SubscriptionVendor::Grok, raw).unwrap();
        let parsed = parse_cpa_text(&typed).expect("native auth store is importable");
        let secret: Value = serde_json::from_str(&parsed[0].secret_payload_json).unwrap();
        assert_eq!(secret["access_token"], "fixture-access");
        assert_eq!(secret["refresh_token"], "fixture-refresh");
    }
}

#[cfg(test)]
mod prepare_oauth_tests {
    use super::*;
    #[tokio::test]
    async fn preparing_local_credentials_is_bounded_and_never_modifies_source() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("oauth.json");
        let text = r#"{"access_token":"fixture-access","refresh_token":"fixture-refresh"}"#;
        tokio::fs::write(&path, text).await.unwrap();
        let prepared = prepare_subscription_login_at(SubscriptionVendor::Gemini, &path)
            .await
            .unwrap();
        assert_eq!(prepared[0]["type"], "gemini");
        assert_eq!(prepared[0]["access_token"], "fixture-access");
        assert_eq!(tokio::fs::read_to_string(&path).await.unwrap(), text);
        tokio::fs::write(&path, vec![b'x'; 1024 * 1024 + 1])
            .await
            .unwrap();
        assert!(
            prepare_subscription_login_at(SubscriptionVendor::Gemini, &path)
                .await
                .is_err()
        );
    }
}
