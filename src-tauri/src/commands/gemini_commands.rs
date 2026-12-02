//! Host-side Gemini CLI config write. No caller-supplied paths are accepted.

use crate::error::ApiError;
use crate::services::gemini_client_setup::write_gemini_client_config;
use crate::error::AppError;

#[tauri::command(rename_all = "snake_case")]
pub async fn configure_gemini_client(
    base_url: String,
    api_key: String,
) -> Result<(), ApiError> {
    let home = directories::BaseDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .ok_or_else(|| ApiError::from(AppError::Filesystem {
            code: "filesystem.gemini_client_config",
            message: "Could not resolve host home directory".to_string(),
            details: None,
            recoverable: true,
        }))?;
    write_gemini_client_config(&home, &base_url, &api_key)
        .map(|_| ())
        .map_err(ApiError::from)
}
