use super::*;
use crate::services::{plugin_middleware::test_lock, plugin_service::PluginService};

async fn install(script: &str, capabilities: Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    install_in(&dir, "events", script, capabilities).await;
    dir
}

async fn install_in(dir: &tempfile::TempDir, id: &str, script: &str, capabilities: Value) {
    let paths = crate::paths::AppPaths::from_data_dir(dir.path().join("data"));
    let manifest = json!({"schema_version":2,"id":id,"name":"Events","version":"1",
    "description":"fixture","author":"Test","license":"MIT","contributes":{
        "providers":[{"id":"main","label":"Events","template_version":1}],
        "middleware":{"file":"middleware.js","descriptor":{
            "id":id,"name":"Events","lane":"both","stage":"perAttempt","kind":"transform",
            "hooks":["onFailure","onComplete"],"capabilities":capabilities
        }}
    }});
    std::fs::write(dir.path().join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.path().join("middleware.js"), script).unwrap();
    PluginService::install_folder(&paths, dir.path().to_str().unwrap())
        .await
        .unwrap();
    PluginService::set_enabled(&paths, id, true).await.unwrap();
    PluginService::configure(&paths);
}

fn chain(recovery: Value) -> Value {
    let both = json!([{"id":"pack:events","enabled":true,"config":{"name":"fixture"}}]);
    pipeline(both.clone(), both, recovery)
}

async fn send(state: &ProxyAppState, headers: HeaderMap, streamed: bool) -> Response {
    proxy_handler(
        AxumState(state.clone()),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(json!({"model":"test","messages":[],"stream":streamed}).to_string()),
    )
    .await
}

async fn read(pool: &SqlitePool, id: &str, key: &str) -> Option<Value> {
    sqlx::query_scalar::<_,String>("SELECT value_json FROM plugin_scoped_state WHERE account_id=? AND plugin_id='pack:events' AND state_key=?")
        .bind(id).bind(key).fetch_optional(pool).await.unwrap().map(|s|serde_json::from_str(&s).unwrap())
}

#[tokio::test]
async fn account_event_complete_after_host_health_and_only_once_per_package() {
    let _guard = test_lock();
    let _dir=install(r#"function onComplete(e,ctx){
        if(e.phase!=='account_event'||e.success!==true||e.status!==200||e.attempt!==1||
           ctx.config.name!=='fixture'||ctx.plugin_id!=='pack:events'||ctx.phase!=='onComplete'||!ctx.event_id||
           !ctx.account.id||ctx.account.failure_count!==0||ctx.account.secret_payload_json||ctx.state)throw Error('scope');
        return {actions:[host.accounts.update({status:'error',cooldown_seconds:20})]};
    }"#,json!(["account.read","account.write"])).await;
    let upstream = start_fixed_upstream(StatusCode::OK, r#"{"ok":true}"#).await;
    let (state, id, headers) = pipeline_proxy_fixture(&upstream, chain(json!([]))).await;
    sqlx::query("UPDATE route_credentials SET transient_failure_count=1 WHERE id=?")
        .bind(&id)
        .execute(&state.pool)
        .await
        .unwrap();
    let response = send(&state, headers, false).await;
    assert_eq!(response.status(), StatusCode::OK);
    let row = RouteCredentialRepository::get(&state.pool, &id)
        .await
        .unwrap();
    assert_eq!(row.status, "error");
    let until =
        chrono::DateTime::parse_from_rfc3339(row.cooldown_until.as_deref().unwrap()).unwrap();
    assert!((1..=20).contains(&(until.timestamp() - chrono::Utc::now().timestamp())));
    assert_eq!(row.transient_failure_count, 0);
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM plugin_effect_receipts WHERE account_id=? AND plugin_id='pack:events'").bind(&id).fetch_one(&state.pool).await.unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn account_event_retry_is_visible_to_completion_without_replaying_health() {
    let _guard = test_lock();
    let _dir=install(r#"function onFailure(e,ctx){
        if(e.phase!=='account_event'||e.success!==false||e.status!==503||e.attempt!==1||ctx.account)return null;
        return {actions:[host.state.increment('failed'),host.state.set('first',ctx.event_id)]};
    }
    function onComplete(e,ctx){
        if(e.attempt!==2||host.state.get(ctx,'failed')!==1||ctx.event_id===ctx.state.first)throw Error('order');
        return {actions:[host.state.increment('completed')]};
    }"#,json!(["state.read","state.write"])).await;
    let (upstream, calls) = start_status_sequence_upstream(
        1,
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"error":{"message":"temporary"}}"#,
        r#"{"ok":true}"#,
    )
    .await;
    let (state,id,headers)=pipeline_proxy_fixture(&upstream,chain(json!([{"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":1,"retry_interval_ms":0}}]))).await;
    assert_eq!(send(&state, headers, false).await.status(), StatusCode::OK);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(read(&state.pool, &id, "failed").await, Some(json!(1)));
    assert_eq!(read(&state.pool, &id, "completed").await, Some(json!(1)));
}

#[tokio::test]
async fn account_event_stream_completes_on_drain_not_on_headers() {
    let _guard = test_lock();
    let _dir = install(
        "function onComplete(){return {actions:[host.state.increment('completed')]}}",
        json!(["state.write"]),
    )
    .await;
    let (upstream, _) =
        start_chunked_sse_upstream(CHUNKED_SSE_PARTS.to_vec(), Duration::from_millis(0)).await;
    let (state, id, headers) = pipeline_proxy_fixture(&upstream, chain(json!([]))).await;
    let response = send(&state, headers, true).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(read(&state.pool, &id, "completed").await, None);
    let _ = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    for _ in 0..100 {
        if read(&state.pool, &id, "completed").await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(read(&state.pool, &id, "completed").await, Some(json!(1)));
}

#[tokio::test]
async fn account_event_recovery_rejects_the_whole_invalid_batch() {
    let _guard = test_lock();
    let _dir = install(
        r#"function onFailure(){ return {actions:[
        host.retry.request({class:'server_error'}),host.retry.stop({account_id:'another'})
    ]}}"#,
        json!(["retry.request"]),
    )
    .await;
    let pipeline = serde_json::from_value(chain(json!([]))).unwrap();
    let actions = crate::services::plugin_middleware::failure_actions(
        &pipeline,
        &json!({"phase":"before_output"}),
        &json!({}),
    );
    assert!(
        actions.is_empty(),
        "unexpected partial decision: {actions:?}"
    );
}

#[tokio::test]
async fn account_event_invalid_batch_and_database_error_leave_no_receipt() {
    let _guard = test_lock();
    let _dir = install(
        r#"function onComplete(e,ctx){
        const actions=[host.accounts.update({status:'error'}),host.state.increment('committed')];
        if (ctx.config.name==='fixture') actions.push(host.state.set('','bad'));
        else actions.push(host.state.set('refused',1));
        return {actions};
    }"#,
        json!(["account.write", "state.write"]),
    )
    .await;
    let upstream = start_fixed_upstream(StatusCode::OK, r#"{"ok":true}"#).await;
    for name in ["fixture", "database"] {
        let mut config = chain(json!([]));
        config["request"]["chain"][0]["config"]["name"] = json!(name);
        let (state, id, headers) = pipeline_proxy_fixture(&upstream, config).await;
        sqlx::query("CREATE TRIGGER reject_state BEFORE INSERT ON plugin_scoped_state WHEN NEW.state_key='refused' BEGIN SELECT RAISE(ABORT,'refused'); END").execute(&state.pool).await.unwrap();
        assert_eq!(send(&state, headers, false).await.status(), StatusCode::OK);
        assert_eq!(read(&state.pool, &id, "committed").await, None);
        assert_eq!(
            RouteCredentialRepository::get(&state.pool, &id)
                .await
                .unwrap()
                .status,
            "ok"
        );
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM plugin_effect_receipts")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[tokio::test]
async fn account_event_local_and_scoped_requests_do_not_share_actions_or_client_ids() {
    let _guard = test_lock();
    let _dir = install(
        "function onComplete(){return {actions:[host.state.increment('n')]}}",
        json!(["state.write"]),
    )
    .await;
    let upstream = start_fixed_upstream(StatusCode::OK, r#"{"ok":true}"#).await;
    let (state, id, mut headers) = pipeline_proxy_fixture(&upstream, chain(json!([]))).await;
    headers.insert(
        ROUTE_PROXY_TRACE_HEADER,
        HeaderValue::from_static("client-trace"),
    );
    let scoped = state
        .clone()
        .with_access_scope(PlatformId::Codex, HashSet::from([id.clone()]));
    assert_eq!(
        send(&scoped, headers.clone(), false).await.status(),
        StatusCode::OK
    );
    assert_eq!(read(&state.pool, &id, "n").await, None);
    for _ in 0..2 {
        assert_eq!(
            send(&state, headers.clone(), false).await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(read(&state.pool, &id, "n").await, Some(json!(2)));
    let ids: Vec<String> = sqlx::query_scalar("SELECT event_id FROM plugin_effect_receipts")
        .fetch_all(&state.pool)
        .await
        .unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids
        .iter()
        .all(|value| !value.contains("client-trace") && value.ends_with(":1:onComplete")));
}

async fn bind(state: &ProxyAppState, id: &str) -> crate::services::plugin_actions::AccountHooks {
    let row = RouteCredentialRepository::get(&state.pool, id)
        .await
        .unwrap();
    crate::services::plugin_actions::AccountHooks::bind(id, "codex", &row.config_json).unwrap()
}

fn success(attempt: usize) -> Value {
    json!({"attempt":attempt,"phase":"account_event","success":true,"status":200})
}

#[tokio::test]
async fn account_event_duplicate_delivery_and_concurrent_snapshots_are_serialized() {
    let _guard = test_lock();
    let _dir = install(r#"function onComplete(e,ctx){
        if(ctx.account || ctx.state.consent || ctx.state.other) throw Error('wrong namespace');
        return {actions:[host.state.increment('count'),host.state.set('seen',(ctx.state.seen||0)+1)]};
    }"#,json!(["state.read","state.write"])).await;
    let (state, id, _) = pipeline_proxy_fixture("http://localhost", chain(json!([]))).await;
    let other = create_proxy_api_credential_with_config(
        &state.pool,
        "other",
        "http://localhost",
        json!({"pipeline":chain(json!([]))}),
    )
    .await;
    sqlx::query("INSERT INTO plugin_scoped_state VALUES(?, 'provider-grant:test', 'consent', 'true'),(?, 'pack:other','other','true'),(?, 'pack:events','other','true')")
        .bind(&id).bind(&id).bind(&other).execute(&state.pool).await.unwrap();
    let hooks = Arc::new(bind(&state, &id).await);
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..32 {
        let request = uuid::Uuid::new_v4();
        for _ in 0..2 {
            let hooks = hooks.clone();
            let pool = state.pool.clone();
            tasks.spawn(async move { hooks.dispatch(&pool, request, &success(1)).await });
        }
    }
    while let Some(result) = tasks.join_next().await {
        assert!(
            !result.unwrap(),
            "state-only writes must not announce a status change"
        );
    }
    assert_eq!(read(&state.pool, &id, "count").await, Some(json!(32)));
    assert_eq!(read(&state.pool, &id, "seen").await, Some(json!(32)));
    assert_eq!(read(&state.pool, &other, "count").await, None);
}

#[tokio::test]
async fn account_event_rechecks_current_instance_installation_archive_and_protected_status() {
    let _guard = test_lock();
    let dir=install(r#"function onComplete(){return {actions:[host.accounts.recordSuccess(),host.state.increment('ran')]}}"#,json!(["account.write","state.write"])).await;
    let paths = crate::paths::AppPaths::from_data_dir(dir.path().join("data"));
    let (state, id, _) = pipeline_proxy_fixture("http://localhost", chain(json!([]))).await;
    let stale = bind(&state, &id).await;
    PluginService::set_enabled(&paths, "events", false)
        .await
        .unwrap();
    PluginService::set_enabled(&paths, "events", true)
        .await
        .unwrap();
    let request = uuid::Uuid::new_v4();
    assert!(!stale.dispatch(&state.pool, request, &success(1)).await);
    assert_eq!(read(&state.pool, &id, "ran").await, None);
    let hooks = bind(&state, &id).await;
    for (attempt, status) in [(1, "paused"), (2, "revoked"), (3, "error")] {
        sqlx::query("UPDATE route_credentials SET status=?,transient_failure_count=3,semantic_failure_streak_count=2,semantic_failure_streak_fingerprint='x',cooldown_until='later',next_retry_at='later' WHERE id=?")
            .bind(status).bind(&id).execute(&state.pool).await.unwrap();
        let changed = hooks
            .dispatch(&state.pool, request, &success(attempt))
            .await;
        assert_eq!(changed, status == "error");
        let row:(String,i64,i64,Option<String>,Option<String>,Option<String>)=sqlx::query_as("SELECT status,transient_failure_count,semantic_failure_streak_count,semantic_failure_streak_fingerprint,cooldown_until,next_retry_at FROM route_credentials WHERE id=?")
            .bind(&id).fetch_one(&state.pool).await.unwrap();
        if changed {
            assert_eq!(row, ("ok".into(), 0, 0, None, None, None));
        } else {
            assert_eq!(
                row,
                (
                    status.into(),
                    3,
                    2,
                    Some("x".into()),
                    Some("later".into()),
                    Some("later".into())
                )
            );
        }
    }
    for (i,update) in ["config_json=json_set(config_json,'$.pipeline.request.mode','passthrough','$.pipeline.response.mode','passthrough')",
        "config_json=json_set(config_json,'$.pipeline.request.mode','process','$.pipeline.request.chain[0].config.name','changed')",
        "config_json=json_set(config_json,'$.pipeline.request.chain[0].config.name','fixture'), archived_at='now'"]
        .iter().enumerate() {
        sqlx::query(&format!("UPDATE route_credentials SET {update} WHERE id=?")).bind(&id).execute(&state.pool).await.unwrap();
        assert!(!hooks.dispatch(&state.pool,request,&success(4+i)).await);
    }
    assert_eq!(read(&state.pool, &id, "ran").await, Some(json!(3)));
}

#[tokio::test]
async fn account_event_receipt_window_does_not_evict_provider_task_receipts() {
    let _guard = test_lock();
    let _dir = install(
        "function onComplete(){return {actions:[host.state.increment('count')]}}",
        json!(["state.write"]),
    )
    .await;
    let (state, id, _) = pipeline_proxy_fixture("http://localhost", chain(json!([]))).await;
    sqlx::query(
        "INSERT INTO plugin_effect_receipts VALUES(?, 'provider-task:test', 'keep', 'now')",
    )
    .bind(&id)
    .execute(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH RECURSIVE nums(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM nums WHERE n<4096)
        INSERT INTO plugin_effect_receipts SELECT ?, 'pack:old', CAST(n AS TEXT),'now' FROM nums",
    )
    .bind(&id)
    .execute(&state.pool)
    .await
    .unwrap();
    let hooks = bind(&state, &id).await;
    let request = uuid::Uuid::new_v4();
    for _ in 0..2 {
        assert!(!hooks.dispatch(&state.pool, request, &success(1)).await);
    }
    assert_eq!(read(&state.pool, &id, "count").await, Some(json!(1)));
    let count:(i64,i64,i64)=sqlx::query_as("SELECT count(*),sum(event_id='keep'),sum(event_id='1') FROM plugin_effect_receipts WHERE account_id=?").bind(&id).fetch_one(&state.pool).await.unwrap();
    assert_eq!(count, (4097, 1, 0));
}

#[tokio::test]
async fn account_event_order_is_compositional_and_diagnostics_only_name_overridden_fields() {
    let _guard = test_lock();
    let dir=install(r#"function onComplete(){return {actions:[host.accounts.update({status:'error',cooldown_seconds:1234}),host.state.set('private',true)]}}"#, json!(["account.write","state.write"])).await;
    install_in(&dir,"later",r#"function onComplete(e,ctx){
       if(ctx.account.status!=='error'||!ctx.account.cooldown_until||ctx.state.private)throw Error('scope');
       return {actions:[host.accounts.update({status:'ok',cooldown_seconds:null}),host.diagnostics.log('warn','private-log-1234')]};
    }"#,json!(["account.read","account.write","state.read","diagnostics.log"])).await;
    let mut config = chain(json!([]));
    config["response"]["chain"] = json!([{"id":"pack:later","enabled":true}]);
    let (state, id, _) = pipeline_proxy_fixture("http://localhost", config).await;
    let hooks = bind(&state, &id).await;
    assert!(
        hooks
            .dispatch(&state.pool, uuid::Uuid::new_v4(), &success(1))
            .await
    );
    let row = RouteCredentialRepository::get(&state.pool, &id)
        .await
        .unwrap();
    assert_eq!(row.status, "ok");
    assert!(row.cooldown_until.is_some());
    let messages: Vec<_> = crate::services::plugin_host::diagnostics()
        .into_iter()
        .filter(|d| d.plugin_id == "pack:later")
        .collect();
    assert!(messages.iter().all(|d| !d.reason.contains("1234")));
    let conflicts: Vec<_> = messages.iter().filter(|d| d.action == "overrode").collect();
    assert_eq!(conflicts.len(), 1, "{messages:?}");
    assert!(conflicts[0].reason.contains("status") && conflicts[0].reason.contains("pack:events"));
}

#[tokio::test]
async fn account_event_continuation_uses_each_actual_upstream_account() {
    continuation_case(false).await;
}

#[tokio::test]
async fn account_event_rejected_continuation_candidate_receives_failure_before_switch() {
    continuation_case(true).await;
}

async fn continuation_case(reject_middle: bool) {
    let _guard = test_lock();
    let _dir = install(
        r#"function onFailure(e,ctx){
        if(e.phase==='account_event')return {actions:[host.state.set('failed',e.attempt)]};
    }
    function onComplete(e,ctx){return {actions:[host.state.set('completed',e.attempt)]};}"#,
        json!(["state.write"]),
    )
    .await;
    let mut responses = vec![vec![SALVAGE_OPENING]];
    if reject_middle {
        responses.push(vec![r#"{"error":{"message":"user quota is not enough","type":"new_api_error","code":"insufficient_user_quota"}}"#]);
    }
    responses.push(vec![SALVAGE_RESUME]);
    let (upstream, calls) = start_scripted_sse_upstream(responses).await;
    let config = chain(
        json!([{"id":"builtin.recovery.stream","enabled":true,"config":{
            "stream_continue_enabled":true,"stream_continue_max":1,"failover_enabled":true
        }}, {"id":"builtin.recovery.accountHealth","enabled":true,"config":{
            "error_status_enabled":true,"semantic_error_threshold":1
        }}]),
    );
    let (state, first, headers) =
        pipeline_proxy_fixture_with_format(&upstream, config.clone(), "openai-responses").await;
    let other_config = json!({
        "pipeline":config,"interface_format":"openai-responses","model_mappings":[{"from":"test","to":"up-gpt"}]
    });
    let mut ids = vec![first.clone()];
    if reject_middle {
        ids.push(
            create_proxy_api_credential_with_config(
                &state.pool,
                "exhausted",
                &upstream,
                other_config.clone(),
            )
            .await,
        );
    }
    let last =
        create_proxy_api_credential_with_config(&state.pool, "last", &upstream, other_config).await;
    ids.push(last.clone());
    RoutePoolRepository::save_model_mode(&state.pool, "codex", PoolModelMode::Aggregate)
        .await
        .unwrap();
    RoutePoolRepository::replace_members(&state.pool, "codex", &ids)
        .await
        .unwrap();
    let response=proxy_handler(AxumState(state.clone()),Method::POST,headers,"/v1/responses".parse().unwrap(),
        Body::from(json!({"model":"test","stream":true,"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}]}).to_string())
    ).await;
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        ids.len(),
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    for _ in 0..100 {
        if read(&state.pool, &last, "completed").await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(read(&state.pool, &first, "failed").await, Some(json!(1)));
    assert_eq!(read(&state.pool, &first, "completed").await, None);
    if reject_middle {
        assert_eq!(
            RouteCredentialRepository::get(&state.pool, &ids[1])
                .await
                .unwrap()
                .status,
            "error"
        );
        assert_eq!(read(&state.pool, &ids[1], "failed").await, Some(json!(2)));
        assert_eq!(read(&state.pool, &ids[1], "completed").await, None);
    }
    assert_eq!(read(&state.pool, &last, "failed").await, None);
    assert_eq!(
        read(&state.pool, &last, "completed").await,
        Some(json!(ids.len()))
    );
}

#[tokio::test]
async fn account_event_stream_drops_old_binding_after_disable_or_service_restart() {
    let _guard = test_lock();
    let dir = install(
        "function onComplete(){return {actions:[host.state.increment('ran')]}}",
        json!(["state.write"]),
    )
    .await;
    let paths = crate::paths::AppPaths::from_data_dir(dir.path().join("data"));
    for disable in [true, false] {
        let (upstream, _) =
            start_chunked_sse_upstream(CHUNKED_SSE_PARTS.to_vec(), Duration::ZERO).await;
        let (state, id, headers) = pipeline_proxy_fixture(&upstream, chain(json!([]))).await;
        let response = send(&state, headers, true).await;
        assert_eq!(response.status(), StatusCode::OK);
        if disable {
            PluginService::set_enabled(&paths, "events", false)
                .await
                .unwrap();
            PluginService::set_enabled(&paths, "events", true)
                .await
                .unwrap();
        } else {
            state.active_attempts.clear();
        }
        let _ = axum::body::to_bytes(response.into_body(), 1024 * 1024).await;
        assert_eq!(read(&state.pool, &id, "ran").await, None);
    }
}
