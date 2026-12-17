//! Bounded, account-scoped V2 effects. JS runs for a single step at a time;
//! only the host retains the binding between the step and its response.
mod scope;
mod transport;

use super::provider_runtime::{
    failure, ProviderEvent, ProviderOutput, ProviderRuntime, StepResult,
};
use crate::error::AppError;
pub(crate) use scope::{feature_consent, set_grant, FeatureConsent, TaskScope};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
use transport::{DirectHttps, HostRequest, Transport};

const TASK_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_LIMIT: usize = 3;
const PACK_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderTaskInput {
    pub credential_id: String,
    pub feature_id: String,
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProviderTaskResult {
    pub request_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct TaskDiagnostic {
    checked_at: String,
    status: String,
    error_code: Option<String>,
}

struct Active {
    pack: String,
    account: String,
    feature: String,
    cancel: Option<oneshot::Sender<()>>,
}
#[derive(Default)]
struct Registry {
    stopped: bool,
    active: HashMap<String, Active>,
}

pub struct ProviderTasks {
    transport: Arc<dyn Transport>,
    registry: Mutex<Registry>,
    timeout: Duration,
}
impl Default for ProviderTasks {
    fn default() -> Self {
        Self::new(Arc::new(DirectHttps))
    }
}

/// Dropping the caller future must free the slot too (command cancellation,
/// runtime shutdown, task abort). Never retain the mutex during the work.
struct Reservation<'a> {
    owner: &'a ProviderTasks,
    id: &'a str,
}
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.owner
            .registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .remove(self.id);
    }
}
fn cancelled() -> AppError {
    failure("provider.cancelled", "供应商任务已取消。")
}

pub(crate) fn classify_error(kind: &str, error: &AppError) -> &'static str {
    match error.code() {
        "provider.cancelled" => "cancelled",
        "provider.stale" | "provider.reading_stale" | "provider.preview_stale" => "stale",
        "provider.timeout" | "provider.network" if kind == "action" => "unknown",
        _ => "failed",
    }
}

fn task_error(input: &ProviderTaskInput, kind: &str, error: AppError) -> ProviderTaskResult {
    ProviderTaskResult {
        request_id: input.request_id.clone(),
        status: classify_error(kind, &error).to_string(),
        result: None,
        error_code: Some(error.code().to_owned()),
    }
}

pub(crate) async fn run_account_provider_feature(
    paths: &crate::paths::AppPaths,
    pool: &sqlx::SqlitePool,
    tasks: &ProviderTasks,
    input: ProviderTaskInput,
) -> ProviderTaskResult {
    let scope = match TaskScope::load(
        paths,
        pool,
        &input.credential_id,
        &input.feature_id,
        &input.request_id,
    )
    .await
    {
        Ok(scope) => scope,
        Err(error) => return task_error(&input, "action", error),
    };
    let kind = scope.feature().kind.as_str();
    let (_reservation, cancel) = match tasks.reserve(&scope) {
        Ok(slot) => slot,
        Err(err) => return task_error(&input, kind, err),
    };
    if kind == "action" {
        match scope.claim_action().await {
            Ok(Some(saved)) => return saved,
            Ok(None) => {}
            Err(err) => return task_error(&input, kind, err),
        }
    }
    let perform = async {
        let original = if kind == "balance" {
            Some(crate::database::repositories::route_credential_repository::RouteCredentialRepository::get(pool,&input.credential_id).await?)
        } else {
            None
        };
        let output = tasks.run_reserved(&scope, cancel).await?;
        if let (Some(row), ProviderOutput::Balance(snapshot)) = (&original, &output) {
            scope
                .commit_reading_if_current(row, serde_json::to_value(snapshot)?)
                .await?;
        }
        Ok::<_, AppError>(output)
    };
    let fail = |error: AppError| {
        let mut result = task_error(&input, kind, error);
        if kind == "action" && scope.sent.load(std::sync::atomic::Ordering::Acquire) {
            // Cancellation or invalid/late responses cannot undo a POST.
            result.status = "unknown".into();
        }
        result
    };
    let result = match perform.await {
        Ok(output) => ProviderTaskResult {
            request_id: input.request_id.clone(),
            status: "completed".into(),
            result: serde_json::to_value(output).ok(),
            error_code: None,
        },
        Err(error) => fail(error),
    };
    match scope.finish(&result).await {
        Ok(()) => result,
        Err(error) => fail(error),
    }
}

impl ProviderTasks {
    fn new(transport: Arc<dyn Transport>) -> Self {
        Self {
            transport,
            registry: Mutex::default(),
            timeout: TASK_TIMEOUT,
        }
    }
    fn reserve<'a>(
        &'a self,
        scope: &'a TaskScope,
    ) -> Result<(Reservation<'a>, oneshot::Receiver<()>), AppError> {
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        if registry.stopped {
            return Err(cancelled());
        }
        let active = &mut registry.active;
        if active.contains_key(&scope.request_id)
            || active
                .values()
                .any(|t| t.account == scope.account && t.feature == scope.feature().id)
            || active.values().filter(|t| t.pack == scope.pack()).count() >= PACK_CONCURRENCY
        {
            return Err(failure(
                "provider.busy",
                "此功能已有任务在执行，或插件并发已满。",
            ));
        }
        let (cancel, rx) = oneshot::channel();
        active.insert(
            scope.request_id.clone(),
            Active {
                pack: scope.pack().to_owned(),
                account: scope.account.clone(),
                feature: scope.feature().id.clone(),
                cancel: Some(cancel),
            },
        );
        Ok((
            Reservation {
                owner: self,
                id: &scope.request_id,
            },
            rx,
        ))
    }
    pub(crate) fn cancel(&self, request_id: &str) -> bool {
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        registry
            .active
            .get_mut(request_id)
            .and_then(|t| t.cancel.take())
            .is_some_and(|tx| tx.send(()).is_ok())
    }
    pub(crate) fn cancel_matching(&self, matches: impl Fn(&str, &str, &str) -> bool) {
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        for active in registry.active.values_mut() {
            if matches(&active.pack, &active.account, &active.feature) {
                if let Some(tx) = active.cancel.take() {
                    let _ = tx.send(());
                }
            }
        }
    }
    pub(crate) fn shutdown(&self) {
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        registry.stopped = true;
        for task in registry.active.values_mut() {
            if let Some(cancel) = task.cancel.take() {
                let _ = cancel.send(());
            }
        }
    }
    pub(crate) async fn run(&self, scope: TaskScope) -> Result<ProviderOutput, AppError> {
        self.run_scoped(&scope).await
    }

    pub(crate) async fn run_scoped(&self, scope: &TaskScope) -> Result<ProviderOutput, AppError> {
        let (_slot, cancel) = self.reserve(scope)?;
        self.run_reserved(scope, cancel).await
    }
    async fn run_reserved(
        &self,
        scope: &TaskScope,
        cancel: oneshot::Receiver<()>,
    ) -> Result<ProviderOutput, AppError> {
        tokio::select! {
            biased;
            _ = cancel => Err(cancelled()),
            _ = tokio::time::sleep(self.timeout) => Err(failure("provider.timeout", "供应商任务已超时。")),
            result = self.execute(scope) => result,
        }
    }
    async fn execute(&self, scope: &TaskScope) -> Result<ProviderOutput, AppError> {
        let feature = scope.feature();
        // Never repeat a write within an invocation. This worker does not
        // schedule actions or retry an outcome it cannot confirm.
        let limit = if feature.kind == "action" {
            1
        } else {
            REQUEST_LIMIT
        };
        let mut event = ProviderEvent::Start {
            settings: scope.settings(),
        };
        let mut origin = None;
        for round in 0..=limit {
            scope.check().await?;
            let script = scope.script();
            let handler = feature
                .handler
                .clone()
                .ok_or_else(|| failure("provider.unavailable", "功能缺少脚本入口。"))?;
            let step = tokio::task::spawn_blocking(move || {
                ProviderRuntime::new(&script, &handler).step(&event)
            })
            .await
            .map_err(|_| failure("provider.script_failed", "供应商脚本运行失败。"))??;
            scope.check().await?;
            match step {
                StepResult::Request {
                    template_id,
                    params,
                } => {
                    if round == limit {
                        return Err(failure(
                            "provider.request_limit",
                            "供应商任务请求次数已达上限。",
                        ));
                    }
                    let (request, template) = HostRequest::build(scope, &template_id, params)?;
                    if feature.kind == "action" {
                        scope.sent.store(true, std::sync::atomic::Ordering::Release);
                    }
                    let response = self.transport.send(request).await?;
                    let data =
                        transport::project(&response, &template.response_fields, scope.api_key())?;
                    origin = Some(template.origin.as_str());
                    event = ProviderEvent::Response {
                        template_id,
                        data,
                        settings: scope.settings(),
                    };
                }
                StepResult::Done { value } => {
                    let source = origin.ok_or_else(|| {
                        failure("provider.output_invalid", "供应商未执行已授权的请求。")
                    })?;
                    return ProviderOutput::parse(&feature.kind, value, scope.driver(), source);
                }
                // Never forward arbitrary script strings, response text or stacks.
                StepResult::Error { code } if code == "no_data" => {
                    return Err(failure("provider.no_data", "供应商未返回可用数据。"))
                }
                StepResult::Error { .. } => {
                    return Err(failure("provider.callback_error", "供应商未能完成此功能。"))
                }
            }
        }
        unreachable!("a final step may not request another round")
    }
}

#[cfg(test)]
mod tests {
    use super::transport::{project, validate_peer, validate_response};
    use super::*;
    use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
    use crate::paths::AppPaths;
    use crate::services::plugin_service::PluginService;
    use crate::services::route_credential_service::RouteCredentialService;
    use serde_json::{json, Value};
    use sqlx::SqlitePool;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Notify;

    #[test]
    fn provider_task_classification_is_safe_and_non_retrying() {
        let timeout = failure("provider.timeout", "secret response text");
        assert_eq!(classify_error("action", &timeout), "unknown");
        assert_eq!(classify_error("balance", &timeout), "failed");
        let stale = failure("provider.stale", "account secret");
        assert_eq!(classify_error("action", &stale), "stale");
        let cancelled = failure("provider.cancelled", "anything");
        assert_eq!(classify_error("action", &cancelled), "cancelled");
    }

    const SCRIPT: &str = r#"
        function providerStep(event,ctx) {
          globalThis.counter = (globalThis.counter || 0) + 1;
          if (JSON.stringify([event,ctx]).includes('fixture-secret') || ctx.handler !== 'query') throw Error('should never see this');
          if (event.type==='start') return {type:'request',template_id:'read',params:{currency:'USD'}};
          if (event.data.token || event.data.data.private || event.status || event.headers) throw Error('unfiltered');
          return {type:'done',value:{remaining:event.data.data.amount * counter, unit:'USD'}};
        }"#;
    fn manifest(id: &str) -> Value {
        json!({"schema_version":2,"id":id,"version":"1","name":"Test","description":"test","author":"local","license":"MIT",
            "contributes":{"provider_script":{"file":"provider.js","api_version":1},"providers":[{"id":"main","label":"Relay","template_version":1,
                "hosts":[{"hostname":"api.example.test"}],"features":[{"id":"wallet","kind":"balance","drivers":["self","new_api"],"recommended":"self","handler":"query","setting_choices":{"region":["eu","us"]},
                "requests":[{"id":"read","method":"GET","auth":"api_key","origin":"https://api.example.test","path":"/balance","params":{"currency":["USD","CNY"]},"response_fields":["data.amount"]}]}]}]}})
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        paths: AppPaths,
        pool: SqlitePool,
        pack: String,
    }
    impl Fixture {
        async fn new(js: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let paths = AppPaths::from_data_dir(dir.path().to_owned());
            paths.ensure().await.unwrap();
            let pack = format!("p-{}", uuid::Uuid::new_v4());
            let pool = crate::database::create_memory_pool().await.unwrap();
            crate::database::run_migrations(&pool).await.unwrap();
            let source = paths.data_dir.join("fixture");
            std::fs::create_dir(&source).unwrap();
            std::fs::write(source.join("plugin.json"), manifest(&pack).to_string()).unwrap();
            std::fs::write(source.join("provider.js"), js).unwrap();
            assert!(
                !PluginService::install_folder(&paths, source.to_str().unwrap())
                    .await
                    .unwrap()
                    .enabled
            );
            PluginService::set_enabled(&paths, &pack, true)
                .await
                .unwrap();
            Self {
                _dir: dir,
                paths,
                pool,
                pack,
            }
        }
        async fn account(&self, name: &str) -> String {
            let owner = format!("{}:main", self.pack);
            let catalog = PluginService::provider_catalog(&self.paths).await.unwrap();
            let input=serde_json::from_value(json!({"platform":"codex","display_name":name,"api_key":"fixture-secret","base_url":"https://api.example.test/v1","interface_format":"openai","model_mappings_json":"[]","provider":owner})).unwrap();
            let row =
                RouteCredentialService::create_api_with_catalog(&self.pool, input, &catalog, None)
                    .await
                    .unwrap();
            let mut cfg: Value = serde_json::from_str(&row.config_json).unwrap();
            cfg["relay_balance"] = json!({"driver_id":format!("{owner}:wallet"),"settings":{}});
            RouteCredentialRepository::update_secret_and_config(
                &self.pool,
                &row.id,
                &row.secret_payload_json,
                &cfg.to_string(),
            )
            .await
            .unwrap();
            row.id
        }
        async fn grant(&self, id: &str) {
            let consent = feature_consent(&self.paths, &self.pool, id, "wallet")
                .await
                .unwrap();
            assert_eq!(consent.origins, ["https://api.example.test"]);
            set_grant(
                &self.paths,
                &self.pool,
                id,
                "wallet",
                Some(&consent.revision),
            )
            .await
            .unwrap();
        }
        async fn scope(&self, id: &str, request: &str) -> Result<TaskScope, AppError> {
            TaskScope::load(&self.paths, &self.pool, id, "wallet", request).await
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: AtomicUsize,
        entered: Notify,
        release: Notify,
        block: bool,
    }
    #[async_trait::async_trait]
    impl Transport for Fake {
        async fn send(&self, request: HostRequest<'_>) -> Result<Value, AppError> {
            assert_eq!(
                request.url.as_str(),
                "https://api.example.test/balance?currency=USD"
            );
            assert_eq!(request.bearer.as_deref(), Some("fixture-secret"));
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.entered.notify_one();
            if self.block {
                self.release.notified().await;
            }
            Ok(json!({"data":{"amount":1,"private":"fixture-secret"},"token":"fixture-secret"}))
        }
    }

    #[tokio::test]
    async fn provider_reading_refresh_dispatches_the_selected_driver_and_persists_zero() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let script = SCRIPT.replace("event.data.data.amount * counter", "0");
        let f = Fixture::new(&script).await;
        let account = f.account("A").await;
        f.grant(&account).await;
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        let outcome = crate::services::route_relay_balance_service::RouteRelayBalanceService::refresh_one_with_catalog_and_tasks(
            &f.pool, account, &catalog, &f.paths, &tasks,
        ).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
        assert_eq!(outcome.source, format!("{}:main:wallet", f.pack));
        let config: Value = serde_json::from_str(&outcome.credential.config_json).unwrap();
        assert_eq!(
            config["relay_balance_snapshot"]["driver_id"],
            format!("{}:main:wallet", f.pack)
        );
        assert_eq!(
            config["relay_balance_snapshot"]["remaining"].as_f64(),
            Some(0.0)
        );
        assert_eq!(config["relay_balance_snapshot"]["unit"], "USD");
        assert_eq!(
            config["relay_balance_snapshot"]["source_url"],
            "https://api.example.test"
        );
        assert!(config["relay_balance_snapshot"]["checked_at"]
            .as_str()
            .is_some());
        assert_eq!(config["quota_remaining"], Value::Null);
    }

    #[tokio::test]
    async fn provider_reading_passes_saved_account_settings_to_the_callback() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let script = SCRIPT
            .replace(
                "ctx.handler !== 'query'",
                "ctx.handler !== 'query' || event.settings.region !== 'eu'",
            )
            .replace(
                "event.data.data.amount * counter",
                "event.settings.region === 'eu' ? 4.25 : 99",
            );
        let f = Fixture::new(&script).await;
        let account = f.account("A").await;
        let row = RouteCredentialRepository::get(&f.pool, &account)
            .await
            .unwrap();
        let mut config: Value = serde_json::from_str(&row.config_json).unwrap();
        config["relay_balance"]["settings"] = json!({"region":"eu"});
        RouteCredentialRepository::update_secret_and_config(
            &f.pool,
            &row.id,
            &row.secret_payload_json,
            &config.to_string(),
        )
        .await
        .unwrap();
        f.grant(&account).await;
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        let tasks = ProviderTasks::new(Arc::new(Fake::default()));
        let outcome = crate::services::route_relay_balance_service::RouteRelayBalanceService::refresh_one_with_catalog_and_tasks(
            &f.pool, account, &catalog, &f.paths, &tasks,
        ).await.unwrap();
        let stored: Value = serde_json::from_str(&outcome.credential.config_json).unwrap();
        assert_eq!(
            stored["relay_balance_snapshot"]["remaining"].as_f64(),
            Some(4.25)
        );
    }

    #[tokio::test]
    async fn provider_reading_refresh_requires_the_current_account_grant() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let account = f.account("A").await;
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        let err = crate::services::route_relay_balance_service::RouteRelayBalanceService::refresh_one_with_catalog_and_tasks(
            &f.pool, account, &catalog, &f.paths, &tasks,
        ).await.unwrap_err();
        assert_eq!(err.code(), "provider.grant_required");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn provider_reading_batch_keeps_order_and_isolates_missing_account_grants() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let (a, b) = (f.account("A").await, f.account("B").await);
        f.grant(&b).await;
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        let outcomes = crate::services::route_relay_balance_service::RouteRelayBalanceService::refresh_platform_with_catalog_and_tasks(
            &f.pool, "codex".into(), &catalog, &f.paths, &tasks,
        ).await.unwrap();
        assert_eq!(
            outcomes
                .iter()
                .map(|o| o.credential.id.as_str())
                .collect::<Vec<_>>(),
            [a.as_str(), b.as_str()]
        );
        assert_eq!(outcomes[0].source, "grant_required");
        assert!(outcomes[0].credential.config_json.contains("relay_balance"));
        assert_eq!(outcomes[1].source, format!("{}:main:wallet", f.pack));
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn provider_reading_only_merges_current_results_while_another_account_runs() {
        use crate::services::route_relay_balance_service::RouteRelayBalanceService as Balance;
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        let b = f.account("B").await;
        f.grant(&b).await;
        for change in [
            "note", "key", "off", "driver", "url", "archive", "revoke", "regrant", "disable",
            "upgrade",
        ] {
            let a = f.account(change).await;
            f.grant(&a).await;
            let fake = Arc::new(Fake {
                block: true,
                ..Default::default()
            });
            let tasks = ProviderTasks::new(fake.clone());
            let query = Balance::refresh_one_with_catalog_and_tasks(
                &f.pool,
                a.clone(),
                &catalog,
                &f.paths,
                &tasks,
            );
            let edit = async {
                tokio::time::timeout(Duration::from_secs(4), fake.entered.notified())
                    .await
                    .unwrap();
                let other = ProviderTasks::new(Arc::new(Fake::default()));
                let result = Balance::refresh_one_with_catalog_and_tasks(
                    &f.pool,
                    b.clone(),
                    &catalog,
                    &f.paths,
                    &other,
                )
                .await
                .unwrap();
                assert_eq!(result.credential.id, b);
                match change {
                    "revoke" | "regrant" => {
                        set_grant(&f.paths, &f.pool, &a, "wallet", None)
                            .await
                            .unwrap();
                        if change == "regrant" {
                            f.grant(&a).await;
                        }
                    }
                    "disable" => {
                        PluginService::set_enabled(&f.paths, &f.pack, false)
                            .await
                            .unwrap();
                        PluginService::set_enabled(&f.paths, &f.pack, true)
                            .await
                            .unwrap();
                    }
                    "upgrade" => {
                        let source = f.paths.data_dir.join("fixture");
                        std::fs::write(source.join("provider.js"), format!("{SCRIPT} //v2"))
                            .unwrap();
                        PluginService::install_folder(&f.paths, source.to_str().unwrap())
                            .await
                            .unwrap();
                        PluginService::set_enabled(&f.paths, &f.pack, true)
                            .await
                            .unwrap();
                    }
                    _ => {
                        let update = match change {
                            "key" => "secret_payload_json='{}'",
                            "off" => "config_json=json_remove(config_json,'$.relay_balance')",
                            "driver" => "config_json=json_set(config_json,'$.relay_balance.driver_id','other')",
                            "url" => "config_json=json_set(config_json,'$.base_url','https://other.test')",
                            "archive" => "archived_at='now'",
                            _ => "config_json=json_set(config_json,'$.note','keep me')",
                        };
                        sqlx::query(&format!("UPDATE route_credentials SET {update} WHERE id=?"))
                            .bind(&a)
                            .execute(&f.pool)
                            .await
                            .unwrap();
                    }
                }
                fake.release.notify_one();
            };
            let (result, ()) = tokio::join!(query, edit);
            let raw: String =
                sqlx::query_scalar("SELECT config_json FROM route_credentials WHERE id=?")
                    .bind(&a)
                    .fetch_one(&f.pool)
                    .await
                    .unwrap();
            let cfg: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(result.is_ok(), change == "note", "{change}");
            assert_eq!(
                cfg.get("relay_balance_snapshot").is_some(),
                change == "note",
                "{change}"
            );
            if change == "note" {
                assert_eq!(cfg["note"], "keep me");
            }
        }
    }

    #[tokio::test]
    async fn provider_task_account_actions_off_by_default_and_no_duplicate_posts() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let source = f.paths.data_dir.join("fixture");
        let mut pack = manifest(&f.pack);
        let mut action = pack["contributes"]["providers"][0]["features"][0].clone();
        action["kind"] = json!("action");
        action["id"] = json!("checkin");
        action["requests"][0]["method"] = json!("POST");
        for k in ["drivers", "recommended", "setting_choices"] {
            action.as_object_mut().unwrap().remove(k);
        }
        pack["contributes"]["providers"][0]["features"]
            .as_array_mut()
            .unwrap()
            .push(action);
        std::fs::write(source.join("plugin.json"), pack.to_string()).unwrap();
        std::fs::write(
            source.join("provider.js"),
            SCRIPT.replace(
                "remaining:event.data.data.amount * counter, unit:'USD'",
                "status:'completed'",
            ),
        )
        .unwrap();
        PluginService::install_folder(&f.paths, source.to_str().unwrap())
            .await
            .unwrap();
        PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .unwrap();
        let a = f.account("A").await;
        let b = f.account("B").await;
        let input = |account: &str, id: &str| ProviderTaskInput {
            credential_id: account.into(),
            feature_id: "checkin".into(),
            request_id: id.into(),
        };
        let fake = Arc::new(Fake {
            block: true,
            ..Default::default()
        });
        let tasks = ProviderTasks::new(fake.clone());
        let run = |param| run_account_provider_feature(&f.paths, &f.pool, &tasks, param);
        assert_eq!(run(input(&a, "first")).await.status, "failed");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        let config = json!({"version":1,"features":{"checkin":{"enabled":true}}});
        sqlx::query("UPDATE route_credentials SET config_json=json_set(config_json,'$.provider_options',json(?)) WHERE id=?").bind(config.to_string()).bind(&a).execute(&f.pool).await.unwrap();
        assert_eq!(run(input(&a, "first")).await.status, "failed");
        let consent = feature_consent(&f.paths, &f.pool, &a, "checkin")
            .await
            .unwrap();
        set_grant(&f.paths, &f.pool, &a, "checkin", Some(&consent.revision))
            .await
            .unwrap();
        assert_eq!(run(input(&b, "b")).await.status, "failed");
        let (out, ()) = tokio::join!(run(input(&a, "first")), async {
            tokio::time::timeout(Duration::from_secs(3), fake.entered.notified())
                .await
                .unwrap();
            // A second manager has no in-memory reservation. The DB claim must
            // already be durable, and the duplicate must not replace the owner.
            let mut other = ProviderTasks::new(fake.clone());
            other.timeout = Duration::from_millis(250);
            let duplicate =
                run_account_provider_feature(&f.paths, &f.pool, &other, input(&a, "first")).await;
            assert_eq!(duplicate.status, "unknown");
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
            assert_ne!(run(input(&a, "first")).await.status, "completed");
            fake.release.notify_one();
        });
        assert_eq!(out.status, "completed");
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM plugin_effect_receipts WHERE account_id=? AND plugin_id LIKE 'provider-task:%'").bind(&a).fetch_one(&f.pool).await.unwrap();
        assert_eq!(count, 1);
        let mut restart = ProviderTasks::new(fake.clone());
        restart.timeout = Duration::from_millis(350);
        let replay =
            run_account_provider_feature(&f.paths, &f.pool, &restart, input(&a, "first")).await;
        assert_eq!(replay.status, "completed");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
        let timeout =
            run_account_provider_feature(&f.paths, &f.pool, &restart, input(&a, "lost")).await;
        assert_eq!(timeout.status, "unknown");
        assert!(!serde_json::to_string(&timeout)
            .unwrap()
            .contains("fixture-secret"));
        let again =
            run_account_provider_feature(&f.paths, &f.pool, &tasks, input(&a, "lost")).await;
        assert_eq!(again.status, "unknown");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
        let (cancelled, ()) = tokio::join!(run(input(&a, "stop")), async {
            // Discard any signal from the timed-out operation.
            while fake.calls.load(Ordering::SeqCst) < 3 {
                fake.entered.notified().await;
            }
            assert!(tasks.cancel("stop"));
        });
        assert_eq!(cancelled.status, "unknown");
        assert_eq!(run(input(&a, "stop")).await.status, "unknown");
        set_grant(&f.paths, &f.pool, &a, "checkin", None)
            .await
            .unwrap();
        set_grant(&f.paths, &f.pool, &a, "checkin", Some(&consent.revision))
            .await
            .unwrap();
        assert_eq!(run(input(&a, "first")).await.status, "stale");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn provider_reading_settings_are_declared_and_no_data_is_not_zero() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(&SCRIPT.replace(
            "return {type:'done',value:{remaining:event.data.data.amount * counter, unit:'USD'}}",
            "return {type:'error',code:'no_data'}",
        ))
        .await;
        let a = f.account("A").await;
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        for settings in [
            json!({"note":"sensitive"}),
            json!({"region":5}),
            json!({"region":"other"}),
        ] {
            sqlx::query("UPDATE route_credentials SET config_json=json_set(config_json,'$.relay_balance.settings',json(?)) WHERE id=?").bind(settings.to_string()).bind(&a).execute(&f.pool).await.unwrap();
            assert!(feature_consent(&f.paths, &f.pool, &a, "wallet")
                .await
                .is_err());
        }
        sqlx::query("UPDATE route_credentials SET config_json=json_remove(config_json,'$.relay_balance.settings') WHERE id=?").bind(&a).execute(&f.pool).await.unwrap();
        f.grant(&a).await;
        let res = run_account_provider_feature(
            &f.paths,
            &f.pool,
            &tasks,
            ProviderTaskInput {
                credential_id: a.clone(),
                feature_id: "wallet".into(),
                request_id: "none".into(),
            },
        )
        .await;
        assert_eq!(res.error_code.as_deref(), Some("provider.no_data"));
        let row = RouteCredentialRepository::get(&f.pool, &a).await.unwrap();
        assert!(!row.config_json.contains("relay_balance_snapshot"));
    }

    #[tokio::test]
    async fn provider_runtime_installs_pins_and_rejects_invalid_declarations() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let source = f.paths.data_dir.join("fixture");
        let file = source.join("plugin.json");
        let original = PluginService::provider_catalog(&f.paths).await.unwrap();
        let feature = &original
            .providers
            .iter()
            .find(|p| p.pack_id.as_ref() == Some(&f.pack))
            .unwrap()
            .features[0];
        assert_eq!(feature.drivers[0], format!("{}:main:wallet", f.pack));
        for (key, value) in [
            ("file", json!("../provider.js")),
            ("api_version", json!(2)),
            ("origin", json!("http://api.example.test")),
            ("origin", json!("https://127.0.0.1")),
            ("path", json!("//other.example.test")),
            ("method", json!("POST")),
            ("auth", json!("cookies")),
            ("response_fields", json!(["*"])),
            ("params", json!({"authorization":["anything"]})),
        ] {
            let mut m = manifest(&f.pack);
            if key == "file" || key == "api_version" {
                m["contributes"]["provider_script"][key] = value;
            } else {
                m["contributes"]["providers"][0]["features"][0]["requests"][0][key] = value;
            }
            std::fs::write(&file, m.to_string()).unwrap();
            assert!(
                PluginService::install_folder(&f.paths, source.to_str().unwrap())
                    .await
                    .is_err(),
                "{key}"
            );
        }
        std::fs::write(&file, manifest(&f.pack).to_string()).unwrap();
        for bad in [vec![255u8], vec![65u8; 256 * 1024 + 1]] {
            std::fs::write(source.join("provider.js"), bad).unwrap();
            assert!(
                PluginService::install_folder(&f.paths, source.to_str().unwrap())
                    .await
                    .is_err()
            );
        }
        let script = crate::services::plugin_service::packs_dir(&f.paths)
            .join(&f.pack)
            .join("provider.js");
        std::fs::write(
            script,
            "function providerStep(){return {type:'error',code:'changed'}}",
        )
        .unwrap();
        let changed = PluginService::provider_catalog(&f.paths).await.unwrap();
        assert_ne!(original.revision, changed.revision);
        assert!(!changed
            .providers
            .iter()
            .any(|p| p.available && p.pack_id.as_ref() == Some(&f.pack)));
        assert!(PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn provider_runtime_mixed_pack_keeps_the_same_pin_for_middleware() {
        use crate::services::plugin_middleware::descriptor;
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let source = f.paths.data_dir.join("fixture");
        let mut m = manifest(&f.pack);
        m["contributes"]["middleware"] = json!({"file":"middleware.js"});
        std::fs::write(source.join("plugin.json"), m.to_string()).unwrap();
        std::fs::write(
            source.join("middleware.js"),
            "function onRequest(body){return body;}",
        )
        .unwrap();
        PluginService::install_folder(&f.paths, source.to_str().unwrap())
            .await
            .unwrap();
        PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .unwrap();
        let id = format!("pack:{}", f.pack);
        PluginService::configure(&f.paths);
        assert!(descriptor(&id).is_some());
        let installed = crate::services::plugin_service::packs_dir(&f.paths).join(&f.pack);
        m["schema_version"] = json!(1);
        m["contributes"] = json!({"middleware":{"file":"middleware.js"}});
        std::fs::write(installed.join("plugin.json"), m.to_string()).unwrap();
        PluginService::configure(&f.paths);
        assert!(
            descriptor(&id).is_none(),
            "editing the manifest cannot remove an existing pin"
        );
        assert!(PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .is_err());
        std::fs::write(installed.join("install.json"), r#"{"source":"local"}"#).unwrap();
        PluginService::configure(&f.paths);
        assert!(descriptor(&id).is_none());
        // A real V1 installation retains its existing compatibility contract.
        std::fs::write(source.join("plugin.json"), m.to_string()).unwrap();
        assert!(
            PluginService::install_folder(&f.paths, source.to_str().unwrap())
                .await
                .unwrap()
                .enabled
        );
        PluginService::configure(&f.paths);
        assert!(descriptor(&id).is_some());
    }

    #[tokio::test]
    async fn provider_runtime_inactive_pack_cannot_contribute_after_metadata_change() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let dir = crate::services::plugin_service::packs_dir(&f.paths).join(&f.pack);
        let mut m = manifest(&f.pack);
        m["contributes"] = json!({
            "providers":[{"id":"main","label":"Relay","template_version":1}],
            "provider_presets":[{"id":"one","platform":"codex","provider":"Relay",
                "label":"Primary","default_name":"Relay","base_url":"https://api.example.test/v1",
                "interface_format":"openai","model_mappings":[]}]
        });
        std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
        std::fs::write(dir.join("install.json"), r#"{"source":"local"}"#).unwrap();
        let list = PluginService::list(&f.paths).unwrap();
        assert!(!list[0].enabled && !list[0].warnings.is_empty());
        assert!(
            !PluginService::get_detail(&f.paths, &f.pack)
                .unwrap()
                .summary
                .enabled
        );
        assert!(PluginService::list_enabled_presets(&f.paths)
            .unwrap()
            .is_empty());
        let catalog = PluginService::provider_catalog(&f.paths).await.unwrap();
        assert!(!catalog
            .providers
            .iter()
            .any(|p| p.available && p.pack_id.as_ref() == Some(&f.pack)));
        assert!(PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .is_err());
        // Disabling is always possible. A fresh, deliberate install may replace the old package.
        PluginService::set_enabled(&f.paths, &f.pack, false)
            .await
            .unwrap();
        let source = f.paths.data_dir.join("fixture");
        std::fs::write(source.join("plugin.json"), m.to_string()).unwrap();
        assert!(
            !PluginService::install_folder(&f.paths, source.to_str().unwrap())
                .await
                .unwrap()
                .enabled
        );
        PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .unwrap();
        assert_eq!(
            PluginService::list_enabled_presets(&f.paths).unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn provider_runtime_reenable_does_not_resume_an_old_invocation() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let a = f.account("A").await;
        f.grant(&a).await;
        let pending = f.scope(&a, "pending").await.unwrap();
        PluginService::set_enabled(&f.paths, &f.pack, false)
            .await
            .unwrap();
        PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .unwrap();
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        assert!(tasks.run(pending).await.is_err());
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        assert!(tasks.run(f.scope(&a, "fresh").await.unwrap()).await.is_ok());
    }

    #[tokio::test]
    async fn provider_runtime_isolated_account_grants_and_global_counters() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let (a, b) = (f.account("A").await, f.account("B").await);
        f.grant(&a).await;
        assert!(f.scope(&b, "rejected").await.is_err());
        f.grant(&b).await;
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        let (x, y) = tokio::join!(
            tasks.run(f.scope(&a, "one").await.unwrap()),
            tasks.run(f.scope(&b, "two").await.unwrap())
        );
        for result in [x, y] {
            let ProviderOutput::Balance(balance) = result.unwrap() else {
                panic!()
            };
            assert_eq!(balance.remaining, Some(1.0));
            assert_eq!(balance.source_url, "https://api.example.test");
        }
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn provider_runtime_denied_scripts_do_not_reach_transport() {
        let _guard = crate::services::plugin_middleware::test_lock();
        for body in [
            "{type:'request',template_id:'other'}",
            "{type:'request',template_id:'read',params:{currency:'other'}}",
            "{type:'request',template_id:'read',params:{url:'https://other.test'}}",
            "{type:'request',template_id:'read',headers:{}}",
        ] {
            let f = Fixture::new(&format!("function providerStep(){{return {body};}}")).await;
            let a = f.account("A").await;
            f.grant(&a).await;
            let fake = Arc::new(Fake::default());
            assert!(ProviderTasks::new(fake.clone())
                .run(f.scope(&a, "denied").await.unwrap())
                .await
                .is_err());
            assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        }
        assert!(validate_peer("127.0.0.1".parse().unwrap()).is_err());
        assert!(validate_peer("::1".parse().unwrap()).is_err());
        assert!(validate_peer("::ffff:10.0.0.1".parse().unwrap()).is_err());
        assert!(validate_peer("1.1.1.1".parse().unwrap()).is_ok());
        assert!(validate_response(302, 10).is_err());
        assert!(validate_response(200, 1024 * 1024 + 1).is_err());
    }

    #[tokio::test]
    async fn provider_runtime_cancel_dupes_and_revocation() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let a = f.account("A").await;
        f.grant(&a).await;
        let fake = Arc::new(Fake {
            block: true,
            ..Default::default()
        });
        let tasks = Arc::new(ProviderTasks::new(fake.clone()));
        for (id, action) in [("one", "cancel"), ("two", "revoke"), ("three", "disable")] {
            let scope = f.scope(&a, id).await.unwrap();
            let clone = tasks.clone();
            let worker = tokio::spawn(async move { clone.run(scope).await });
            tokio::time::timeout(Duration::from_secs(3), fake.entered.notified())
                .await
                .unwrap();
            // The network wait never holds the JS runner or lifecycle lock.
            PluginService::configure(&f.paths);
            let pipeline = crate::services::plugin_center::editable_pipeline(&json!({"pipeline":{"version":2,
                "request":{"chain":[{"id":"builtin.request.imageProcessing","enabled":true,"config":{"inline_remote":false,"trim_old_images":true,"max_images":1}}]}}})).unwrap();
            let hook = crate::services::plugin_middleware::apply_chain(&pipeline,
                br#"{"input":[{"role":"user","content":[{"type":"input_image","image_url":"data:one"},{"type":"input_image","image_url":"data:two"}]}]}"#,
                "imageLimit", &json!({"credential_id":"B","stage":"imageLimit"}));
            assert_eq!(
                serde_json::from_slice::<Value>(&hook.bytes).unwrap()["input"][0]["content"][0]
                    ["type"],
                "input_text"
            );
            assert!(ProviderRuntime::new(SCRIPT, "query")
                .step(&ProviderEvent::Start {
                    settings: serde_json::json!({})
                })
                .is_ok());
            assert_eq!(
                tasks
                    .run(f.scope(&a, "duplicate").await.unwrap())
                    .await
                    .unwrap_err()
                    .code(),
                "provider.busy"
            );
            match action {
                "cancel" => {
                    assert!(tasks.cancel(id));
                }
                "revoke" => {
                    set_grant(&f.paths, &f.pool, &a, "wallet", None)
                        .await
                        .unwrap();
                    fake.release.notify_one();
                }
                _ => {
                    PluginService::set_enabled(&f.paths, &f.pack, false)
                        .await
                        .unwrap();
                    fake.release.notify_one();
                }
            }
            assert!(worker.await.unwrap().is_err());
            if action == "revoke" {
                f.grant(&a).await;
            }
        }
        tasks.shutdown();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn provider_runtime_field_projection_never_copies_whole_objects_or_echoed_credentials() {
        let raw = json!({"data":[{"id":"m1","nested":{"owner":"demo","private":"x"},"key":"x"},
            {"id":"m2","status":"y"}], "token":"private"});
        let fields = vec!["data[].id".into(), "data[].nested.owner".into()];
        assert_eq!(
            project(&raw, &fields, None).unwrap(),
            json!({"data":[{"id":"m1","nested":{"owner":"demo"}},{"id":"m2"}]})
        );
        assert!(project(&raw, &["data[]".into()], None).is_err());
        assert!(project(&raw, &["data".into()], None).is_err());
        let err = project(
            &json!({"amount":"Bearer fixture-secret"}),
            &["amount".into()],
            Some("fixture-secret"),
        )
        .unwrap_err();
        assert!(!format!("{err:?}").contains("fixture-secret"));
        for addr in [
            "0.0.0.0",
            "10.0.0.1",
            "192.0.0.4",
            "100.64.1.3",
            "192.0.2.1",
            "198.19.0.3",
            "224.1.1.1",
            "169.254.0.1",
            "64:ff9b::a00:1",
            "::127.0.0.1",
            "2001:db8::1",
            "2002:7f00:1::1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(validate_peer(addr.parse().unwrap()).is_err(), "{addr}");
        }
        assert!(validate_peer("2606:4700:4700::1111".parse().unwrap()).is_ok());
    }

    #[tokio::test]
    async fn provider_runtime_limits_round_trips_and_does_not_reuse_a_grant() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f=Fixture::new("function providerStep(){return {type:'request',template_id:'read',params:{currency:'USD'}};}").await;
        let a = f.account("A").await;
        f.grant(&a).await;
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        let stale = f.scope(&a, "old").await.unwrap();
        set_grant(&f.paths, &f.pool, &a, "wallet", None)
            .await
            .unwrap();
        f.grant(&a).await;
        assert!(tasks.run(stale).await.is_err());
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        let e = tasks
            .run(f.scope(&a, "loop").await.unwrap())
            .await
            .unwrap_err();
        assert_eq!(e.code(), "provider.request_limit");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 3);
        let consent = feature_consent(&f.paths, &f.pool, &a, "wallet")
            .await
            .unwrap();
        let source = f.paths.data_dir.join("fixture");
        PluginService::install_folder(&f.paths, source.to_str().unwrap())
            .await
            .unwrap();
        PluginService::set_enabled(&f.paths, &f.pack, true)
            .await
            .unwrap();
        assert!(
            set_grant(&f.paths, &f.pool, &a, "wallet", Some(&consent.revision))
                .await
                .is_err()
        );
        assert!(f.scope(&a, "reinstalled").await.is_err());
    }

    #[tokio::test]
    async fn provider_runtime_rechecks_driver_account_and_key_before_dispatch() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let fake = Arc::new(Fake::default());
        let tasks = ProviderTasks::new(fake.clone());
        for change in [
            "archived_at='now'",
            "provider='custom'",
            "status='revoked'",
            "config_json=json_remove(config_json,'$.relay_balance')",
            "config_json=json_set(config_json,'$.base_url','https://other.test')",
            "secret_payload_json='{}'",
        ] {
            let a = f.account("A").await;
            f.grant(&a).await;
            let scope = f.scope(&a, "stale").await.unwrap();
            sqlx::query(&format!("UPDATE route_credentials SET {change} WHERE id=?"))
                .bind(&a)
                .execute(&f.pool)
                .await
                .unwrap();
            assert!(tasks.run(scope).await.is_err(), "{change}");
            assert!(f.scope(&a, "new").await.is_err(), "{change}");
        }
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn provider_runtime_caps_per_pack_and_stops_on_shutdown_and_timeout() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let f = Fixture::new(SCRIPT).await;
        let fake = Arc::new(Fake {
            block: true,
            ..Default::default()
        });
        let tasks = Arc::new(ProviderTasks::new(fake.clone()));
        let mut workers = vec![];
        for name in ["a", "b", "c", "d"] {
            let id = f.account(name).await;
            f.grant(&id).await;
            let scope = f.scope(&id, name).await.unwrap();
            let t = tasks.clone();
            workers.push(tokio::spawn(async move { t.run(scope).await }));
            tokio::time::timeout(Duration::from_secs(3), fake.entered.notified())
                .await
                .unwrap();
        }
        let e = f.account("e").await;
        f.grant(&e).await;
        assert_eq!(
            tasks
                .run(f.scope(&e, "e").await.unwrap())
                .await
                .unwrap_err()
                .code(),
            "provider.busy"
        );
        tasks.shutdown();
        for w in workers {
            let err = tokio::time::timeout(Duration::from_secs(2), w)
                .await
                .unwrap()
                .unwrap()
                .unwrap_err();
            assert_eq!(err.code(), "provider.cancelled");
        }
        assert!(tasks
            .run(f.scope(&e, "after").await.unwrap())
            .await
            .is_err());
        let mut other = ProviderTasks::new(fake.clone());
        other.timeout = Duration::from_millis(500);
        assert_eq!(
            other
                .run(f.scope(&e, "timeout").await.unwrap())
                .await
                .unwrap_err()
                .code(),
            "provider.timeout"
        );
        assert!(!other.cancel("timeout"));
        assert_eq!(fake.calls.load(Ordering::SeqCst), 5);
    }
}

#[cfg(test)]
pub(crate) mod test_transport;
