use crate::app_state::AppState;
use crate::error::ApiError;
use crate::services::pii_model::{pii_model_runtime, PiiModelStatusView};
use tauri::State;

#[tauri::command]
pub async fn get_pii_model_status(
    state: State<'_, AppState>,
) -> Result<PiiModelStatusView, ApiError> {
    Ok(pii_model_runtime().status(&state.paths).await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_pii_model_download(
    state: State<'_, AppState>,
    mirror: Option<String>,
) -> Result<(), ApiError> {
    pii_model_runtime()
        .downloads()
        .start(&state.paths, mirror.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn cancel_pii_model_download() -> Result<(), ApiError> {
    pii_model_runtime().downloads().cancel();
    Ok(())
}

#[tauri::command]
pub async fn delete_pii_model(state: State<'_, AppState>) -> Result<(), ApiError> {
    pii_model_runtime()
        .delete(&state.paths)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn warm_pii_model(
    state: State<'_, AppState>,
) -> Result<PiiModelStatusView, ApiError> {
    pii_model_runtime()
        .warm(&state.paths)
        .await
        .map_err(ApiError::from)
}
