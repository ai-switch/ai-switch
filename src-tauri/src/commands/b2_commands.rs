//! B2 commands: quota overview, subscription login detection/import and
//! native config restore. Shared cores keep desktop and web behavior identical.

use crate::app_state::AppState;
use crate::core::quota_overview::{get_quota_overview_core, QuotaOverview};
use crate::core::subscription_login::{
    detect_subscription_login as detect_subscription_login_core, import_subscription_login_core,
    SubscriptionVendor,
};
use crate::core::traffic_replay::{
    get_traffic_replay_events_core, TrafficReplayCursor, TrafficReplayPage,
};
use crate::error::ApiError;
use crate::models::config_snapshot::ConfigWriteOutcome;
use crate::services::codex_oauth::ImportedCodexAccount;
use crate::services::config_write_service::ConfigWriteCoordinator;
use crate::services::privacy_mask_service::{privacy_mask_insights, PrivacyMaskAuditRow};
use tauri::State;

#[tauri::command]
pub async fn get_quota_overview(state: State<'_, AppState>) -> Result<QuotaOverview, ApiError> {
    get_quota_overview_core(&state.pool)
        .await
        .map_err(ApiError::from)
}

/// Read-only detection: never opens the credentials file and never imports.
#[tauri::command(rename_all = "snake_case")]
pub async fn detect_subscription_login(
    vendor: SubscriptionVendor,
) -> Result<Option<String>, ApiError> {
    detect_subscription_login_core(vendor).map_err(ApiError::from)
}

/// Explicit import through the same official-account path as Codex OAuth.
#[tauri::command]
pub async fn import_subscription_login(
    state: State<'_, AppState>,
    vendor: SubscriptionVendor,
    batch_name: String,
    path: Option<String>,
) -> Result<Vec<ImportedCodexAccount>, ApiError> {
    import_subscription_login_core(&state.pool, vendor, &batch_name, path.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_traffic_replay_events(
    state: State<'_, AppState>,
    since: String,
    until: String,
    cursor: Option<TrafficReplayCursor>,
    limit: Option<i64>,
) -> Result<TrafficReplayPage, ApiError> {
    get_traffic_replay_events_core(&state.pool, since, until, cursor, limit)
        .await
        .map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_privacy_mask_insights(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<PrivacyMaskAuditRow>, ApiError> {
    privacy_mask_insights(&state.pool, limit.unwrap_or(50))
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn restore_native_config(
    state: State<'_, AppState>,
    target_key: String,
) -> Result<ConfigWriteOutcome, ApiError> {
    ConfigWriteCoordinator::restore_native(
        &state.paths,
        &state.pool,
        &state.config_writes,
        &target_key,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn prepare_subscription_login(
    vendor: SubscriptionVendor,
) -> Result<Vec<serde_json::Value>, ApiError> {
    crate::core::subscription_login::prepare_subscription_login_core(vendor)
        .await
        .map_err(ApiError::from)
}
