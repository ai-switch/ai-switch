//! Tauri/web commands for route plugin packs and the builtin catalog.

use crate::app_state::AppState;
use crate::error::ApiError;
use crate::services::builtin_plugins::{self, BuiltinPluginDescriptor};
use crate::services::plugin_service::{PluginDetail, PluginPreset, PluginService, PluginSummary};
use tauri::State;

#[tauri::command]
pub async fn list_plugin_packs(state: State<'_, AppState>) -> Result<Vec<PluginSummary>, ApiError> {
    PluginService::list(&state.paths).map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_plugin_pack_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<PluginDetail, ApiError> {
    PluginService::get_detail(&state.paths, &id).map_err(ApiError::from)
}

/// Desktop-only: a browser cannot name a folder on the user's machine.
#[tauri::command(rename_all = "snake_case")]
pub async fn install_plugin_pack_folder(
    state: State<'_, AppState>,
    folder: String,
) -> Result<PluginSummary, ApiError> {
    let summary = PluginService::install_folder(&state.paths, &folder).await?;
    state
        .provider_tasks
        .cancel_matching(|pack, _, _| pack == summary.id);
    Ok(summary)
}

#[tauri::command]
pub async fn install_plugin_pack_url(
    state: State<'_, AppState>,
    url: String,
    advisory_hash: Option<String>,
) -> Result<PluginSummary, ApiError> {
    let bytes = crate::services::plugin_service::download_pack_bytes(&url)
        .await
        .map_err(ApiError::from)?;
    PluginService::install_download(&state.paths, &bytes, advisory_hash.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn uninstall_plugin_pack(state: State<'_, AppState>, id: String) -> Result<(), ApiError> {
    PluginService::uninstall(&state.paths, &id).await?;
    state
        .provider_tasks
        .cancel_matching(|pack, _, _| pack == id);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_plugin_pack_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<(), ApiError> {
    PluginService::set_enabled(&state.paths, &id, enabled).await?;
    if !enabled {
        state
            .provider_tasks
            .cancel_matching(|pack, _, _| pack == id);
    }
    Ok(())
}

#[tauri::command]
pub async fn list_enabled_plugin_presets(
    state: State<'_, AppState>,
) -> Result<Vec<PluginPreset>, ApiError> {
    PluginService::list_enabled_presets(&state.paths).map_err(ApiError::from)
}

#[tauri::command]
pub async fn list_builtin_plugins() -> Result<Vec<BuiltinPluginDescriptor>, ApiError> {
    Ok(builtin_plugins::list())
}

#[tauri::command]
pub async fn plugin_account_usage(
    state: State<'_, AppState>,
) -> Result<Vec<crate::services::plugin_center::AccountUsage>, ApiError> {
    crate::services::plugin_center::usage(&state.pool)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn set_builtin_account_plugin(
    state: State<'_, AppState>,
    input: crate::services::plugin_center::BuiltinToggle,
) -> Result<crate::services::plugin_center::AccountUsage, ApiError> {
    crate::services::plugin_center::toggle(&state.pool, input)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn plugin_registry_read(
    repository: String,
) -> Result<crate::services::plugin_registry::RegistryIndex, ApiError> {
    crate::services::plugin_registry::read(&repository)
        .await
        .map_err(ApiError::from)
}

use crate::models::account_provider::ProviderCatalog;
use crate::services::{provider_account, provider_registry, provider_tasks};

#[tauri::command]
pub async fn account_provider_catalog(
    state: State<'_, AppState>,
) -> Result<ProviderCatalog, ApiError> {
    Ok(provider_account::account_catalog(&state.paths, &state.pool).await?)
}
#[tauri::command]
pub async fn account_provider_match(
    state: State<'_, AppState>,
    input: provider_registry::ProviderMatchInput,
) -> Result<provider_registry::ProviderMatch, ApiError> {
    let catalog = PluginService::provider_catalog(&state.paths).await?;
    Ok(provider_registry::match_provider(
        &catalog,
        &input.base_url,
        input.manual.as_deref(),
    ))
}
#[tauri::command]
pub async fn account_provider_preview(
    state: State<'_, AppState>,
    input: provider_account::ProviderDraftInput,
) -> Result<provider_account::ProviderPreview, ApiError> {
    Ok(provider_account::preview(&state.paths, &state.pool, &input).await?)
}
#[tauri::command]
pub async fn account_provider_apply(
    state: State<'_, AppState>,
    provider_draft: provider_account::ProviderDraft,
) -> Result<String, ApiError> {
    Ok(provider_account::apply(&state.paths, &state.pool, &provider_draft).await?)
}
#[tauri::command]
pub(crate) async fn account_provider_consent(
    state: State<'_, AppState>,
    credential_id: String,
    feature_id: String,
) -> Result<provider_tasks::FeatureConsent, ApiError> {
    Ok(
        provider_tasks::feature_consent(&state.paths, &state.pool, &credential_id, &feature_id)
            .await?,
    )
}
#[tauri::command]
pub async fn account_provider_grant(
    state: State<'_, AppState>,
    credential_id: String,
    feature_id: String,
    revision: String,
) -> Result<bool, ApiError> {
    provider_tasks::set_grant(
        &state.paths,
        &state.pool,
        &credential_id,
        &feature_id,
        Some(&revision),
    )
    .await?;
    Ok(true)
}
#[tauri::command]
pub async fn account_provider_revoke(
    state: State<'_, AppState>,
    credential_id: String,
    feature_id: String,
) -> Result<bool, ApiError> {
    provider_tasks::set_grant(&state.paths, &state.pool, &credential_id, &feature_id, None).await?;
    state
        .provider_tasks
        .cancel_matching(|_, id, name| id == credential_id && name == feature_id);
    Ok(true)
}
#[tauri::command]
pub(crate) async fn account_provider_run(
    state: State<'_, AppState>,
    input: provider_tasks::ProviderTaskInput,
) -> Result<provider_tasks::ProviderTaskResult, ApiError> {
    Ok(provider_tasks::run_account_provider_feature(
        &state.paths,
        &state.pool,
        &state.provider_tasks,
        input,
    )
    .await)
}
#[tauri::command]
pub async fn account_provider_cancel(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<bool, ApiError> {
    Ok(state.provider_tasks.cancel(&request_id))
}
