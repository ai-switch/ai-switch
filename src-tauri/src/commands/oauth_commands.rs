use crate::app_state::AppState;
use crate::error::ApiError;
use crate::services::staged_oauth::{
    staged_oauth_runtime, StagedOAuthStatus, StartStagedOAuthInput,
};
use tauri::State;

#[tauri::command(rename_all = "snake_case")]
pub async fn start_subscription_oauth(
    state: State<'_, AppState>,
    input: StartStagedOAuthInput,
) -> Result<StagedOAuthStatus, ApiError> {
    staged_oauth_runtime()
        .start(state.pool.clone(), input)
        .await
        .map_err(ApiError::from)
}
#[tauri::command(rename_all = "snake_case")]
pub async fn get_subscription_oauth_status(
    session_id: String,
) -> Result<StagedOAuthStatus, ApiError> {
    staged_oauth_runtime()
        .status(&session_id)
        .await
        .map_err(ApiError::from)
}
#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_subscription_oauth(session_id: String) -> Result<StagedOAuthStatus, ApiError> {
    staged_oauth_runtime()
        .cancel(&session_id)
        .await
        .map_err(ApiError::from)
}
