use crate::app_state::AppState;
use crate::error::ApiError;
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::models::direct_mode::{DirectModeStatus, DirectModeTarget};
use crate::services::direct_mode_service::DirectModeService;
use crate::services::direct_mode_targets::targets_for;
use tauri::State;

#[tauri::command]
pub async fn get_client_direct_modes(
    state: State<'_, AppState>,
) -> Result<Vec<DirectModeStatus>, ApiError> {
    DirectModeService::statuses(&state.pool)
        .await
        .map_err(ApiError::from)
}

/// Desktop-only: target discovery is derived from the stored credential, not
/// from a browser-supplied client/platform pair.
#[tauri::command(rename_all = "snake_case")]
pub async fn get_client_direct_targets(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<Vec<DirectModeTarget>, ApiError> {
    let credential = RouteCredentialRepository::get(&state.pool, &credential_id)
        .await
        .map_err(ApiError::from)?;
    Ok(targets_for(&credential.kind, &credential.provider, &credential.config_json))
}

#[tauri::command]
pub async fn enable_client_direct_mode(
    state: State<'_, AppState>,
    credential_id: String,
    client_key: Option<String>,
    platform: Option<String>,
) -> Result<DirectModeStatus, ApiError> {
    let target = match (client_key.as_deref(), platform.as_deref()) {
        (Some(client), Some(platform)) => Some((client, platform)),
        _ => None,
    };
    DirectModeService::enable_for_target(
        &state.paths,
        &state.pool,
        &state.config_writes,
        &credential_id,
        target,
    )
    .await
    .map_err(ApiError::from)
}
