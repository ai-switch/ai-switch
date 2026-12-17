use crate::app_state::AppState;
use crate::error::ApiError;
use crate::models::config_snapshot::ConfigWriteOutcome;
use crate::services::route_config_service::{ClaudeSlotPlan, RouteConfigService};
use crate::services::route_proxy_https_service::RouteProxyHttpsService;
use crate::services::route_proxy_service::{RouteProxyService, RouteProxyStatus};
use tauri::State;

#[tauri::command]
pub async fn start_route_proxy(state: State<'_, AppState>) -> Result<RouteProxyStatus, ApiError> {
    RouteProxyHttpsService::start_proxy(&state)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn stop_route_proxy(state: State<'_, AppState>) -> Result<RouteProxyStatus, ApiError> {
    RouteProxyHttpsService::stop_proxy(state.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn get_route_proxy_status(
    state: State<'_, AppState>,
) -> Result<RouteProxyStatus, ApiError> {
    Ok(RouteProxyService::status(&state.route_proxy).await)
}

#[tauri::command]
pub async fn get_route_proxy_key(
    state: State<'_, AppState>,
    platform: String,
) -> Result<String, ApiError> {
    RouteProxyService::get_or_create_platform_key(&state.pool, &platform)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn get_route_proxy_pool_member_ids(
    state: State<'_, AppState>,
) -> Result<Vec<String>, ApiError> {
    crate::database::repositories::route_pool_repository::RoutePoolRepository::list_member_ids(
        &state.pool,
        "codex",
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn get_route_proxy_active_attempts(
    state: State<'_, AppState>,
) -> Result<crate::services::route_proxy_active_attempts::ActiveProxyAttemptSnapshot, ApiError> {
    Ok(state.route_proxy.active_attempts().snapshot())
}

#[tauri::command]
pub async fn list_route_proxy_account_summaries(
    state: State<'_, AppState>,
    platform: String,
) -> Result<Vec<crate::models::route_credential::RouteProxyAccountSummary>, ApiError> {
    let activity = state.route_proxy.activity();
    crate::services::route_credential_service::RouteCredentialService::list_summaries(
        &state.pool,
        &activity,
        &platform,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn write_route_proxy_configs(
    state: State<'_, AppState>,
    base_url: Option<String>,
    platform: String,
    client_keys: Option<Vec<String>>,
    codex_default_model: Option<String>,
) -> Result<Vec<ConfigWriteOutcome>, ApiError> {
    let status = RouteProxyService::status(&state.route_proxy).await;
    let resolved = base_url
        .and_then(|value| {
            let trimmed = value.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        })
        .or(status.base_url)
        .ok_or_else(|| {
            ApiError::from(crate::error::AppError::Validation {
                code: "validation.route_proxy_not_running",
                message: "Start the route proxy before writing config files".to_string(),
                details: None,
                recoverable: true,
            })
        })?;

    RouteConfigService::write_configs_with_codex_default_model(
        &state.paths,
        &state.pool,
        &state.config_writes,
        &resolved,
        &platform,
        client_keys.as_deref(),
        codex_default_model.as_deref(),
    )
    .await
    .map_err(ApiError::from)
}

/// Whether writing config now would change the file on disk — the app only
/// writes on demand, so model-slot and client-config edits sit unapplied until
/// the user asks for a write.
#[tauri::command]
pub async fn route_config_write_is_stale(
    state: State<'_, AppState>,
    base_url: Option<String>,
    platform: String,
    client_keys: Option<Vec<String>>,
    codex_default_model: Option<String>,
) -> Result<bool, ApiError> {
    let status = RouteProxyService::status(&state.route_proxy).await;
    let Some(resolved) = base_url
        .and_then(|value| {
            let trimmed = value.trim().to_string();
            (!trimmed.is_empty()).then_some(trimmed)
        })
        .or(status.base_url)
    else {
        // Proxy not running: writing is unavailable, so there is nothing to nudge about.
        return Ok(false);
    };

    Ok(RouteConfigService::config_write_is_stale_with_model(
        &state.paths,
        &state.pool,
        &resolved,
        &platform,
        client_keys.as_deref(),
        codex_default_model.as_deref(),
    )
    .await)
}

/// Read-only preview of what the next Claude config write would put into the
/// `/model` slots; no file is touched.
#[tauri::command]
pub async fn get_claude_slot_plan(state: State<'_, AppState>) -> Result<ClaudeSlotPlan, ApiError> {
    RouteConfigService::claude_slot_plan(&state.paths, &state.pool)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn list_route_proxy_catalog(
    state: State<'_, AppState>,
    platform: String,
) -> Result<Vec<serde_json::Value>, ApiError> {
    RouteProxyService::list_catalog(&state.pool, &platform)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn list_route_proxy_models(
    state: State<'_, AppState>,
    platform: String,
) -> Result<Vec<serde_json::Value>, ApiError> {
    RouteConfigService::list_proxy_models(&state.pool, &platform)
        .await
        .map_err(ApiError::from)
}
