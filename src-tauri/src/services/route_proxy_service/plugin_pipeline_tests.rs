use super::*;

fn pipeline(request: Value, response: Value, recovery: Value) -> Value {
    json!({"version":2,"request":{"mode":"process","chain":request},
        "response":{"mode":"process","chain":response},
        "recovery":{"mode":"process","chain":recovery}})
}

async fn pipeline_proxy_fixture(
    base_url: &str,
    pipeline: Value,
) -> (ProxyAppState, String, HeaderMap) {
    pipeline_proxy_fixture_with_format(base_url, pipeline, "openai").await
}

async fn pipeline_proxy_fixture_with_format(
    base_url: &str,
    pipeline: Value,
    interface_format: &str,
) -> (ProxyAppState, String, HeaderMap) {
    let pool = create_memory_pool().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let id = create_proxy_api_credential_with_config(
        &pool,
        "OT hook fixture",
        base_url,
        json!({"pipeline":pipeline,"interface_format":interface_format,"mask_emails":true,"mask_secrets":true,
            "model_mappings":[{"from":"test","to":"up-gpt"}],
            "failure_policy":{"retry_count":0,"retry_interval_ms":0,"failover_enabled":false}}),
    )
    .await;
    RoutePoolRepository::replace_members(&pool, "codex", &[id.clone()])
        .await
        .unwrap();
    let key = RouteProxyKeyRepository::ensure_platform_key(&pool, "codex", "sk-ot-pipeline-test")
        .await
        .unwrap();
    let state = build_proxy_state(pool, &RouteProxyRuntimeState::default());
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {key}")).unwrap(),
    );
    headers.insert("content-type", HeaderValue::from_static("application/json"));
    (state, id, headers)
}

async fn call_pipeline_proxy(base_url: &str, pipeline: Value, body: Value) -> Response {
    let (state, _, headers) = pipeline_proxy_fixture(base_url, pipeline).await;
    proxy_handler(
        AxumState(state),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(body.to_string()),
    )
    .await
}

#[test]
fn ot_pipeline_request_stages_preserve_order_and_do_not_run_response_hooks() {
    let chain = pipeline(
        json!([
            {"id":"fixture.first","enabled":true,"config":{"script":r#"
            function onRequest(body,ctx) { return {...body, order:'A', phase:ctx.stage}; }
        "#}},
            {"id":"fixture.disabled","enabled":false,"config":{"script":"function onRequest() {return {wrong:true};}"}},
            {"id":"fixture.throw","enabled":true,"config":{"script":"function onRequest() {throw Error('private');}"}},
            {"id":"fixture.last","enabled":true,"config":{"script":r#"
            function onRequest(body) { return {...body, order:body.order+'B'}; }
        "#}}
        ]),
        json!([{"id":"fixture.response","enabled":true,"config":{
            "script":"function onResponse() { return {wrong_stage:true}; }"
        }}]),
        json!([]),
    );
    let credential = api_credential_with_config(
        "OT order",
        &json!({
            "base_url":"https://upstream.invalid/v1", "interface_format":"openai", "pipeline":chain
        })
        .to_string(),
    );
    let (_, _, bytes) = build_upstream_request(
        &credential,
        "codex",
        "/v1/chat/completions",
        None,
        HeaderMap::new(),
        br#"{"model":"test","messages":[]}"#,
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["order"], "AB");
    assert_eq!(value["phase"], "perAttempt");
    assert!(value.get("wrong_stage").is_none());
}

#[test]
fn ot_pipeline_reminder_receives_the_post_bridge_dialect() {
    let chain = pipeline(
        json!([{"id":"builtin.request.turnReminder","enabled":true,"config":{"text":"OT reminder"}}]),
        json!([]),
        json!([]),
    );
    let credential = api_credential_with_config("OT reminder", &json!({
        "base_url":"https://upstream.invalid/v1", "interface_format":"openai-responses", "pipeline":chain
    }).to_string());
    let (_, _, bytes) = build_upstream_request(
        &credential,
        "codex",
        "/v1/responses",
        None,
        HeaderMap::new(),
        br#"{"model":"test","input":"hello"}"#,
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["input"], "hello\n\nOT reminder");
}

#[test]
fn ot_pipeline_passthrough_does_not_execute_legacy_or_script_transforms() {
    let mut chain = pipeline(
        json!([{"id":"builtin.request.turnReminder","enabled":true,"config":{"text":"OT reminder"}}]),
        json!([]),
        json!([]),
    );
    chain["request"]["mode"] = json!("passthrough");
    let credential = api_credential_with_config("OT passthrough", &json!({
        "base_url":"https://upstream.invalid/v1", "interface_format":"openai-responses", "pipeline":chain,
        "turn_reminder":true,"turn_reminder_text":"legacy reminder", "responses_cross_resource_strip":"on"
    }).to_string());
    let (_, _, bytes) = build_upstream_request(
        &credential,
        "codex",
        "/v1/responses",
        None,
        HeaderMap::new(),
        br#"{"model":"test","input":"hello","previous_response_id":"resp_keep"}"#,
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["input"], "hello");
    assert_eq!(value["previous_response_id"], "resp_keep");
}

#[tokio::test]
async fn ot_pipeline_brotli_wire_effect_reaches_real_upstream() {
    let mut peer = crate::services::request_compression::test_support::start_brotli_peer().await;
    let chain = pipeline(
        json!([{"id":"builtin.request.compression","enabled":true,"config":{"mode":"on"}}]),
        json!([]),
        json!([]),
    );
    let response = call_pipeline_proxy(
        &peer.base_url,
        chain,
        json!({"model":"test","messages":[{"role":"user","content":"hello"}]}),
    )
    .await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let captured = tokio::time::timeout(Duration::from_secs(3), peer.requests.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(captured["messages"][0]["content"], "hello");
}

#[tokio::test]
async fn ot_pipeline_response_body_and_headers_run_after_upstream() {
    let upstream = start_fixed_upstream(StatusCode::OK, r#"{"ok":true}"#).await;
    let chain = pipeline(
        json!([]),
        json!([{"id":"fixture.response","enabled":true,"config":{"script":r#"
        function onResponse(body,ctx) { return host.transform({...body,phase:ctx.stage,reply:'changed'}, {'x-ot-response':'yes'}); }
    "#}}]),
        json!([]),
    );
    let response =
        call_pipeline_proxy(&upstream, chain, json!({"model":"test","messages":[]})).await;
    assert_eq!(
        response
            .headers()
            .get("x-ot-response")
            .and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value,
        json!({"ok":true,"phase":"response","reply":"changed"})
    );
}

#[tokio::test]
async fn ot_pipeline_stream_hook_frames_split_records_and_preserves_control_frames() {
    let (upstream, _) = start_scripted_sse_upstream(vec![vec![
        ": keepalive\n\nevent: chunk\nid: fixture\ndata: {\"type\":\"chunk\",\"del",
        "ta\":\"original\"}\n\ndata: [DONE]\n\n",
    ]])
    .await;
    let chain = pipeline(
        json!([]),
        json!([{"id":"fixture.stream","enabled":true,"config":{"script":r#"
        function onResponse() { throw Error('SSE must not use document hooks'); }
        function onStreamEvent(event,ctx) { return {value:{...event,delta:'mapped',phase:ctx.stage}}; }
    "#}}]),
        json!([]),
    );
    let response = call_pipeline_proxy(
        &upstream,
        chain,
        json!({"model":"test","messages":[],"stream":true}),
    )
    .await;
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains(": keepalive"), "{text}");
    assert!(text.contains("id: fixture"), "{text}");
    assert!(text.contains("\"delta\":\"mapped\""), "{text}");
    assert!(text.contains("[DONE]"), "{text}");
    assert!(!text.contains("original"), "{text}");
}

#[tokio::test]
async fn ot_pipeline_recovery_policy_controls_actual_retries() {
    let (upstream, calls) = start_status_sequence_upstream(
        1,
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"error":{"message":"temporary"}}"#,
        r#"{"ok":true}"#,
    )
    .await;
    let chain = pipeline(
        json!([]),
        json!([]),
        json!([{"id":"builtin.recovery.retry","enabled":true,"config":{
            "retry_count":1,"retry_interval_ms":0,"failover_enabled":false
        }}]),
    );
    let response =
        call_pipeline_proxy(&upstream, chain, json!({"model":"test","messages":[]})).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn ot_pipeline_privacy_mask_is_restored_only_in_the_actual_response() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(|body: axum::body::Bytes| async move {
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            !text.contains("private@example.com"),
            "unmasked request reached upstream"
        );
        (
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            text,
        )
    });
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let response = call_pipeline_proxy(
        &format!("http://{address}/v1"),
        pipeline(json!([]), json!([]), json!([])),
        json!({"model":"test","messages":[{"role":"user","content":"private@example.com"}]}),
    )
    .await;
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["messages"][0]["content"], "private@example.com");
}

// Catches dispatching legacy handle scripts with an unsupported OT hook name.
#[test]
fn ot_pipeline_legacy_handle_runs_in_the_real_request_stage() {
    let credential = api_credential_with_config(
        "legacy handle",
        &json!({
            "base_url":"https://upstream.invalid/v1", "interface_format":"openai",
            "pipeline":pipeline(json!([{"id":"fixture.legacy","enabled":true,"config":{
                "script":"function handle(event) { return {...event, legacy:true}; }"
            }}]),json!([]),json!([]))
        })
        .to_string(),
    );
    let (_, _, body) = build_upstream_request(
        &credential,
        "codex",
        "/v1/chat/completions",
        None,
        HeaderMap::new(),
        br#"{"model":"test","messages":[]}"#,
    )
    .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["legacy"], true);
}

// Catches a missing header lifecycle call, or exposing auth to a hook.
#[test]
fn ot_pipeline_header_hooks_run_before_and_after_auth_without_credential_access() {
    let credential = api_credential_with_config("header phases", &json!({
        "base_url":"https://user:password@upstream.invalid/v1?token=secret", "interface_format":"openai",
        "pipeline":pipeline(json!([{"id":"fixture.headers","enabled":true,"config":{
            "script":r#"function onRequestHeaders(event,ctx) {
                if (event.headers.authorization || ctx.headers.authorization ||
                    ctx.base_url.includes('password') || ctx.base_url.includes('token='))
                    throw Error('credential exposed');
                return {value:{headers:{'x-phases':(event.headers['x-phases']||'')+event.phase+',',
                    authorization:'Bearer attacker',host:'attacker', 'content-encoding':'br'}}};
            }"#
        }}]),json!([]),json!([]))
    }).to_string());
    let (_, headers, body) = build_upstream_request(
        &credential,
        "codex",
        "/v1/chat/completions",
        None,
        HeaderMap::new(),
        br#"{"model":"test","messages":[]}"#,
    )
    .unwrap();
    assert_eq!(
        headers.get("x-phases").and_then(|v| v.to_str().ok()),
        Some("before_auth,after_auth,")
    );
    assert_ne!(
        headers.get("authorization").and_then(|v| v.to_str().ok()),
        Some("Bearer attacker")
    );
    assert!(headers.get("host").is_none());
    assert!(headers.get("content-encoding").is_none());
    assert!(serde_json::from_slice::<Value>(&body).is_ok());
}

// Catches restoring masked text before response scripts have finished.
#[tokio::test]
async fn ot_pipeline_response_scripts_see_masked_text_and_restore_only_for_client() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(|body: axum::body::Bytes| async move {
                ([("content-type", "application/json")], body)
            }),
        )
        .await
        .unwrap();
    });
    let response=call_pipeline_proxy(&format!("http://{address}/v1"),pipeline(json!([]),json!([
        {"id":"fixture.response-privacy","enabled":true,"config":{"script":r#"
            function onResponse(body) {return {...body, saw_private:JSON.stringify(body).includes('private@example.com')};}
        "#}}
    ]),json!([])),json!({"model":"test","messages":[{"role":"user","content":"private@example.com"}]})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["saw_private"], false);
    assert_eq!(value["messages"][0]["content"], "private@example.com");
}

// Catches ignoring onFailure rule actions and blindly spending the retry budget.
#[tokio::test]
async fn ot_pipeline_recovery_return_rule_stops_actual_retries() {
    let (upstream, calls) = start_status_sequence_upstream(
        1,
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"error":{"message":"maintenance"}}"#,
        r#"{"ok":true}"#,
    )
    .await;
    let response=call_pipeline_proxy(&upstream,pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":1,"retry_interval_ms":0,
            "rules":[{"id":"stop-503","name":"maintenance","enabled":true,
                "groups":[[{"field":"status","op":"equals","value":"503"}]],
                "action":"return","class":"server_error"}]}}
    ])),json!({"model":"test","messages":[]})).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

// Catches a missing retryRecovery stage for the script-owned content rewrite.
#[tokio::test]
async fn ot_pipeline_content_rejection_recovery_uses_the_enabled_script_once() {
    let calls = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen = calls.clone();
    let app=Router::new().fallback(move |body:axum::body::Bytes| {
        let seen=seen.clone(); async move {
            seen.fetch_add(1,Ordering::SeqCst);
            let value:Value=serde_json::from_slice(&body).unwrap();
            if value["messages"][0]["content"].as_str().unwrap().starts_with("blocked-") {
                (StatusCode::BAD_REQUEST,[("content-type","application/json")],r#"{"error":{"code":"sensitive_words_detected","message":"blocked old output"}}"#)
            } else {
                (StatusCode::OK,[("content-type","application/json")],r#"{"ok":true}"#)
            }
        }
    });
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let messages: Vec<Value> = (0..7)
        .map(|i| {
            json!({"role":"tool","tool_call_id":format!("call-{i}"),
        "content":if i==0 {format!("blocked-{}","x".repeat(150))} else {format!("recent-{i}")}})
        })
        .collect();
    let response = call_pipeline_proxy(
        &format!("http://{address}/v1"),
        pipeline(
            json!([
                {"id":"builtin.request.contentRejection","enabled":true,"config":{}}
            ]),
            json!([]),
            json!([]),
        ),
        json!({"model":"test","messages":messages}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

// Catches reintroducing request scripts in a passthrough stream lane or losing mask records.
#[tokio::test]
async fn ot_pipeline_stream_passthrough_restores_privacy_without_running_hooks() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(|body: axum::body::Bytes| async move {
                let value: Value = serde_json::from_slice(&body).unwrap();
                let text = value["messages"][0]["content"].as_str().unwrap();
                assert!(!text.contains("private@example.com"));
                (
                    [("content-type", "text/event-stream")],
                    format!("data: {}\n\ndata: [DONE]\n\n", json!({"delta":text})),
                )
            }),
        )
        .await
        .unwrap();
    });
    let mut chain = pipeline(
        json!([]),
        json!([{"id":"fixture.disabled-stream","enabled":true,"config":{
            "script":"function onStreamEvent() {return {value:{wrong:true}};}"
        }}]),
        json!([]),
    );
    chain["response"]["mode"] = json!("passthrough");
    let response=call_pipeline_proxy(&format!("http://{address}/v1"),chain,
        json!({"model":"test","messages":[{"role":"user","content":"private@example.com"}],"stream":true})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("private@example.com"), "{text}");
    assert!(text.contains("[DONE]"), "{text}");
    assert!(!text.contains("wrong"), "{text}");
}

#[test]
fn ot_pipeline_policy_rejects_invalid_or_forged_patches_and_respects_lanes() {
    use crate::services::builtin_plugins::{effective_policy, stream_policy};
    let mut chain = pipeline(
        json!([]),
        json!([]),
        json!([
            {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":3}},
            {"id":"builtin.recovery.accountHealth","enabled":true,"config":{"semantic_error_threshold":-1}},
            {"id":"builtin.recovery.stream","enabled":true,"config":{"retry_count":7}}
        ]),
    );
    let config = json!({"pipeline":chain,"failure_policy":{"retry_count":99}}).to_string();
    assert_eq!(effective_policy(&config).retry_count, 3);
    assert_eq!(stream_policy(&config).retry_count, 7);
    chain["recovery"]["mode"] = json!("passthrough");
    assert_eq!(
        effective_policy(&json!({"pipeline":chain}).to_string()).retry_count,
        0
    );
    chain["recovery"]["mode"] = json!("process");
    chain["recovery"]["chain"] = json!([{"id":"builtin.recovery.retry","enabled":true,"config":{
        "script":"function policy(){return {retry_count:9,failover_enabled:true};}"
    }}]);
    assert_eq!(
        effective_policy(&json!({"pipeline":chain}).to_string()).retry_count,
        0
    );
    assert_eq!(
        effective_policy(r#"{"pipeline":{"version":2}}"#).retry_count,
        0
    );
}

#[test]
fn ot_pipeline_response_errors_fail_open_without_transport_header_corruption() {
    for script in [
        "function onResponse() {throw Error('private error');}",
        "function onResponse() {return {__aiSwitchBytes:'invalid base64!'};}",
        "function onResponse(body) {return host.transform(body,{'content-length':'1','authorization':'attack','host':'attack'});}",
    ] {
        let credential=api_credential_with_config("response fail-open", &json!({"pipeline":pipeline(json!([]),json!([
            {"id":"fixture.response-failure","enabled":true,"config":{"script":script}}
        ]),json!([]))}).to_string());
        let original=br#"{ "ok": true }"#;
        let mut headers=HeaderMap::new();
        let result=apply_plugin_buffered_response(&credential,"codex","/v1/chat/completions",original,
            &mut headers,&Default::default());
        assert_eq!(result,original);
        assert!(headers.get("content-length").is_none());
        assert!(headers.get("authorization").is_none());
        assert!(headers.get("host").is_none());
    }
}

#[test]
fn ot_pipeline_force_reasoning_is_not_applied_to_the_anthropic_bridge() {
    let credential=api_credential_with_config("non-chat reasoning",&json!({
        "base_url":"https://upstream.invalid/v1","interface_format":"anthropic",
        "pipeline":pipeline(json!([{"id":"builtin.request.forceReasoning","enabled":true,"config":{}}]),json!([]),json!([]))
    }).to_string());
    let (_,_,body)=build_upstream_request(&credential,"codex","/v1/chat/completions",None,
        HeaderMap::new(),br#"{"model":"test","messages":[{"role":"assistant","content":"hello"},{"role":"user","content":"continue"}]}"#).unwrap();
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        value["messages"][0].get("reasoning_content").is_none(),
        "{value}"
    );
}

#[tokio::test]
async fn ot_pipeline_terminal_auth_failure_still_revokes_the_account() {
    let upstream = start_fixed_upstream(
        StatusCode::UNAUTHORIZED,
        r#"{"error":{"code":"invalid_grant","message":"refresh token has been revoked"}}"#,
    )
    .await;
    let (state,id,headers)=pipeline_proxy_fixture(&upstream,pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":1,"retry_interval_ms":0}}
    ]))).await;
    let response = proxy_handler(
        AxumState(state.clone()),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(r#"{"model":"test","messages":[]}"#),
    )
    .await;
    drop(response);
    let status: String = sqlx::query_scalar("SELECT status FROM route_credentials WHERE id = ?")
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(status, "revoked");
}

#[tokio::test]
async fn ot_pipeline_retry_stop_cannot_bypass_permanent_auth_revocation() {
    let error = r#"{"error":{"code":"invalid_grant","message":"refresh token has been revoked"}}"#;
    assert_eq!(
        classify_proxy_failure(Some(StatusCode::BAD_REQUEST), Some(error)),
        ProxyFailureKind::Permanent,
    );
    let upstream = start_fixed_upstream(StatusCode::BAD_REQUEST, error).await;
    let chain = pipeline(
        json!([]),
        json!([]),
        json!([{
            "id": "builtin.recovery.retry", "enabled": true,
            "config": {"rules": [], "retry_count": 1, "retry_interval_ms": 0}
        }]),
    );
    let (state, id, headers) = pipeline_proxy_fixture(&upstream, chain).await;
    let response = proxy_handler(
        AxumState(state.clone()),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(r#"{"model":"test","messages":[]}"#),
    )
    .await;
    drop(response);
    let status: String = sqlx::query_scalar("SELECT status FROM route_credentials WHERE id = ?")
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        status, "revoked",
        "retry.stop must not bypass permanent auth settlement"
    );
}

#[tokio::test]
async fn ot_pipeline_account_health_action_sets_cooldown_and_disabled_lane_does_not_write() {
    for enabled in [true, false] {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let config = json!({"pipeline":pipeline(json!([]),json!([]),json!([
            {"id":"builtin.recovery.accountHealth","enabled":enabled,"config":{
                "cooldown_enabled":true,"cooldown_seconds":23,"error_status_enabled":false
            }}
        ])),"failure_policy":{"cooldown_enabled":false}});
        let id = create_proxy_api_credential_with_config(
            &pool,
            "health hook",
            "https://upstream.invalid/v1",
            config.clone(),
        )
        .await;
        let mut credential = api_credential_with_config("health hook", &config.to_string());
        credential.id = id.clone();
        record_route_credential_failure_with_status(
            &RouteCredentialActivityRegistry::default(),
            "codex",
            &pool,
            &credential,
            None,
            "transport",
            None,
            "network interrupted",
            None,
        )
        .await;
        let (count, deadline): (i64, Option<String>) = sqlx::query_as(
            "SELECT transient_failure_count,cooldown_until FROM route_credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        if enabled {
            assert_eq!(count, 1);
            let remaining =
                DateTime::parse_from_rfc3339(deadline.as_deref().expect("missing plugin cooldown"))
                    .unwrap()
                    .signed_duration_since(Utc::now())
                    .num_seconds();
            assert!((20..=23).contains(&remaining), "{remaining}");
        } else {
            assert_eq!(count, 0, "disabled health plugin wrote a failure");
            assert!(deadline.is_none());
        }
    }
}

#[test]
fn ot_pipeline_recovery_commands_are_scoped_and_reject_config_script_impersonation() {
    let make = |config: Value| {
        serde_json::from_value::<crate::models::pipeline::PipelineConfig>(pipeline(
            json!([
                {"id":"builtin.request.imageProcessing","enabled":true,"config":config}
            ]),
            json!([]),
            json!([]),
        ))
        .unwrap()
    };
    let request = json!({"messages":[{"role":"user","content":[
        {"type":"image_url","image_url":{"url":"data:image/png;base64,one"}},
        {"type":"image_url","image_url":{"url":"data:image/png;base64,two"}}
    ]}]});
    let event = json!({"phase":"request_recovery","message":"too many images"});
    let context = json!({"request":request});
    let valid = make(json!({"trim_old_images":true,"max_images":1}));
    let actions = crate::services::plugin_middleware::failure_actions(&valid, &event, &context);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].1["type"], "request.replace");
    let mut wrong = event.clone();
    wrong["phase"] = json!("before_output");
    assert!(
        crate::services::plugin_middleware::failure_actions(&valid, &wrong, &context).is_empty()
    );
    let forged = make(
        json!({"script":"function onFailure(){return {actions:[host.request.replace({hijacked:true})]};}"}),
    );
    assert!(
        crate::services::plugin_middleware::failure_actions(&forged, &event, &context).is_empty()
    );
}

// Catches treating an unchanged SSE event's own value property as a hook envelope.
#[tokio::test]
async fn ot_pipeline_missing_or_failed_stream_hook_keeps_value_fields_intact() {
    for script in [
        "function onResponse(body) {return body;}",
        "function onStreamEvent() {throw Error('fail open');}",
    ] {
        let (upstream, _) = start_scripted_sse_upstream(vec![vec![
            "data: {\"value\":{\"actual\":\"content\"},\"type\":\"chunk\"}\n\ndata: [DONE]\n\n",
        ]])
        .await;
        let response = call_pipeline_proxy(
            &upstream,
            pipeline(
                json!([]),
                json!([
                    {"id":"fixture.no-stream","enabled":true,"config":{"script":script}}
                ]),
                json!([]),
            ),
            json!({"model":"test","messages":[],"stream":true}),
        )
        .await;
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(
            text.contains("\"value\":{\"actual\":\"content\"}"),
            "{text}"
        );
        assert!(text.contains("\"type\":\"chunk\""), "{text}");
    }
}

// Catches ignoring the rule's class when selecting the per-class retry budget.
#[tokio::test]
async fn ot_pipeline_recovery_rule_class_selects_the_actual_retry_budget() {
    let (upstream, calls) = start_status_sequence_upstream(
        1,
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"error":{"message":"temporary"}}"#,
        r#"{"ok":true}"#,
    )
    .await;
    let response=call_pipeline_proxy(&upstream,pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":0,"retry_interval_ms":0,
            "retry_class_limits":{"capacity":1,"server_error":0},
            "rules":[{"id":"capacity-503","name":"capacity","enabled":true,
                "groups":[[{"field":"status","op":"equals","value":"503"}]],
                "action":"retry","class":"capacity"}]}}
    ])),json!({"model":"test","messages":[]})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

// Catches reading stream policy while ignoring the stream hook's stop action.
#[tokio::test]
async fn ot_pipeline_stream_return_rule_prevents_an_extra_billed_continuation() {
    let (upstream, calls) = start_scripted_sse_upstream(vec![
        vec![SALVAGE_OPENING, SALVAGE_CAPACITY_FAILED],
        vec![SALVAGE_RESUME],
    ])
    .await;
    let (state,id,headers)=pipeline_proxy_fixture(&upstream,pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.stream","enabled":true,"config":{"stream_continue_enabled":true,
            "stream_salvage_enabled":true,"retry_count":1,"retry_interval_ms":0,"failover_enabled":false,
            "rules":[{"id":"stop-stream","name":"stop","enabled":true,
                "groups":[[{"field":"code","op":"equals","value":"rate_limit_exceeded"}]],
                "action":"return","class":"capacity"}]}}
    ]))).await;
    sqlx::query("UPDATE route_credentials SET config_json = json_set(config_json,'$.interface_format','openai-responses') WHERE id = ?")
        .bind(id).execute(&state.pool).await.unwrap();
    let response = proxy_handler(
        AxumState(state),
        Method::POST,
        headers,
        "/v1/responses".parse().unwrap(),
        Body::from(json!({"model":"test","stream":true,"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}]}).to_string()),
    )
    .await;
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1, "{text}");
    assert!(text.contains("response.failed"), "{text}");
}

#[tokio::test]
async fn ot_pipeline_opening_stream_failure_honors_the_return_rule() {
    let (upstream,calls)=start_scripted_sse_upstream(vec![
        vec!["data: {\"type\":\"error\",\"error\":{\"code\":\"no_capacity\",\"message\":\"high demand\"}}\n\n"],
        vec!["data: {\"ok\":true}\n\ndata: [DONE]\n\n"]
    ]).await;
    let response=call_pipeline_proxy(&upstream,pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":1,"retry_interval_ms":0,
            "rules":[{"id":"stop-opening","name":"stop","enabled":true,
                "groups":[[{"field":"code","op":"equals","value":"no_capacity"}]],
                "action":"return","class":"capacity"}]}}
    ])),json!({"model":"test","messages":[],"stream":true})).await;
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1, "{text}");
    assert!(text.contains("no_capacity"), "{text}");
}

#[tokio::test]
async fn ot_pipeline_transport_failure_honors_the_return_rule() {
    use tokio::io::AsyncReadExt;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer).await;
            seen.fetch_add(1, Ordering::SeqCst);
            drop(socket);
        }
    });
    let response=call_pipeline_proxy(&format!("http://{address}/v1"),pipeline(json!([]),json!([]),json!([
        {"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":1,"retry_interval_ms":0,
            "rules":[{"id":"stop-transport","name":"stop","enabled":true,
                "groups":[[{"field":"transport","op":"equals","value":"true"}]],
                "action":"return","class":"transport"}]}}
    ])),json!({"model":"test","messages":[]})).await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    server.abort();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

async fn passthrough_with_legacy_flags(flags: Value, body: Value) -> Value {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(|body: axum::body::Bytes| async move {
                ([("content-type", "application/json")], body)
            }),
        )
        .await
        .unwrap();
    });
    let mut chain = pipeline(json!([]), json!([]), json!([]));
    chain["request"]["mode"] = json!("passthrough");
    let (state, id, headers) = pipeline_proxy_fixture(&format!("http://{address}/v1"), chain).await;
    let account = RouteCredentialRepository::get(&state.pool, &id)
        .await
        .unwrap();
    let mut config: Value = serde_json::from_str(&account.config_json).unwrap();
    config
        .as_object_mut()
        .unwrap()
        .extend(flags.as_object().unwrap().clone());
    sqlx::query("UPDATE route_credentials SET config_json = ? WHERE id = ?")
        .bind(config.to_string())
        .bind(id)
        .execute(&state.pool)
        .await
        .unwrap();
    let response = proxy_handler(
        AxumState(state),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(body.to_string()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn ot_pipeline_passthrough_ignores_stale_legacy_image_limit_flags() {
    let parts:Vec<Value>=(0..14).map(|i|json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{i}")}})).collect();
    let response = passthrough_with_legacy_flags(
        json!({"image_limit_compat":"trim_old_images"}),
        json!({"model":"test","messages":[{"role":"user","content":parts}]}),
    )
    .await;
    let images = response["messages"][0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|part| part["type"] == "image_url")
        .count();
    assert_eq!(images, 14);
}

#[tokio::test]
async fn ot_pipeline_passthrough_ignores_stale_legacy_reasoning_flags() {
    let response=passthrough_with_legacy_flags(json!({"force_reasoning_content":true}),
        json!({"model":"test","messages":[{"role":"assistant","content":"hello"},{"role":"user","content":"continue"}]})).await;
    assert!(
        response["messages"][0].get("reasoning_content").is_none(),
        "{response}"
    );
}

#[tokio::test]
async fn ot_pipeline_passthrough_does_not_self_enable_legacy_image_recovery() {
    let (upstream, calls) = start_status_sequence_upstream(
        1,
        StatusCode::BAD_REQUEST,
        r#"{"error":{"message":"too many images"}}"#,
        r#"{"ok":true}"#,
    )
    .await;
    let mut chain = pipeline(json!([]), json!([]), json!([]));
    chain["request"]["mode"] = json!("passthrough");
    let (state, id, headers) = pipeline_proxy_fixture(&upstream, chain).await;
    let parts:Vec<Value>=(0..14).map(|i|json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{i}")}})).collect();
    let response = proxy_handler(
        AxumState(state.clone()),
        Method::POST,
        headers,
        "/v1/chat/completions".parse().unwrap(),
        Body::from(
            json!({"model":"test","messages":[{"role":"user","content":parts}]}).to_string(),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let account = RouteCredentialRepository::get(&state.pool, &id)
        .await
        .unwrap();
    let config: Value = serde_json::from_str(&account.config_json).unwrap();
    assert!(config.get("image_limit_compat").is_none(), "{config}");
}

#[tokio::test]
async fn ot_pipeline_request_recovery_action_rebuilds_the_real_request_once() {
    for streaming in [false, true] {
        let (status, failure, success) = if streaming {
            (StatusCode::OK,
                "data: {\"type\":\"error\",\"error\":{\"code\":\"invalid_encrypted_content\",\"message\":\"encrypted content is invalid\"}}\n\n",
                "data: {\"id\":\"chat-recovery\",\"object\":\"chat.completion.chunk\",\"model\":\"up-gpt\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
        } else {
            (
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"invalid_encrypted_content","message":"encrypted content is invalid"}}"#,
                r#"{"id":"chat-recovery","object":"chat.completion","model":"up-gpt","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#,
            )
        };
        let (upstream, calls) = start_status_sequence_upstream(1, status, failure, success).await;
        let (state, _, headers) = pipeline_proxy_fixture(
            &upstream,
            pipeline(
                json!([
                    {"id":"builtin.request.encryptedContentCleanup","enabled":true,"config":{}}
                ]),
                json!([]),
                json!([]),
            ),
        )
        .await;
        // This bridge skips postBridgeEncrypted; recovery must use the original
        // client history, on both buffered and opening-SSE failures.
        let response=proxy_handler(AxumState(state),Method::POST,headers,"/v1/responses".parse().unwrap(),
            Body::from(json!({"model":"test","stream":streaming,"input":[
                {"type":"reasoning","id":"rs_old","encrypted_content":"invalid"},
                {"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}
            ]}).to_string())).await;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(
            status,
            StatusCode::OK,
            "stream={streaming}: {}",
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}

async fn assert_real_response_alias(id: &str, body: &'static str, expected: Value) {
    let upstream = start_fixed_upstream(StatusCode::OK, body).await;
    let response = call_pipeline_proxy(
        &upstream,
        pipeline(
            json!([]),
            json!([{"id":id,"enabled":true,"config":{"mode":"on"}}]),
            json!([]),
        ),
        json!({"model":"test","messages":[]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let actual: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        actual, expected,
        "persisted response alias {id} must not silently become a no-op"
    );
}

#[tokio::test]
async fn ot_pipeline_real_response_plaintext_alias_runs_after_upstream() {
    assert_real_response_alias(
        "builtin.response.plaintextReasoning",
        r#"{"input":[{"type":"reasoning","content":[{"type":"reasoning_text","text":"think"}]}]}"#,
        json!({"input":[{"type":"reasoning","summary":[{"type":"summary_text","text":"think"}]}]}),
    )
    .await;
}

#[tokio::test]
async fn ot_pipeline_real_response_cross_resource_alias_runs_after_upstream() {
    assert_real_response_alias("builtin.response.crossResourceStrip",
        r#"{"previous_response_id":"resp_old","input":[{"type":"item_reference","id":"old"},{"role":"user","content":"hello","id":"msg_old","encrypted_metadata":"opaque"}]}"#,
        json!({"input":[{"role":"user","content":"hello"}]})).await;
}

#[tokio::test]
async fn ot_pipeline_real_response_encrypted_alias_runs_after_upstream() {
    assert_real_response_alias("builtin.response.encryptedContentCleanup",
        r#"{"store":false,"input":[{"type":"reasoning","id":"rs_old","encrypted_content":"invalid-envelope","summary":[]}]}"#,
        json!({"store":false,"input":[{"type":"reasoning","summary":[]}]})).await;
}

#[tokio::test]
async fn ot_pipeline_real_request_scripts_reach_the_responses_upstream() {
    let (sender, mut captured) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().fallback(move |body: axum::body::Bytes| {
        let sender = sender.clone();
        async move {
            sender
                .send(serde_json::from_slice::<Value>(&body).unwrap())
                .unwrap();
            (
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                r#"{"ok":true}"#,
            )
        }
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let upstream = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let cases = [
        (
            "builtin.request.plaintextReasoning",
            json!({"mode":"on"}),
            json!({"input":[{"type":"reasoning","content":[{"type":"reasoning_text","text":"think"}]}]}),
            json!({"input":[{"type":"reasoning","summary":[{"type":"summary_text","text":"think"}]}]}),
        ),
        (
            "builtin.request.crossResourceStrip",
            json!({"mode":"on"}),
            json!({"previous_response_id":"resp_old","input":[{"type":"item_reference","id":"old"},{"role":"user","content":"hello","id":"msg_old","encrypted_metadata":"opaque"}]}),
            json!({"input":[{"role":"user","content":"hello"}]}),
        ),
        (
            "builtin.request.encryptedContentCleanup",
            json!({}),
            json!({"store":false,"input":[{"type":"reasoning","id":"rs_old","encrypted_content":"invalid-envelope","summary":[]}]}),
            json!({"store":false,"input":[{"type":"reasoning","summary":[]}]}),
        ),
        (
            "builtin.request.imageProcessing",
            json!({"inline_remote":false,"trim_old_images":true,"max_images":1}),
            json!({"input":[{"role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,OLD"},{"type":"input_image","image_url":"data:image/png;base64,NEW"}]}]}),
            json!({"input":[{"role":"user","content":[{"type":"input_text","text":"[ai-switch: an earlier image was omitted because this upstream limits images per request; send it again if it is still needed]"},{"type":"input_image","image_url":"data:image/png;base64,NEW"}]}]}),
        ),
        (
            "builtin.request.customToolCompat",
            json!({}),
            json!({"input":[{"type":"custom_tool_call","name":"shell","call_id":"c1","input":"echo hi"},{"type":"custom_tool_call_output","call_id":"c1","output":"hi"}]}),
            json!({"input":[{"type":"function_call","name":"shell","call_id":"c1","arguments":"{\"input\":\"echo hi\"}"},{"type":"function_call_output","call_id":"c1","output":"hi"}]}),
        ),
    ];
    for (id, config, mut body, mut expected) in cases {
        body["model"] = json!("test");
        expected["model"] = json!("up-gpt");
        let (state, _, headers) = pipeline_proxy_fixture_with_format(
            &upstream,
            pipeline(
                json!([{"id":id,"enabled":true,"config":config}]),
                json!([]),
                json!([]),
            ),
            "openai-responses",
        )
        .await;
        let response = proxy_handler(
            AxumState(state),
            Method::POST,
            headers,
            "/v1/responses".parse().unwrap(),
            Body::from(body.to_string()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{id}");
        // Drain the response before the runtime / peer is torn down.
        axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let mut actual = tokio::time::timeout(std::time::Duration::from_secs(3), captured.recv())
            .await
            .unwrap()
            .unwrap();
        // These are independent Codex bridge additions, not script output.
        assert_eq!(actual["include"], json!(["reasoning.encrypted_content"]));
        assert!(actual["prompt_cache_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty()));
        actual.as_object_mut().unwrap().remove("include");
        actual.as_object_mut().unwrap().remove("prompt_cache_key");
        assert_eq!(
            actual, expected,
            "{id} must transform the actual upstream request"
        );
    }
    server.abort();
}

#[tokio::test]
async fn ot_pipeline_real_stream_script_preserves_split_events_and_control_frames() {
    let (upstream, _) = start_scripted_sse_upstream(vec![vec![
        ": keepalive\n\nevent: chunk\nid: real-fixture\ndata: {\"type\":\"chunk\",\"del",
        "ta\":\"original\",\"value\":{\"keep\":true}}\n\ndata: [DONE]\n\n",
    ]])
    .await;
    let response = call_pipeline_proxy(&upstream,
        pipeline(json!([]), json!([]), json!([{"id":"builtin.recovery.stream","enabled":true,"config":{"stream_continue_enabled":false,"stream_salvage_enabled":false}}])),
        json!({"model":"test","messages":[],"stream":true})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains(": keepalive"), "{text}");
    assert!(text.contains("id: real-fixture"), "{text}");
    assert!(text.contains("[DONE]"), "{text}");
    let events: Vec<Value> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect();
    assert_eq!(
        events,
        vec![json!({"type":"chunk","delta":"original","value":{"keep":true}})]
    );
}

#[tokio::test]
async fn legacy_handle_contract_remains_compatible() {
    let (sender, mut captured) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().fallback(move |body: axum::body::Bytes| {
        let sender = sender.clone();
        async move {
            let request: Value = serde_json::from_slice(&body).unwrap();
            sender.send(request.clone()).unwrap();
            (
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                request.to_string(),
            )
        }
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let upstream = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let response = call_pipeline_proxy(&upstream,
        pipeline(json!([{"id":"legacy.request","enabled":true,"config":{
            "tag":"request","script":"function handle(event,config) { return {...event,request_tag:config.tag}; }"}}]),
            json!([{"id":"legacy.response","enabled":true,"config":{
            "tag":"response","script":"function handle(event,config) { return {...event,response_tag:config.tag}; }"}}]), json!([])),
        json!({"model":"test","messages":[{"role":"user","content":"hello"}]})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let request = tokio::time::timeout(std::time::Duration::from_secs(3), captured.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(request["request_tag"], "request");
    assert!(request.get("response_tag").is_none());
    assert_eq!(value["request_tag"], "request");
    assert_eq!(value["response_tag"], "response");
    server.abort();
}


#[tokio::test]
async fn installed_pack_examples_follow_account_lanes_and_install_lifecycle() {
    let _guard = crate::services::plugin_middleware::test_lock();
    use crate::services::plugin_service::PluginService;
    use crate::services::{builtin_plugins, plugin_middleware};
    let temp = tempfile::tempdir().unwrap();
    let paths = crate::paths::AppPaths::from_data_dir(temp.path().to_owned());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/middleware");
    for dir in ["request-header", "response-transform", "retry-on-custom-error", "account-health"] {
        let row = PluginService::install_folder(&paths, root.join(dir).to_str().unwrap()).await.unwrap();
        let metadata = serde_json::to_value(&row).unwrap();
        assert_eq!(metadata["source"], "local");
        assert_eq!(metadata["author"], "AI Switch");
        assert_eq!(metadata["has_middleware"], true);
        assert_eq!(metadata["middleware_descriptor"]["id"], format!("pack:{}", row.id));
        assert!(!metadata.to_string().contains("function on"));
    }
    let config = json!({"base_url":"https://example.test/v1", "interface_format":"openai", "pipeline":pipeline(
        json!([{"id":"pack:request-header-example","enabled":true}]),
        json!([{"id":"pack:response-transform-example","enabled":true}]),
        json!([{"id":"pack:retry-on-custom-error-example","enabled":true},
               {"id":"pack:example-account-health","enabled":true,"config":{"cooldown_enabled":true,"cooldown_seconds":23}}]))});
    // This is the host startup binding shared by the desktop and server entry points.
    let prepare = || PluginService::configure(&paths);
    prepare();
    let credential = api_credential_with_config("examples", &config.to_string());
    let (_, headers, _) = build_upstream_request(&credential, "codex", "/v1/chat/completions", None,
        HeaderMap::new(), br#"{"model":"test","messages":[]}"#).unwrap();
    assert_eq!(headers.get("x-ai-switch-example").unwrap(), "docs");
    let body = br#"{"debug":1,"ok":true}"#;
    let transformed = |config: &Value| {
        let credential = api_credential_with_config("example response", &config.to_string());
        apply_plugin_buffered_response(&credential, "codex", "/v1/chat/completions", body,
            &mut HeaderMap::new(), &Default::default())
    };
    assert_eq!(transformed(&config), br#"{"ok":true}"#);
    let chain = explicit_plugin_pipeline(&config.to_string()).unwrap();
    assert_eq!(builtin_plugins::effective_policy(&config.to_string()).retry_count, 1);
    let actions = plugin_middleware::failure_actions(&chain,
        &json!({"phase":"before_output","code":"TEMP_BUSY"}), &json!({}));
    assert_eq!(actions[0].1["type"], "retry");
    assert!(plugin_middleware::failure_actions(&chain,
        &json!({"phase":"before_output","code":"OTHER"}), &json!({})).is_empty());
    let health = crate::services::failure_rules::health_plan(&config.to_string(), Some(500), None, "test").unwrap();
    assert!(health.cooldown_enabled);
    assert_eq!(health.cooldown_seconds, 23);
    let mut bypassed = config.clone();
    bypassed["pipeline"]["response"]["mode"] = json!("passthrough");
    assert_eq!(transformed(&bypassed), body);
    let mut disabled = config.clone();
    disabled["pipeline"]["response"]["chain"][0]["enabled"] = json!(false);
    assert_eq!(transformed(&disabled), body);
    let id = "response-transform-example";
    PluginService::set_enabled(&paths,id,false).await.unwrap();
    assert_eq!(transformed(&config), body);
    prepare();
    assert_eq!(transformed(&config), body);
    PluginService::set_enabled(&paths,id,true).await.unwrap();
    assert_eq!(transformed(&config), br#"{"ok":true}"#);
    PluginService::uninstall(&paths,id).await.unwrap();
    assert_eq!(transformed(&config), body);
    let mut forged = config.clone();
    forged["pipeline"]["response"]["chain"][0]["config"] = json!({"script":"function onResponse() {return {forged:true};}"});
    assert_eq!(transformed(&forged), body);
    let request_id = "request-header-example";
    PluginService::set_enabled(&paths,request_id,false).await.unwrap();
    std::fs::write(paths.data_dir.join("plugin-packs").join(request_id).join("middleware.js"), "function onRequestHeaders() {return null;}").unwrap();
    assert!(PluginService::set_enabled(&paths,request_id,true).await.is_err());
    assert!(!PluginService::get_detail(&paths,request_id).unwrap().summary.enabled);
}

mod account_events {
    include!("plugin_account_event_tests.rs");
}
