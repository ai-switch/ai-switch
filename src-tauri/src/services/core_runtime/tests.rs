use super::{CorePhase, CoreRuntime, CoreStartPlan, NamedTask};
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

fn plan(producers: Vec<NamedTask>) -> CoreStartPlan {
    CoreStartPlan { producers, writer: None, close_log_input: None }
}
fn task(name: &'static str, future: impl std::future::Future<Output=()> + Send + 'static) -> NamedTask {
    NamedTask { name, future: Box::pin(future) }
}
struct DropEvent(Arc<Mutex<Vec<&'static str>>>);
impl Drop for DropEvent { fn drop(&mut self) { self.0.lock().unwrap().push("producer-drop"); } }

#[tokio::test]
async fn duplicate_names_spawn_nothing() {
    let (sent, mut received) = oneshot::channel();
    let mut guard = CoreRuntime::new();
    let result = guard.start(plan(vec![task("duplicate",async move{let _=sent.send(());}),task("duplicate",async{})]), &Handle::current());
    assert!(result.is_err());
    assert_eq!(guard.phase(), CorePhase::New);
    assert!(received.try_recv().is_err());
    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn invalid_plan_closes_its_owned_log_input() {
    let closed=Arc::new(Mutex::new(false));let copy=closed.clone();
    let mut guard=CoreRuntime::new();
    let result=guard.start(CoreStartPlan{producers:vec![],writer:None,close_log_input:Some(Box::new(move||*copy.lock().unwrap()=true))},&Handle::current());
    assert!(result.is_err());assert!(*closed.lock().unwrap());assert_eq!(guard.phase(),CorePhase::New);
    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_drains_after_all_producers() {
    let events=Arc::new(Mutex::new(Vec::new()));
    let (started,ready)=oneshot::channel();let producer_events=events.clone();
    let (close,closed)=oneshot::channel();let close_events=events.clone();let writer_events=events.clone();
    let mut guard=CoreRuntime::new();
    guard.start(CoreStartPlan{
        producers:vec![task("producer",async move{let _drop=DropEvent(producer_events);let _=started.send(());std::future::pending::<()>().await;})],
        writer:Some(task("writer",async move{let _=closed.await;writer_events.lock().unwrap().push("writer-drained");})),
        close_log_input:Some(Box::new(move||{close_events.lock().unwrap().push("log-input-close");let _=close.send(());})),
    },&Handle::current()).unwrap();
    ready.await.unwrap();guard.shutdown().await.unwrap();
    assert_eq!(*events.lock().unwrap(),vec!["producer-drop","log-input-close","writer-drained"]);
    assert_eq!(guard.phase(),CorePhase::Closed);
    assert_eq!(guard.shutdown().await,Ok(()));
}

#[tokio::test]
async fn producer_can_log_before_writer_first_poll() {
    let (tx,mut rx)=tokio::sync::mpsc::unbounded_channel();let producer_tx=tx.clone();
    let (written,ready)=oneshot::channel();let data=Arc::new(Mutex::new(vec![]));let captured=data.clone();
    let mut guard=CoreRuntime::new();
    guard.start(CoreStartPlan{
        producers:vec![task("producer",async move{producer_tx.send("last line").unwrap();let _=written.send(());})],
        writer:Some(task("writer",async move{while let Some(value)=rx.recv().await{captured.lock().unwrap().push(value);}})),
        close_log_input:Some(Box::new(move||drop(tx))),
    },&Handle::current()).unwrap();ready.await.unwrap();guard.shutdown().await.unwrap();
    assert_eq!(*data.lock().unwrap(),vec!["last line"]);
}

#[tokio::test]
async fn shutdown_resumes_after_caller_cancellation() {
    let (close,closed)=oneshot::channel();let (finish,finished)=oneshot::channel();let (entered,waiting)=oneshot::channel();
    let mut guard=CoreRuntime::new();
    guard.start(CoreStartPlan{producers:vec![],writer:Some(task("writer",async move{let _=closed.await;let _=entered.send(());let _=finished.await;})),close_log_input:Some(Box::new(move||{let _=close.send(());}))},&Handle::current()).unwrap();
    let mut first=Box::pin(guard.shutdown());
    tokio::select!{ result=&mut first=>panic!("must wait for writer: {result:?}"), _=waiting=>{} }
    drop(first);
    assert_ne!(guard.phase(),CorePhase::Closed);
    finish.send(()).unwrap();guard.shutdown().await.unwrap();
    assert_eq!(guard.phase(),CorePhase::Closed);
}

#[tokio::test]
async fn panic_still_joins_other_tasks_and_drains() {
    let events=Arc::new(Mutex::new(vec![]));let copy=events.clone();let (ready,started)=oneshot::channel();
    let (close,closed)=oneshot::channel();let log=events.clone();
    let mut guard=CoreRuntime::new();
    guard.start(CoreStartPlan{producers:vec![task("bad",async {panic!("expected producer panic")}),task("other",async move{let _drop=DropEvent(copy);let _=ready.send(());std::future::pending::<()>().await;})],writer:Some(task("writer",async move{let _=closed.await;log.lock().unwrap().push("writer-drained");})),close_log_input:Some(Box::new(move||{let _=close.send(());}))},&Handle::current()).unwrap();
    started.await.unwrap();tokio::task::yield_now().await;
    let error=guard.shutdown().await.unwrap_err();
    assert_eq!(error.task.as_deref(),Some("bad"));
    assert_eq!(*events.lock().unwrap(),vec!["producer-drop","writer-drained"]);
    assert_eq!(guard.phase(),CorePhase::Closed);assert_eq!(guard.shutdown().await,Err(error));
}

#[tokio::test]
async fn repeated_start_rejected_and_new_shutdown_is_idempotent() {
    let mut guard=CoreRuntime::new();guard.start(plan(vec![]),&Handle::current()).unwrap();
    assert!(guard.start(plan(vec![]),&Handle::current()).is_err());guard.shutdown().await.unwrap();
    assert!(guard.start(plan(vec![]),&Handle::current()).is_err());
    let mut fresh=CoreRuntime::new();fresh.shutdown().await.unwrap();assert_eq!(fresh.shutdown().await,Ok(()));
}

use super::{bind_core_events, common_producers, live_log_writer, prepare_core, CorePreparePorts, EventBindings};
use crate::models::settings::AppSettings;
use crate::paths::AppPaths;
use crate::services::route_proxy_service::RouteProxyRuntimeState;
use crate::web::event_bridge::{EventEmitter, WebEventBroadcaster};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

static PREPARE_EVENTS: AtomicU8 = AtomicU8::new(0);
fn spy_proxy(_settings: &AppSettings) { PREPARE_EVENTS.fetch_add(1, Ordering::SeqCst); }
fn spy_privacy(_route: &RouteProxyRuntimeState, _settings: &AppSettings) { PREPARE_EVENTS.fetch_add(1, Ordering::SeqCst); }

#[test]
fn prepare_calls_proxy_then_privacy_and_configures_paths() {
    PREPARE_EVENTS.store(0, Ordering::SeqCst);
    let paths = AppPaths::from_data_dir(PathBuf::from("/tmp/b2-test"));
    let route = RouteProxyRuntimeState::default();
    let settings = AppSettings::defaults_for_data_dir(paths.data_dir.display().to_string());
    prepare_core(&paths, Some(&settings), &route, CorePreparePorts { apply_proxy: spy_proxy, apply_privacy: spy_privacy });
    assert_eq!(PREPARE_EVENTS.load(Ordering::SeqCst), 2);
}

#[test]
fn event_bindings_always_attach_activity_and_live_log_and_optional_active_attempts() {
    let paths = AppPaths::from_data_dir(PathBuf::from("/tmp/b2-events"));
    let route = RouteProxyRuntimeState::default();
    let emitter = EventEmitter::Web(Arc::new(WebEventBroadcaster::new()));
    bind_core_events(&paths, &route, emitter.clone(), EventBindings { active_attempts: false, configure_download: None });
    bind_core_events(&paths, &route, emitter, EventBindings { active_attempts: true, configure_download: None });
}

#[tokio::test]
async fn common_producers_have_stable_names_and_are_not_spawned() {
    let pool = sqlx::SqlitePool::connect_lazy("sqlite::memory:").unwrap();
    let route = RouteProxyRuntimeState::default();
    let producers = common_producers(pool, &route);
    assert_eq!(producers.iter().map(|task| task.name).collect::<Vec<_>>(), vec!["recovery", "response-id-backfill"]);
}

#[test]
fn live_log_writer_is_pair_and_second_writer_is_rejected() {
    let route = RouteProxyRuntimeState::default();
    let dir = PathBuf::from("/tmp/b2-log");
    let (writer, close) = live_log_writer(&route, dir.clone());
    assert!(writer.is_some());
    assert!(close.is_some());
    let (second, second_close) = live_log_writer(&route, dir);
    assert!(second.is_none());
    assert!(second_close.is_none());
    if let Some(close) = close { close(); }
}

#[tokio::test]
async fn shutdown_persists_the_producers_final_live_log_entry_in_order() {
    use crate::services::route_proxy_live_log::{RouteProxyLiveLogEntry, LIVE_LOG_FILE_NAME};
    use serde_json::{json, Value};

    fn entry(id: String) -> RouteProxyLiveLogEntry {
        serde_json::from_value(json!({
            "id": id,
            "platform": "codex",
            "credential_id": "credential-1",
            "credential_name": "test credential",
            "attempt": 1,
            "path": "/responses",
            "success": true,
            "duration_ms": 1,
            "truncated": false,
            "created_at": "2026-12-06T00:00:00Z"
        }))
        .expect("valid live log entry")
    }

    let directory = tempfile::tempdir().expect("temporary log directory");
    let route = crate::services::route_proxy_service::RouteProxyRuntimeState::default();
    let (writer, close_log_input) = super::live_log_writer(&route, directory.path().to_path_buf());
    let writer = writer.expect("live log writer");
    let producer_route = route.clone();
    let (written, all_written) = oneshot::channel();
    let producer = task("live-log-producer", async move {
        for index in 0..8 {
            producer_route.live_log().record(entry(format!("entry-{index}")));
        }
        let _ = written.send(());
        std::future::pending::<()>().await;
    });

    let mut core = CoreRuntime::new();
    core.start(
        CoreStartPlan {
            producers: vec![producer],
            writer: Some(writer),
            close_log_input,
        },
        &Handle::current(),
    )
    .expect("start producers and log writer");
    all_written.await.expect("producer recorded its final entry");
    core.shutdown().await.expect("drain core runtime");

    let contents = std::fs::read_to_string(directory.path().join(LIVE_LOG_FILE_NAME))
        .expect("read drained live log");
    let ids = contents
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).expect("valid JSONL entry");
            value["id"].as_str().expect("entry id").to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, (0..8).map(|index| format!("entry-{index}")).collect::<Vec<_>>());
}
