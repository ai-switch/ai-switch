use super::CorePreparePorts;
use crate::models::settings::AppSettings;
use crate::paths::AppPaths;
use crate::services::route_proxy_service::RouteProxyRuntimeState;

pub fn prepare_core(
    paths: &AppPaths,
    settings: Option<&AppSettings>,
    route: &RouteProxyRuntimeState,
    ports: CorePreparePorts,
) {
    if let Some(settings) = settings {
        (ports.apply_proxy)(settings);
    }
    crate::services::pii_model::pii_model_runtime().configure(paths.clone());
    if let Some(settings) = settings {
        route.set_request_body_limit_mib(settings.route_proxy_request_body_limit_mib);
        (ports.apply_privacy)(route, settings);
    }
}
