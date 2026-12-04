//! Behavioral fixtures for the shipped scripts, not handwritten replacement hooks.
use super::*;
use crate::services::{plugin_host, plugin_js_host};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::collections::BTreeSet;

struct HookFixture {
    id: &'static str,
    hook: &'static str,
    body: Value,
    context: Value,
    config: Value,
    expected: Value,
}

fn fixture(
    id: &'static str,
    hook: &'static str,
    body: Value,
    context: Value,
    config: Value,
    expected: Value,
) -> HookFixture {
    HookFixture {
        id,
        hook,
        body,
        context,
        config,
        expected,
    }
}

fn image_body() -> Value {
    json!({"messages":[{"role":"user","content":[
        {"type":"image_url","image_url":{"url":"data:image/png;base64,OLD"}},
        {"type":"image_url","image_url":{"url":"data:image/png;base64,NEW"}}
    ]}]})
}

fn trimmed_image_body() -> Value {
    json!({"messages":[{"role":"user","content":[
        {"type":"text","text":"[ai-switch: an earlier image was omitted because this upstream limits images per request; send it again if it is still needed]"},
        {"type":"image_url","image_url":{"url":"data:image/png;base64,NEW"}}
    ]}]})
}

fn encrypted_body() -> Value {
    json!({"store":false,"input":[
        {"type":"reasoning","id":"rs_old","encrypted_content":"invalid-envelope","summary":[]},
        {"role":"user","content":"hello"}
    ]})
}

fn cleaned_encrypted_body() -> Value {
    json!({"store":false,"input":[
        {"type":"reasoning","summary":[]},
        {"role":"user","content":"hello"}
    ]})
}

fn hook_fixtures() -> Vec<HookFixture> {
    let raw = json!({"model":"test","messages":[{"role":"user","content":"compress me"}]});
    let mut old_tools = vec![json!({"role":"tool","content":"x".repeat(129)})];
    old_tools.extend((0..6).map(|i| json!({"role":"tool","content":format!("recent {i}")})));
    let mut elided_tools = old_tools.clone();
    elided_tools[0] = json!({"role":"tool","content":"[ai-switch: older tool output omitted after upstream content filter; re-run the command if needed]"});
    let stream_event = json!({"type":"response.output_text.delta","delta":"hello","value":{"not_an_envelope":true}});
    vec![
        fixture(
            "builtin.request.compression",
            "onRequest",
            raw.clone(),
            json!({"stage":"wire","base_url":"https://upstream.invalid/v1/chat/completions",
                "headers":{"content-type":"application/json"},"rawBodyBase64":STANDARD.encode(raw.to_string())}),
            json!({"mode":"on"}),
            raw,
        ),
        fixture(
            "builtin.request.requestHeaders",
            "onRequestHeaders",
            json!({"phase":"after_auth","headers":{"x-remove":"old","user-agent":"old"}}),
            json!({}),
            json!({"user_agent":"fixture/1","headers":[
                {"name":"x-set","value":"fixture","operation":"set"},
                {"name":"x-remove","operation":"remove"},
                {"name":"authorization","value":"not-allowed","operation":"set"},
                {"name":"content-length","value":"999","operation":"set"}]}),
            json!({"value":{"headers":{"x-set":"fixture","x-remove":null,"user-agent":"fixture/1"}}}),
        ),
        fixture(
            "builtin.request.imageProcessing",
            "onRequest",
            image_body(),
            json!({"stage":"imageLimit"}),
            json!({"inline_remote":false,"trim_old_images":true,"max_images":1}),
            trimmed_image_body(),
        ),
        fixture(
            "builtin.request.imageProcessing",
            "onFailure",
            json!({"phase":"request_recovery","message":"too many images"}),
            json!({"request":image_body()}),
            json!({"trim_old_images":true,"max_images":1}),
            json!({"actions":[{"type":"request.replace","body":trimmed_image_body()}]}),
        ),
        fixture(
            "builtin.request.contentRejection",
            "onRequest",
            json!({"messages":old_tools}),
            json!({"stage":"retryRecovery"}),
            json!({}),
            json!({"messages":elided_tools}),
        ),
        fixture(
            "builtin.request.forceReasoning",
            "onRequest",
            json!({"messages":[{"role":"assistant","reasoning":"think","content":"answer"},
                {"role":"assistant","tool_calls":[]},{"role":"user","content":"next"}]}),
            json!({}),
            json!({}),
            json!({"messages":[{"role":"assistant","reasoning":"think","reasoning_content":"think","content":"answer"},
                {"role":"assistant","tool_calls":[],"reasoning_content":"tool call"},{"role":"user","content":"next"}]}),
        ),
        fixture(
            "builtin.request.turnReminder",
            "onRequest",
            json!({"input":"hello"}),
            json!({"dialect":"openai-responses"}),
            json!({"text":"fixture reminder"}),
            json!({"input":"hello\n\nfixture reminder"}),
        ),
        fixture(
            "builtin.request.customToolCompat",
            "onRequest",
            json!({"tools":[{"type":"custom","name":"shell","description":"Run shell"}],"input":[
                {"type":"custom_tool_call","call_id":"c1","name":"shell","input":"echo hi"},
                {"type":"custom_tool_call_output","call_id":"c1","output":"hi"}]}),
            json!({}),
            json!({}),
            json!({"tools":[{"type":"function","name":"shell","description":"Run shell","parameters":{
                "type":"object","properties":{"input":{"type":"string","description":"Raw string input for the original custom tool. Preserve formatting exactly and follow the original tool definition embedded in the description."}},
                "required":["input"],"additionalProperties":false}}],"input":[
                {"type":"function_call","call_id":"c1","name":"shell","arguments":"{\"input\":\"echo hi\"}"},
                {"type":"function_call_output","call_id":"c1","output":"hi"}]}),
        ),
        fixture(
            "builtin.request.plaintextReasoning",
            "onRequest",
            json!({"input":[{"type":"reasoning","content":[{"type":"reasoning_text","text":"think"}],"summary":[]}]}),
            json!({}),
            json!({"mode":"on"}),
            json!({"input":[{"type":"reasoning","summary":[{"type":"summary_text","text":"think"}]}]}),
        ),
        fixture(
            "builtin.request.crossResourceStrip",
            "onRequest",
            json!({"previous_response_id":"resp_old","input":[{"type":"item_reference","id":"gone"},
                {"role":"user","content":"hello","id":"msg_old","encrypted_metadata":"opaque"}]}),
            json!({}),
            json!({"mode":"on"}),
            json!({"input":[{"role":"user","content":"hello"}]}),
        ),
        fixture(
            "builtin.request.encryptedContentCleanup",
            "onRequest",
            encrypted_body(),
            json!({}),
            json!({"aggressive_strip":false}),
            cleaned_encrypted_body(),
        ),
        fixture(
            "builtin.request.encryptedContentCleanup",
            "onFailure",
            json!({"phase":"request_recovery","code":"invalid_encrypted_content"}),
            json!({"request":encrypted_body()}),
            json!({"aggressive_strip":false}),
            json!({"actions":[{"type":"request.replace","body":cleaned_encrypted_body()}]}),
        ),
        fixture(
            "builtin.recovery.retry",
            "policy",
            json!({}),
            json!({"domain":"request"}),
            json!({"retry_count":3,"retry_interval_ms":0,"failover_enabled":false}),
            json!({"retry_count":3,"retry_interval_ms":0,"max_retry_elapsed_seconds":0,
                "capacity_retry_interval_ms":0,"failover_enabled":false,"stream_prelude_wait_ms":60000}),
        ),
        fixture(
            "builtin.recovery.retry",
            "onFailure",
            json!({"phase":"before_output","status":503,"message":"busy"}),
            json!({}),
            json!({"rules":[{"id":"fixture-server","name":"Retry server","enabled":true,
                "groups":[[{"field":"status","op":"equals","value":"503"}]],
                "exclude":[],"action":"retry","class":"server_error"}]}),
            json!({"actions":[{"type":"retry","action":"retry","rule_id":"fixture-server","rule_name":"Retry server",
                "class":"server_error","observed":{"status":503,"code":null,"type":null,"message":"busy","transport":false}}]}),
        ),
        fixture(
            "builtin.recovery.stream",
            "policy",
            json!({}),
            json!({"domain":"stream"}),
            json!({"stream_continue_max":3,"stream_salvage_enabled":false,"retry_count":1,
                "retry_interval_ms":0,"failover_enabled":false}),
            json!({"stream_continue_enabled":true,"stream_continue_max":3,"stream_salvage_enabled":false,
                "retry_count":1,"retry_interval_ms":0,"max_retry_elapsed_seconds":60,"failover_enabled":false}),
        ),
        fixture(
            "builtin.recovery.stream",
            "onFailure",
            json!({"phase":"stream","transport":true}),
            json!({}),
            json!({"stream_continue_enabled":true}),
            json!({"actions":[{"type":"continue","class":"transport"}]}),
        ),
        fixture(
            "builtin.recovery.stream",
            "onStreamEvent",
            stream_event.clone(),
            json!({}),
            json!({}),
            json!({"value":stream_event}),
        ),
        fixture(
            "builtin.recovery.accountHealth",
            "policy",
            json!({}),
            json!({"domain":"request"}),
            json!({"cooldown_enabled":true,"cooldown_seconds":23,"semantic_error_threshold":4,"error_status_enabled":false}),
            json!({"cooldown_enabled":true,"cooldown_seconds":23,"semantic_error_threshold":4,"error_status_enabled":false}),
        ),
        fixture(
            "builtin.recovery.accountHealth",
            "onFailure",
            json!({"phase":"account_failure"}),
            json!({}),
            json!({"cooldown_enabled":true,"cooldown_seconds":23,"semantic_error_threshold":4,"error_status_enabled":false}),
            json!({"actions":[{"type":"account.failure","cooldown_seconds":23,"threshold":4,"error_status_enabled":false}]}),
        ),
    ]
}

#[test]
fn real_scripts_all_embedded_sources_load_and_manifest_hooks_are_callable() {
    for (id, source) in embedded_sources() {
        let runtime = rquickjs::Runtime::new().unwrap();
        runtime.set_memory_limit(64 * 1024 * 1024);
        runtime.set_max_stack_size(256 * 1024);
        let context = rquickjs::Context::full(&runtime).unwrap();
        context.with(|ctx| {
            ctx.eval::<(), _>(source)
                .unwrap_or_else(|e| panic!("{id} does not load: {e}"));
            let hooks = get(id).and_then(|d| d.hooks).unwrap_or_else(|| {
                vec![if id.starts_with("builtin.schedule.") {
                    "policy"
                } else {
                    "onRequest"
                }
                .into()]
            });
            for hook in hooks {
                let callable = ctx
                    .eval::<bool, _>(format!("typeof globalThis[{}] === 'function'", json!(hook)))
                    .unwrap();
                assert!(callable, "{id} declares a missing {hook}");
            }
        });
    }
}

#[test]
fn real_scripts_every_manifest_hook_has_a_behavioral_fixture() {
    let fixtures = hook_fixtures();
    let covered: BTreeSet<_> = fixtures
        .iter()
        .map(|f| (f.id.to_string(), f.hook.to_string()))
        .collect();
    let declared: BTreeSet<_> = list()
        .into_iter()
        .flat_map(|d| {
            d.hooks
                .unwrap_or_default()
                .into_iter()
                .map(move |hook| (d.id.clone(), hook))
        })
        .collect();
    assert_eq!(
        covered.len(),
        fixtures.len(),
        "duplicate fixture leaves a declared hook untested"
    );
    assert_eq!(
        covered, declared,
        "every manifest hook needs a real script fixture"
    );
    for f in fixtures {
        let descriptor = get(f.id).unwrap();
        let mut config = descriptor.defaults;
        config.extend(f.config.as_object().unwrap().clone());
        let result = plugin_js_host::execute_ot_hook_with_capabilities(
            embedded_script(f.id).unwrap(),
            f.hook,
            &f.body,
            &f.context,
            &Value::Object(config),
            f.id,
            &descriptor.capabilities.unwrap_or_default(),
        )
        .unwrap_or_else(|e| panic!("{}::{} failed: {e}", f.id, f.hook));
        assert_eq!(result.body, f.expected, "{}::{} body", f.id, f.hook);
        if f.id == "builtin.request.compression" {
            let compressed = result
                .bytes
                .expect("compression must produce wire bytes, not just echo input");
            let mut reader = brotli::Decompressor::new(compressed.as_slice(), 4096);
            let mut decoded = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut decoded).unwrap();
            assert_eq!(decoded, f.body.to_string().as_bytes());
            assert_eq!(
                result.headers,
                vec![
                    ("content-encoding".into(), Some("br".into())),
                    ("content-length".into(), None)
                ]
            );
        } else {
            assert!(
                result.bytes.is_none(),
                "{}::{} unexpected wire bytes",
                f.id,
                f.hook
            );
            assert!(
                result.headers.is_empty(),
                "{}::{} unexpected wire headers",
                f.id,
                f.hook
            );
        }
    }
}

#[test]
fn real_scripts_native_middleware_preserves_validated_effects_without_js() {
    let body = json!({"original":"still available"});
    let allowed = plugin_host::invoke(
        "native.fixture",
        "request.transform",
        &body,
        &json!({"capabilities":["log","metrics.read"]}),
        &json!({"action":"continue","effects":[{"action":"log","target":"native fixture"},{"action":"metrics.read"}]}),
    );
    assert_eq!(allowed.value, body);
    assert_eq!(
        serde_json::to_value(allowed.effects).unwrap(),
        json!([{"action":"log","target":"native fixture"},{"action":"metrics.read","target":""}])
    );
    let denied = plugin_host::invoke(
        "native.fixture.denied",
        "request.transform",
        &body,
        &json!({"capabilities":["log"]}),
        &json!({"action":"continue","effects":[{"action":"credentials.read","target":"forbidden"}]}),
    );
    assert_eq!(denied.value, Value::Null);
    assert!(denied.effects.is_empty());
}

#[test]
fn policy_hook_ignores_missing_and_invalid_results() {
    use crate::services::plugin_middleware;
    let body = json!({"unchanged":true});
    let missing = plugin_js_host::execute_ot_hook(
        "var noPolicy = true;",
        "policy",
        &body,
        &json!({}),
        &json!({}),
    )
    .unwrap();
    assert_eq!(missing.body, body);
    for returned in ["[]", "false", "42", "'not an object'"] {
        let source = format!("function policy() {{ return {returned}; }}");
        assert!(
            plugin_js_host::execute_ot_hook(&source, "policy", &body, &json!({}), &json!({}))
                .is_err()
        );
        assert!(plugin_middleware::policy_hook(
            "builtin.recovery.retry",
            &json!({"script":source}),
            &json!({"domain":"request"})
        )
        .is_none());
    }
    let invalid_config = json!({"pipeline":{"version":2,
        "request":{"mode":"process","chain":[]},"response":{"mode":"process","chain":[]},
        "recovery":{"mode":"process","chain":[{"id":"builtin.recovery.retry","enabled":true,"config":{"retry_count":"invalid"}}]}}});
    let policy = effective_policy(&invalid_config.to_string());
    assert_eq!(policy.retry_count, 0);
    assert!(!policy.failover_enabled);
    assert!(!policy.cooldown_enabled);
    assert!(!policy.stream_continue_enabled);
}

#[test]
fn middleware_hook_fails_open_without_mutating_body() {
    use crate::services::plugin_middleware;
    let body = br#"{ "keep" : true, "value" : "original" }"#;
    for (hook, stage, lane) in [
        ("onRequest", "perAttempt", "request"),
        ("onResponse", "response", "response"),
    ] {
        for failure in [
            "throw Error('private payload')",
            "while (true) {}",
            "var cyclic={}; cyclic.self=cyclic; return cyclic",
            "return {__aiSwitchBytes:'not base64!'}",
        ] {
            let script = format!("function {hook}(body) {{ body.keep=false; {failure}; }}");
            let mut pipeline = json!({"version":2,"request":{"mode":"process","chain":[]},"response":{"mode":"process","chain":[]}});
            pipeline[lane]["chain"] =
                json!([{"id":"fixture.fail-open","enabled":true,"config":{"script":script}}]);
            let config = serde_json::from_value(pipeline).unwrap();
            let result = plugin_middleware::apply_chain(&config, body, stage, &json!({}));
            assert_eq!(result.bytes, body, "{hook}: {failure}");
            assert!(result.headers.is_empty(), "{hook}: {failure}");
        }
    }
}

#[test]
fn hook_effects_are_scoped_to_supported_stages() {
    let body = json!({"keep":true});
    let script = r#"
        function onRequest() { return {__aiSwitchBytes:'AQID',__aiSwitchHeaders:{'x-request-only':'yes'}}; }
        function onResponse(body) { return body; }
    "#;
    let request =
        plugin_js_host::execute_ot_hook(script, "onRequest", &body, &json!({}), &json!({}))
            .unwrap();
    assert_eq!(request.bytes, Some(vec![1, 2, 3]));
    assert_eq!(
        request.headers,
        vec![("x-request-only".into(), Some("yes".into()))]
    );
    let response =
        plugin_js_host::execute_ot_hook(script, "onResponse", &body, &json!({}), &json!({}))
            .unwrap();
    assert_eq!(response.body, body);
    assert!(response.bytes.is_none());
    assert!(response.headers.is_empty());
    for hook in ["policy", "onStreamEvent", "onFailure"] {
        let source = format!("function {hook}() {{ return {{__aiSwitchBytes:'AQID',__aiSwitchHeaders:{{'x-forbidden':'yes'}}}}; }}");
        assert!(
            plugin_js_host::execute_ot_hook(&source, hook, &body, &json!({}), &json!({})).is_err(),
            "{hook}"
        );
    }
}

#[test]
fn real_scripts_legacy_schedule_sources_still_emit_policy_patches() {
    for (id, config, expected) in [
        (
            "builtin.schedule.retry",
            json!({"retry_count":4,"retry_interval_ms":15,"max_retry_elapsed_seconds":40,"capacity_retry_interval_ms":25}),
            json!({"retry_count":4,"retry_interval_ms":15,"max_retry_elapsed_seconds":40,"capacity_retry_interval_ms":25}),
        ),
        (
            "builtin.schedule.semanticThreshold",
            json!({"value":3}),
            json!({"semantic_error_threshold":3}),
        ),
        (
            "builtin.schedule.cooldown",
            json!({"seconds":17}),
            json!({"cooldown_enabled":true,"cooldown_seconds":17}),
        ),
        (
            "builtin.schedule.errorStatus",
            json!({}),
            json!({"error_status_enabled":true}),
        ),
        (
            "builtin.schedule.streamPrelude",
            json!({"ms":321}),
            json!({"stream_prelude_wait_ms":321}),
        ),
        (
            "builtin.schedule.streamSalvage",
            json!({}),
            json!({"stream_salvage_enabled":true}),
        ),
        (
            "builtin.schedule.streamContinue",
            json!({"max":4}),
            json!({"stream_continue_enabled":true,"stream_continue_max":4}),
        ),
        (
            "builtin.schedule.failover",
            json!({}),
            json!({"failover_enabled":true}),
        ),
    ] {
        let result = plugin_js_host::execute_ot_hook(
            embedded_script(id).unwrap(),
            "policy",
            &json!({}),
            &json!({}),
            &config,
        )
        .unwrap();
        assert_eq!(result.body, expected, "{id}");
    }
}

#[test]
fn real_scripts_legacy_image_ids_keep_their_runtime_contract_without_ui_resave() {
    use crate::services::plugin_middleware;
    for id in [
        "builtin.request.imageLimit",
        "builtin.request.inlineRemoteImages",
    ] {
        let pipeline: PipelineConfig = serde_json::from_value(json!({"version":2,
            "request":{"mode":"process","chain":[{"id":id,"enabled":true,"config":{}}]},
            "response":{"mode":"process","chain":[]}}))
        .unwrap();
        validate(&pipeline).unwrap_or_else(|e| panic!("persisted {id} rejected: {e}"));
        if id.ends_with("imageLimit") {
            let mut parts =
                vec![json!({"type":"image_url","image_url":{"url":"data:image/png;base64,OLD"}})];
            parts.extend((0..10).map(
                |_| json!({"type":"image_url","image_url":{"url":"data:image/png;base64,NEW"}}),
            ));
            let body = json!({"messages":[{"role":"user","content":parts}]});
            let result = plugin_middleware::apply_chain(
                &pipeline,
                body.to_string().as_bytes(),
                "imageLimit",
                &json!({}),
            );
            let actual: Value = serde_json::from_slice(&result.bytes).unwrap();
            assert_eq!(
                actual["messages"][0]["content"][0],
                json!({"type":"text","text":"[ai-switch: an earlier image was omitted because this upstream limits images per request; send it again if it is still needed]"})
            );
            assert_eq!(
                &actual["messages"][0]["content"].as_array().unwrap()[1..],
                &body["messages"][0]["content"].as_array().unwrap()[1..]
            );
        }
    }
}
