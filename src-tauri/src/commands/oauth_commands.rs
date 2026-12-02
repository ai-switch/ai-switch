//! Staged OAuth commands. They manage in-memory state only; the caller must
//! explicitly save a draft through the existing official-account import path.

use crate::error::ApiError;
use crate::services::staged_oauth::{
    staged_oauth_runtime, StartStagedOAuthInput, StagedOAuthStatus,
};

fn runtime() -> &'static crate::services::staged_oauth::StagedOAuthRuntime {
    staged_oauth_runtime()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_subscription_oauth(
    input: StartStagedOAuthInput,
) -> Result<StagedOAuthStatus, ApiError> {
    runtime().start(input).map_err(|message| ApiError::from(
        crate::error::AppError::Validation {
            code: "oauth.start_failed",
            message,
            details: None,
            recoverable: true,
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_subscription_oauth_status(
    session_id: String,
) -> Result<StagedOAuthStatus, ApiError> {
    runtime().status(&session_id).map_err(|message| ApiError::from(
        crate::error::AppError::Validation {
            code: "oauth.session_not_found",
            message,
            details: None,
            recoverable: true,
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_subscription_oauth(
    session_id: String,
) -> Result<StagedOAuthStatus, ApiError> {
    runtime().cancel(&session_id).map_err(|message| ApiError::from(
        crate::error::AppError::Validation {
            code: "oauth.session_not_found",
            message,
            details: None,
            recoverable: true,
        },
    ))
}
