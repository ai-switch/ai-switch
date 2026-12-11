use super::{diagnostics::FrontendDiagnostic, host::UiCoordinator};
use std::sync::Arc;
use tauri::{State, WebviewWindow};

#[tauri::command]
pub(crate) async fn desktop_frontend_ready(
    window: WebviewWindow,
    generation: u32,
    document_id: String,
    ui: State<'_, Arc<UiCoordinator>>,
) -> Result<(), String> {
    if window.label() != "main" || !super::host::is_local_ui_origin(
        &window.url().map_err(|_| "ui.invalid_origin")?.to_string(), cfg!(debug_assertions)
    ) || document_id.len() > 64 || uuid::Uuid::parse_str(&document_id).is_err() {
        return Err("ui.invalid_ready".into());
    }
    ui.frontend_ready(generation, document_id).map_err(|_| "ui.stale_ready".into())
}

#[tauri::command]
pub(crate) fn desktop_ui_diagnostic(
    window: WebviewWindow,
    generation: u32,
    kind: FrontendDiagnostic,
    ui: State<'_, Arc<UiCoordinator>>,
) -> Result<(), String> {
    if window.label() != "main" || !super::host::is_local_ui_origin(
        &window.url().map_err(|_| "ui.invalid_origin")?.to_string(), cfg!(debug_assertions)
    ) {
        return Err("ui.invalid_origin".into());
    }
    ui.record_frontend(generation, kind);
    Ok(())
}
