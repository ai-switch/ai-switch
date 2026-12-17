use crate::models::settings::AppSettings;
use crate::services::core_runtime::{CorePreparePorts, EventBindings};
use crate::services::route_proxy_service::RouteProxyRuntimeState;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostProfile {
    Desktop,
    Server,
}
fn apply_desktop_proxy(settings: &AppSettings) {
    crate::services::proxy_service::apply_startup(settings);
}
fn apply_server_proxy(_settings: &AppSettings) {}
fn apply_privacy(route: &RouteProxyRuntimeState, settings: &AppSettings) {
    route.set_privacy_settings(settings);
}
pub fn prepare_ports(profile: HostProfile) -> CorePreparePorts {
    CorePreparePorts {
        apply_proxy: match profile {
            HostProfile::Desktop => apply_desktop_proxy,
            HostProfile::Server => apply_server_proxy,
        },
        apply_privacy,
    }
}
pub fn event_bindings(profile: HostProfile) -> EventBindings {
    EventBindings {
        active_attempts: matches!(profile, HostProfile::Desktop),
        configure_download: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_has_no_optional_bindings() {
        let b = event_bindings(HostProfile::Server);
        assert!(!b.active_attempts);
        assert!(b.configure_download.is_none());
    }
    #[test]
    fn desktop_binds_active_attempts() {
        assert!(event_bindings(HostProfile::Desktop).active_attempts);
    }
}

#[cfg(test)]
#[path = "core_runtime_host_tests.rs"]
mod lifecycle_tests;

// The host retains the owner even when a waiting shutdown future is cancelled.
pub(crate) type CoreRuntimeOwner =
    std::sync::Arc<tokio::sync::Mutex<crate::services::core_runtime::CoreRuntime>>;

pub(crate) fn new_core_owner() -> CoreRuntimeOwner {
    std::sync::Arc::new(tokio::sync::Mutex::new(
        crate::services::core_runtime::CoreRuntime::new(),
    ))
}

pub(crate) async fn start_runtime(
    state: &crate::app_state::AppState,
    owner: &CoreRuntimeOwner,
) -> Result<(), String> {
    use crate::services::core_runtime::{
        common_producers, live_log_writer, CoreStartPlan, NamedTask,
    };
    let mut producers = common_producers(state.pool.clone(), &state.route_proxy);
    let video_state = state.clone();
    producers.push(NamedTask {
        name: "video-generation",
        future: Box::pin(async move {
            crate::videogen::VideoGenerationService::run_loop(video_state).await;
        }),
    });
    let (writer, close_log_input) =
        live_log_writer(&state.route_proxy, state.paths.logs_dir.clone());
    owner
        .lock()
        .await
        .start(
            CoreStartPlan {
                producers,
                writer,
                close_log_input,
            },
            &tokio::runtime::Handle::current(),
        )
        .map_err(|error| error.message)
}

#[cfg(feature = "desktop")]
pub(crate) fn setup_core_runtime(
    state: &crate::app_state::AppState,
    owner: &CoreRuntimeOwner,
) -> Result<(), String> {
    // Tauri setup is called by the UI thread, outside a Tokio context.
    tauri::async_runtime::block_on(start_runtime(state, owner))
}

pub(crate) async fn shutdown_runtime(state: &crate::app_state::AppState, owner: &CoreRuntimeOwner) {
    state.provider_tasks.shutdown();
    // Serialize the entire host teardown, not just the final guard wait.
    let mut core = owner.lock().await;
    if let Err(error) = crate::services::web_service::WebService::shutdown_for_exit(state).await {
        eprintln!("Web shutdown: {error}");
    }
    if let Err(error) =
        crate::services::route_proxy_service::RouteProxyService::stop(&state.route_proxy).await
    {
        eprintln!("Proxy shutdown: {error}");
    }
    crate::services::codex_oauth::shared_runtime()
        .shutdown()
        .await;
    let _ = core.join_producers().await;
    if let Err(error) = crate::services::pii_model::pii_model_runtime()
        .shutdown_and_wait()
        .await
    {
        eprintln!("{error}");
    }
    if let Err(error) = core.shutdown().await {
        eprintln!("Core runtime shutdown: {}", error.message);
    }
    if state.saas.logs.shutdown().await.is_err() {
        eprintln!("SaaS log queue could not drain before exit");
    }
    state.terminals.kill_all();
    state.pool.close().await;
}

pub(crate) async fn run_with_shutdown<T>(
    state: &crate::app_state::AppState,
    owner: &CoreRuntimeOwner,
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let result = work.await;
    shutdown_runtime(state, owner).await;
    result
}
