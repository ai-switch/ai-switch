use super::*;
use crate::app_state::AppState;
use crate::services::core_runtime::{CorePhase, CoreStartPlan, NamedTask};
use std::sync::{Arc, Mutex};

async fn state() -> (tempfile::TempDir, AppState) {
    let temp = tempfile::tempdir().unwrap();
    let paths = crate::paths::AppPaths::from_data_dir(temp.path().join("data"));
    paths.ensure().await.unwrap();
    let pool = crate::database::create_memory_pool().await.unwrap();
    crate::database::run_migrations(&pool).await.unwrap();
    let state = AppState {
        provider_tasks: Default::default(),
        paths,
        pool,
        route_proxy: Default::default(),
        config_writes: Default::default(),
        deeplink_protocols: Default::default(),
        close_to_tray: Default::default(),
        saas: Default::default(),
        web_service: Default::default(),
        tailscale_funnel: Default::default(),
        terminals: Default::default(),
        terminal_hub: Default::default(),
        event_broadcaster: Default::default(),
    };
    (temp, state)
}

struct DropBeforePool {
    pool: sqlx::SqlitePool,
    events: Arc<Mutex<Vec<&'static str>>>,
}
impl Drop for DropBeforePool {
    fn drop(&mut self) {
        self.events.lock().unwrap().push(if self.pool.is_closed() {
            "late-drop"
        } else {
            "task-drop"
        });
    }
}

#[tokio::test]
async fn startup_failures_always_join_tasks_and_drain_before_pool_close() {
    for stage in ["settings", "config", "listener", "ready"] {
        let (_temp, state) = state().await;
        let core = new_core_owner();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (close, closed) = tokio::sync::oneshot::channel();
        let work = async {
            if stage != "settings" {
                let producer = DropBeforePool { pool: state.pool.clone(), events: events.clone() };
                let writer = DropBeforePool { pool: state.pool.clone(), events: events.clone() };
                core.lock()
                    .await
                    .start(
                        CoreStartPlan {
                            producers: vec![NamedTask {
                                name: "fixture",
                                future: Box::pin(async move {
                                    let _drop = producer;
                                    std::future::pending::<()>().await;
                                }),
                            }],
                            writer: Some(NamedTask {
                                name: "writer",
                                future: Box::pin(async move {
                                    let _drop = writer;
                                    let _ = closed.await;
                                }),
                            }),
                            close_log_input: Some(Box::new(move || {
                                let _ = close.send(());
                            })),
                        },
                        &tokio::runtime::Handle::current(),
                    )
                    .unwrap();
            }
            Err::<(), _>(stage.to_string())
        };
        assert_eq!(
            run_with_shutdown(&state, &core, work).await,
            Err(stage.to_string())
        );
        assert!(state.pool.is_closed(), "{stage}");
        assert_eq!(core.lock().await.phase(), CorePhase::Closed, "{stage}");
        let events = events.lock().unwrap();
        let expected: &[&str] = if stage == "settings" { &[] } else { &["task-drop", "task-drop"] };
        assert_eq!(events.as_slice(), expected, "{stage}: {events:?}");
    }
}

#[cfg(feature = "desktop")]
#[test]
fn tauri_setup_starts_and_stops_from_a_non_tokio_thread() {
    std::thread::spawn(|| {
        assert!(tokio::runtime::Handle::try_current().is_err());
        let (_temp, state) = tauri::async_runtime::block_on(state());
        let core = new_core_owner();
        setup_core_runtime(&state, &core).unwrap();
        tauri::async_runtime::block_on(async {
            assert_eq!(core.lock().await.phase(), CorePhase::Running);
            shutdown_runtime(&state, &core).await;
            assert_eq!(core.lock().await.phase(), CorePhase::Closed);
            assert!(state.pool.is_closed());
        });
    })
    .join()
    .unwrap();
}

#[tokio::test]
async fn cancelled_owner_lock_can_resume_the_same_shutdown() {
    use std::future::Future;
    use std::task::Poll;
    let core = new_core_owner();
    let (close, closed) = tokio::sync::oneshot::channel();
    let (finish, finished) = tokio::sync::oneshot::channel();
    core.lock()
        .await
        .start(
            CoreStartPlan {
                producers: vec![],
                writer: Some(NamedTask {
                    name: "writer",
                    future: Box::pin(async move {
                        let _ = closed.await;
                        let _ = finished.await;
                    }),
                }),
                close_log_input: Some(Box::new(move || {
                    let _ = close.send(());
                })),
            },
            &tokio::runtime::Handle::current(),
        )
        .unwrap();
    let mut first = Box::pin(async { core.lock().await.shutdown().await });
    std::future::poll_fn(|cx| {
        assert!(first.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(first);
    assert_ne!(core.lock().await.phase(), CorePhase::Closed);
    finish.send(()).unwrap();
    core.lock().await.shutdown().await.unwrap();
    assert_eq!(core.lock().await.phase(), CorePhase::Closed);
}
