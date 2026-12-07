use super::EventBindings;
use crate::paths::AppPaths;
use crate::services::route_proxy_service::RouteProxyRuntimeState;
use crate::web::event_bridge::EventEmitter;

pub fn bind_core_events(
    paths: &AppPaths,
    route: &RouteProxyRuntimeState,
    emitter: EventEmitter,
    bindings: EventBindings,
) {
    route.activity().set_emitter(emitter.clone());
    route.live_log().set_emitter(emitter.clone());
    if bindings.active_attempts {
        route.active_attempts().set_emitter(emitter.clone());
    }
    if let Some(configure_download) = bindings.configure_download {
        configure_download(paths, emitter);
    }
}
