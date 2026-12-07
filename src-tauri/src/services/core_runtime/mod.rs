mod events;
mod lifecycle;
mod prepare;
mod tasks;

pub use events::bind_core_events;
pub use lifecycle::{CoreFuture, CorePhase, CoreRuntime, CoreStartPlan, LifecycleError, NamedTask};
pub use prepare::prepare_core;
pub use tasks::{common_producers, live_log_writer};

use crate::models::settings::AppSettings;
use crate::services::route_proxy_service::RouteProxyRuntimeState;

pub struct CorePreparePorts {
    pub apply_proxy: fn(&AppSettings),
    pub apply_privacy: fn(&RouteProxyRuntimeState, &AppSettings),
}

#[derive(Clone, Copy)]
pub struct EventBindings {
    pub active_attempts: bool,
    pub configure_download: Option<fn(&crate::paths::AppPaths, crate::web::event_bridge::EventEmitter)>,
}

#[cfg(test)]
mod tests;
