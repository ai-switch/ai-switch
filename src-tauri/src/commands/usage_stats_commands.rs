use crate::app_state::AppState;
use crate::core::usage_history::{compact_usage_history_core, get_usage_history_storage_core};
use crate::core::usage_history::{clear_response_bodies_core, ResponseBodyCleanup};
use crate::core::usage_overview::{export_usage_csv_core, get_usage_overview_core};
use crate::core::usage_stats::{
    get_model_price_configs_core, get_session_usage_stats_core, reload_model_price_overrides_core,
    save_model_price_configs_core,
};
use crate::error::ApiError;
use crate::core::usage_history::UsageHistoryStorage;
use crate::services::model_pricing::ModelPriceConfig;
use crate::services::session_usage_service::SessionUsageStats;
use crate::services::usage_overview_service::{UsageCsv, UsageOverview};
use std::collections::HashMap;
use tauri::State;

/// Aggregate token usage and estimated cost from local Claude Code and Codex CLI
/// session transcripts.
///
/// `since` is an optional RFC 3339 timestamp; `None` reports the full history.
#[tauri::command]
pub async fn get_session_usage_stats(since: Option<String>) -> Result<SessionUsageStats, ApiError> {
    get_session_usage_stats_core(since)
        .await
        .map_err(ApiError::from)
}

/// Reload model price overrides from `~/.ai-switch/model-prices.json` and return
/// how many entries were loaded.
#[tauri::command]
pub async fn reload_model_price_overrides() -> Result<usize, ApiError> {
    reload_model_price_overrides_core()
        .await
        .map_err(ApiError::from)
}

/// Merge local CLI transcript usage with proxied requests into one deduplicated
/// list, with window-wide totals and per-dimension groups.
///
/// Spans every platform: the figures answer "my total spend", so a per-platform
/// view comes from the returned groups rather than from a filter.
// `rename_all` because `page_size` travels over the wire as-is: the web
// dispatcher reads that exact key, and the default camelCase rewrite would look
// for `pageSize`, quietly fall back to the default page size on the desktop, and
// leave the two transports disagreeing.
#[tauri::command(rename_all = "snake_case")]
pub async fn get_usage_overview(
    state: State<'_, AppState>,
    since: Option<String>,
    until: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    utc_offset_minutes: Option<i32>,
    include_session_only: Option<bool>,
    client_key: Option<String>,
    account_key: Option<String>,
) -> Result<UsageOverview, ApiError> {
    get_usage_overview_core(
        &state.pool,
        since,
        until,
        page,
        page_size,
        utc_offset_minutes,
        include_session_only.unwrap_or(true),
        client_key,
        account_key,
    )
    .await
    .map_err(ApiError::from)
}

/// Export every request in the chosen window, not just the current page.
/// Includes the caller's UTC offset for wire compatibility with the overview.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_usage_csv(
    state: State<'_, AppState>,
    since: Option<String>,
    until: Option<String>,
    utc_offset_minutes: Option<i32>,
) -> Result<UsageCsv, ApiError> {
    export_usage_csv_core(&state.pool, since, until, utc_offset_minutes)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn get_model_price_configs() -> Result<HashMap<String, ModelPriceConfig>, ApiError> {
    get_model_price_configs_core().await.map_err(ApiError::from)
}

#[tauri::command]
pub async fn save_model_price_configs(
    configs: HashMap<String, ModelPriceConfig>,
) -> Result<usize, ApiError> {
    save_model_price_configs_core(configs)
        .await
        .map_err(ApiError::from)
}

/// How much of the database file is unused space that a `VACUUM` could return.
#[tauri::command]
pub async fn get_usage_history_storage(
    state: State<'_, AppState>,
) -> Result<UsageHistoryStorage, ApiError> {
    get_usage_history_storage_core(&state.pool)
        .await
        .map_err(ApiError::from)
}

/// Rebuild the database file compactly and report the new state.
///
/// Reached only from the settings screen's explicit button: `VACUUM` rewrites
/// the whole file under an exclusive lock, which on a database of a few hundred
/// megabytes is a pause the user should choose rather than receive silently.
#[tauri::command]
pub async fn compact_usage_history(
    state: State<'_, AppState>,
) -> Result<UsageHistoryStorage, ApiError> {
    compact_usage_history_core(&state.pool)
        .await
        .map_err(ApiError::from)
}

/// Delete stored response previews older than `older_than_days`, keeping every
/// row and statistic. This is the lever that actually bounds the database file;
/// the space becomes reclaimable and is returned by a follow-up compaction.
#[tauri::command(rename_all = "snake_case")]
pub async fn clear_usage_response_bodies(
    state: State<'_, AppState>,
    older_than_days: i64,
) -> Result<ResponseBodyCleanup, ApiError> {
    clear_response_bodies_core(&state.pool, older_than_days)
        .await
        .map_err(ApiError::from)
}
