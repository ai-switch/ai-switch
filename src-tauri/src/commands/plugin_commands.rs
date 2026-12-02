//! Tauri/web commands for route plugin packs and the builtin catalog.

use crate::app_state::AppState;
use crate::error::ApiError;
use crate::services::builtin_plugins::{self, BuiltinPluginDescriptor};
use crate::services::plugin_service::{
    PluginDetail, PluginPreset, PluginService, PluginSummary,
};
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
    PluginService::install_folder(&state.paths, &folder).map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_plugin_pack_url(
    state: State<'_, AppState>,
    url: String,
    advisory_hash: Option<String>,
) -> Result<PluginSummary, ApiError> {
    let bytes = crate::services::plugin_service::download_pack_bytes(&url)
        .await
        .map_err(ApiError::from)?;
    let temp = tempfile::NamedTempFile::new().map_err(|error| ApiError::from(
        crate::error::AppError::Filesystem {
            code: "filesystem.plugin_pack_download",
            message: error.to_string(),
            details: None,
            recoverable: true,
        },
    ))?;
    std::fs::write(temp.path(), &bytes).map_err(|error| ApiError::from(
        crate::error::AppError::Filesystem {
            code: "filesystem.plugin_pack_download",
            message: error.to_string(),
            details: None,
            recoverable: true,
        },
    ))?;
    PluginService::install_zip(&state.paths, temp.path(), advisory_hash.as_deref())
        .map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn uninstall_plugin_pack(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), ApiError> {
    PluginService::uninstall(&state.paths, &id).map_err(ApiError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_plugin_pack_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<(), ApiError> {
    PluginService::set_enabled(&state.paths, &id, enabled).map_err(ApiError::from)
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
