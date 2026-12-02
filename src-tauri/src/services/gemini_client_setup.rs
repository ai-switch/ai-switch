//! Gemini CLI client configuration writer. Paths are always derived from the
//! host home directory; a remote caller cannot name a path.

use crate::adapters::route_config::gemini_env;
use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| AppError::Filesystem {
            code: "filesystem.gemini_client_config",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
    }
    let temp = path.with_extension(format!("ai-switch-{}.tmp", uuid::Uuid::new_v4().simple()));
    fs::write(&temp, bytes).map_err(|error| AppError::Filesystem {
        code: "filesystem.gemini_client_config",
        message: error.to_string(),
        details: None,
        recoverable: true,
    })?;
    fs::rename(&temp, path).map_err(|error| AppError::Filesystem {
        code: "filesystem.gemini_client_config",
        message: format!("Could not finalize Gemini client config: {error}"),
        details: None,
        recoverable: true,
    })?;
    Ok(())
}

fn existing_text(path: &Path) -> Result<String, AppError> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|error| AppError::Validation {
            code: "validation.gemini_client_config_encoding",
            message: format!("{} must be UTF-8: {error}", path.display()),
            details: None,
            recoverable: true,
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(AppError::Filesystem {
            code: "filesystem.gemini_client_config",
            message: error.to_string(),
            details: None,
            recoverable: true,
        }),
    }
}

/// Write both Gemini CLI files from the merged snapshots. Validation happens
/// before either file is touched, so a malformed existing file is a no-op.
pub fn write_gemini_client_config(
    home: &Path,
    base_url: &str,
    api_key: &str,
) -> Result<(PathBuf, PathBuf), AppError> {
    let env_path = home.join(".gemini").join(".env");
    let settings_path = home.join(".gemini").join("settings.json");
    let env = gemini_env::merge_env(&existing_text(&env_path)?, base_url, api_key)
        .map_err(|message| AppError::Validation {
            code: "validation.gemini_env_config",
            message,
            details: None,
            recoverable: true,
        })?;
    let settings = gemini_env::merge_settings(&existing_text(&settings_path)?, base_url)
        .map_err(|message| AppError::Validation {
            code: "validation.gemini_settings_config",
            message,
            details: None,
            recoverable: true,
        })?;
    write_atomic(&env_path, env.as_bytes())?;
    write_atomic(&settings_path, settings.as_bytes())?;
    Ok((env_path, settings_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_client_writes_both_files_without_losing_user_data() {
        let home = tempfile::tempdir().unwrap();
        let gemini = home.path().join(".gemini");
        fs::create_dir_all(&gemini).unwrap();
        fs::write(gemini.join(".env"), "# keep\nOTHER=1\n").unwrap();
        fs::write(gemini.join("settings.json"), r#"{"theme":"dark"}"#).unwrap();
        let (env_path, settings_path) =
            write_gemini_client_config(home.path(), "http://127.0.0.1:43111", "sk-fixture").unwrap();
        let env = fs::read_to_string(env_path).unwrap();
        assert!(env.contains("# keep"));
        assert!(env.contains("OTHER=1"));
        assert!(env.contains("GEMINI_API_KEY=\"sk-fixture\""));
        let settings: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(settings_path).unwrap()).unwrap();
        assert_eq!(settings["theme"], "dark");
        assert_eq!(settings["env"]["GOOGLE_GEMINI_BASE_URL"], "http://127.0.0.1:43111");
    }

    #[test]
    fn gemini_client_rejects_malformed_existing_file_without_writing() {
        let home = tempfile::tempdir().unwrap();
        let gemini = home.path().join(".gemini");
        fs::create_dir_all(&gemini).unwrap();
        fs::write(gemini.join(".env"), "not an env line").unwrap();
        assert!(write_gemini_client_config(home.path(), "http://a", "sk").is_err());
        assert!(!gemini.join("settings.json").exists());
    }
}
