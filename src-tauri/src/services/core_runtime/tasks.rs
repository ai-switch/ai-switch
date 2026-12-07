use super::{CoreFuture, NamedTask};
use crate::services::route_proxy_service::RouteProxyRuntimeState;
use sqlx::SqlitePool;
use std::path::PathBuf;

pub fn common_producers(pool: SqlitePool, route: &RouteProxyRuntimeState) -> Vec<NamedTask> {
    let recovery_pool = pool.clone();
    let recovery_activity = route.activity();
    let backfill_pool = pool;
    vec![
        NamedTask {
            name: "recovery",
            future: Box::pin(async move {
                crate::services::route_recovery_service::RouteRecoveryService::run_loop(
                    recovery_pool,
                    recovery_activity,
                )
                .await;
            }) as CoreFuture,
        },
        NamedTask {
            name: "response-id-backfill",
            future: Box::pin(async move {
                crate::services::usage_response_id_backfill_service::backfill_upstream_response_ids_after_startup(backfill_pool).await;
            }) as CoreFuture,
        },
    ]
}

pub fn live_log_writer(
    route: &RouteProxyRuntimeState,
    logs_dir: PathBuf,
) -> (Option<NamedTask>, Option<Box<dyn FnOnce() + Send + 'static>>) {
    let live_log = route.live_log();
    let Some(writer) = live_log.persist_to(logs_dir) else {
        return (None, None);
    };
    let close_log_input = {
        let live_log = live_log.clone();
        Box::new(move || live_log.stop_persisting()) as Box<dyn FnOnce() + Send + 'static>
    };
    let task = NamedTask {
        name: "live-log-writer",
        future: Box::pin(writer.run()) as CoreFuture,
    };
    (Some(task), Some(close_log_input))
}
