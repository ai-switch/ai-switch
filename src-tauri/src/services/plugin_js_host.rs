//! Restricted QuickJS hook host. Scripts run with a stack limit, a wall-clock
//! interrupt, memory limits and a bounded legacy effect queue. OT host APIs
//! are explicitly granted from trusted descriptors; no filesystem, process,
//! credential or arbitrary network API exists in the sandbox.

use super::plugin_actions::{self, HostEffect};
use super::plugin_host::HookOutcome;
use base64::Engine as _;
use rquickjs::{Context, Function, Object, Runtime};
use serde_json::{json, Value};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const JS_MEMORY_LIMIT: usize = 64 * 1024 * 1024;

pub const HOOK_TIMEOUT: Duration = Duration::from_millis(50);

/// JS has a 50ms execution budget. Only the bounded native image download
/// suspends that clock; codec work and JS loops continue to consume it.
struct HookClock(Mutex<Instant>);

impl HookClock {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Instant::now() + HOOK_TIMEOUT)))
    }

    fn expired(&self) -> bool {
        self.0
            .lock()
            .map_or(true, |deadline| Instant::now() >= *deadline)
    }

    fn waiting<T>(&self, operation: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let result = operation();
        if let Ok(mut deadline) = self.0.lock() {
            *deadline += started.elapsed();
        }
        result
    }
}

#[derive(Clone)]
struct HostAccess {
    active: Arc<AtomicBool>,
    plugin_id: Arc<str>,
    capabilities: Arc<[String]>,
    remaining_calls: Arc<Mutex<usize>>,
}

impl HostAccess {
    fn new(plugin_id: &str, capabilities: &[String]) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            plugin_id: Arc::from(plugin_id),
            capabilities: Arc::from(capabilities),
            remaining_calls: Arc::new(Mutex::new(plugin_actions::MAX_EFFECTS_PER_HOOK)),
        }
    }

    fn rejected(&self, capability: &'static str, reason: &'static str) {
        super::plugin_host::record_host_diagnostic(&self.plugin_id, capability, reason);
    }

    fn permits(&self, capability: &'static str) -> bool {
        // Each invocation evaluates top-level JS again. Initialization must not
        // perform I/O, record diagnostics or consume the hook's call budget.
        if !self.active.load(Ordering::Relaxed) {
            return false;
        }
        if !super::plugin_contract::host_capability_allowed(&self.capabilities, capability) {
            self.rejected(capability, "capability not granted");
            return false;
        }
        // A mutex keeps the shared call budget compatible with older Rust
        // toolchains, without depending on the renamed Atomic::try_update API.
        let within_limit = self.remaining_calls.lock().is_ok_and(|mut remaining| {
            if *remaining == 0 {
                return false;
            }
            *remaining -= 1;
            true
        });
        if !within_limit {
            self.rejected(capability, "host call limit exceeded");
            return false;
        }
        true
    }

    fn result<T>(&self, capability: &'static str, result: Option<T>) -> Option<T> {
        if result.is_none() {
            self.rejected(capability, "host operation rejected or failed");
        }
        result
    }
}

fn js_literal(value: &Value) -> Result<String, String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    serde_json::to_string(&text).map_err(|error| error.to_string())
}

/// Run a middleware script. The script must define `handle(event, config, host)`.
pub fn execute_script(
    script: &str,
    hook: &str,
    event: &Value,
    config: &Value,
) -> Result<HookOutcome, String> {
    if script.len() > plugin_actions::MAX_SCRIPT_BYTES {
        return Err("middleware script exceeds 256 KiB".to_string());
    }
    if !super::plugin_contract::stage_matches(hook, hook.split('.').next().unwrap_or(hook)) {
        return Err(format!("hook {hook} is not allowed"));
    }
    let runtime = Runtime::new().map_err(|error| format!("JS runtime unavailable: {error}"))?;
    runtime.set_memory_limit(JS_MEMORY_LIMIT);
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + HOOK_TIMEOUT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context =
        Context::full(&runtime).map_err(|error| format!("JS context unavailable: {error}"))?;

    let event_literal = js_literal(event)?;
    let config_literal = js_literal(config)?;
    let wrapped = format!(
        "const __event = JSON.parse({event_literal});\n\
         const __config = JSON.parse({config_literal});\n\
         const __effects = [];\n\
         const host = {{ log: (message) => {{ if (__effects.length < {max}) __effects.push({{action:'log', target:String(message)}}); }} }};\n\
         {script}\n\
         const __result = (typeof handle === 'function') ? handle(__event, __config, host) : __event;\n\
         JSON.stringify({{ value: __result === undefined ? null : __result, effects: __effects }});",
        max = plugin_actions::MAX_EFFECTS_PER_HOOK,
    );

    let output: String = context
        .with(|ctx| ctx.eval(wrapped))
        .map_err(|error| format!("middleware script failed: {error}"))?;
    let parsed: Value = serde_json::from_str(&output)
        .map_err(|error| format!("middleware returned invalid JSON: {error}"))?;
    let effects: Vec<HostEffect> =
        serde_json::from_value(parsed.get("effects").cloned().unwrap_or(json!([])))
            .map_err(|error| format!("invalid middleware effects: {error}"))?;
    let capabilities: Vec<String> = config
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    plugin_actions::validate_effects(&effects, &capabilities)
        .map_err(|error| format!("effect rejected: {error}"))?;
    Ok(HookOutcome {
        value: parsed.get("value").cloned().unwrap_or(Value::Null),
        effects,
        bytes: None,
        headers: Vec::new(),
    })
}

/// Result of running one OT-compatible request, response, stream or policy hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtHookResult {
    pub body: Value,
    pub bytes: Option<Vec<u8>>,
    pub headers: Vec<(String, Option<String>)>,
}

fn ot_context(context: &Value, config: &Value) -> Result<String, String> {
    let mut value = context.as_object().cloned().unwrap_or_default();
    value.insert("config".to_string(), config.clone());
    serde_json::to_string(&Value::Object(value)).map_err(|error| error.to_string())
}

fn parse_ot_result(hook: &str, original: &Value, result: Value) -> Result<OtHookResult, String> {
    let kind = super::plugin_contract::ot_hook_kind(hook)
        .ok_or_else(|| format!("unsupported OT hook: {hook}"))?;
    if matches!(kind, super::plugin_contract::OtHookKind::Policy) && !result.is_object() {
        return Err("policy hook must return a JSON object".to_string());
    }

    let transform = matches!(
        kind,
        super::plugin_contract::OtHookKind::Request | super::plugin_contract::OtHookKind::Response
    );
    let mut body = result;
    let mut bytes = None;
    let mut headers = Vec::new();

    if transform && body.get("actions").is_some() {
        return Err("lifecycle actions are not body transforms".into());
    }
    if body.get("__middlewareResult").and_then(Value::as_bool) == Some(true) {
        if !transform {
            return Err("transform envelopes require a body hook".into());
        }
        if let Some(patch) = body.get("headers") {
            let patch = patch
                .as_object()
                .ok_or("transform headers must be an object")?;
            for (name, value) in patch {
                let value = match value {
                    Value::Null => None,
                    Value::String(value) => Some(value.clone()),
                    _ => return Err("transform header values must be strings or null".into()),
                };
                headers.push((name.clone(), value));
            }
        }
        body = body
            .get("body")
            .cloned()
            .unwrap_or_else(|| original.clone());
    }

    if let Some(object) = body.as_object() {
        if object.contains_key("__aiSwitchBytes") || object.contains_key("__aiSwitchHeaders") {
            if !transform {
                return Err(format!("wire effects are not allowed in {hook}"));
            }
            if let Some(encoded) = object.get("__aiSwitchBytes") {
                let encoded = encoded
                    .as_str()
                    .ok_or_else(|| "__aiSwitchBytes must be a base64 string".to_string())?;
                bytes = Some(
                    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
                        .map_err(|error| format!("invalid __aiSwitchBytes: {error}"))?,
                );
            }
            if let Some(raw_headers) = object.get("__aiSwitchHeaders") {
                let raw_headers = raw_headers
                    .as_object()
                    .ok_or_else(|| "__aiSwitchHeaders must be an object".to_string())?;
                for (name, value) in raw_headers {
                    let value = match value {
                        Value::Null => None,
                        Value::String(value) => Some(value.clone()),
                        _ => return Err(format!("header mutation {name} must be string or null")),
                    };
                    headers.push((name.clone(), value));
                }
            }
            body = original.clone();
        }
    }

    Ok(OtHookResult {
        body,
        bytes,
        headers,
    })
}

fn bind_ot_host(
    ctx: &rquickjs::Ctx<'_>,
    access: HostAccess,
    clock: Arc<HookClock>,
    fetch_image: fn(String) -> Option<String>,
) -> rquickjs::Result<()> {
    let host = Object::new(ctx.clone())?;
    let compress_access = access.clone();
    host.set(
        "compressBrotli",
        Function::new(ctx.clone(), move |encoded: String| {
            if !compress_access.permits("codec.brotli") {
                return "null".to_string();
            }
            compress_access
                .result("codec.brotli", host_compress_brotli(&encoded))
                .unwrap_or_else(|| "null".to_string())
        })?,
    )?;
    let decompress_access = access.clone();
    host.set(
        "decompressBrotli",
        Function::new(ctx.clone(), move |encoded: String| {
            if !decompress_access.permits("codec.brotli") {
                return "null".to_string();
            }
            decompress_access
                .result("codec.brotli", host_decompress_brotli(&encoded))
                .unwrap_or_else(|| "null".to_string())
        })?,
    )?;
    let image_access = access.clone();
    host.set(
        "fetchAsDataUrl",
        Function::new(ctx.clone(), move |url: String| -> Option<String> {
            if !image_access.permits("network.image") {
                return None;
            }
            if clock.expired() {
                image_access.rejected("network.image", "execution budget exceeded");
                return None;
            }
            image_access.result("network.image", clock.waiting(|| fetch_image(url)))
        })?,
    )?;
    let rules_access = access.clone();
    host.set(
        "matchRules",
        Function::new(ctx.clone(), move |rules: String, event: String| -> String {
            if !rules_access.permits("policy.configure") {
                return "{}".to_string();
            }
            rules_access
                .result("policy.configure", host_match_rules(&rules, &event))
                .unwrap_or_else(|| "{}".to_string())
        })?,
    )?;
    host.set(
        "log",
        Function::new(ctx.clone(), move |level: String, message: String| {
            if access.permits("diagnostics.log") {
                super::plugin_host::log(&access.plugin_id, &level, &message);
            }
        })?,
    )?;
    ctx.globals().set("__host", host)?;
    Ok(())
}

/// Check syntax in a separate time- and memory-limited context, without host capabilities.
pub(super) fn validate_package(bytes: &[u8], provider: bool) -> Result<(), String> {
    let script = std::str::from_utf8(bytes).map_err(|_| "invalid script encoding")?;
    if script.trim().is_empty() || bytes.len() > plugin_actions::MAX_SCRIPT_BYTES { return Err("invalid script length".into()); }
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(JS_MEMORY_LIMIT);
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + Duration::from_millis(200);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        if provider {
            // Bind the same inactive API as runtime initialization. Validation
            // never activates it and cannot reach a network implementation.
            bind_ot_host(&ctx, HostAccess::new("", &[]), HookClock::new(), |_| None)?;
        }
        ctx.eval::<(), _>(include_str!("builtin_plugins/scripts/sdk.js"))?;
        ctx.eval::<(), _>(format!("(function(){{'use strict';\n{script}\n}})();"))
    }).map_err(|e| e.to_string())
}

/// Execute an OT middleware hook in an isolated, time-bounded QuickJS context.
/// Missing hooks and null/undefined returns are no-ops; script errors are
/// returned to the caller so the host can preserve the original value.
pub fn execute_ot_hook(
    script: &str,
    hook: &str,
    body: &Value,
    context: &Value,
    config: &Value,
) -> Result<OtHookResult, String> {
    execute_ot_hook_with_capabilities(script, hook, body, context, config, "", &[])
}

/// OT hooks get only host services granted by the already-validated manifest.
pub(super) fn execute_ot_hook_with_capabilities(
    script: &str,
    hook: &str,
    body: &Value,
    context: &Value,
    config: &Value,
    plugin_id: &str,
    capabilities: &[String],
) -> Result<OtHookResult, String> {
    execute_ot_hook_with_image_fetcher(
        script,
        hook,
        body,
        context,
        config,
        plugin_id,
        capabilities,
        super::plugin_middleware::fetch_image_data_url,
    )
}

fn execute_ot_hook_with_image_fetcher(
    script: &str,
    hook: &str,
    body: &Value,
    context: &Value,
    config: &Value,
    plugin_id: &str,
    capabilities: &[String],
    fetch_image: fn(String) -> Option<String>,
) -> Result<OtHookResult, String> {
    if script.len() > plugin_actions::MAX_SCRIPT_BYTES {
        return Err("middleware script exceeds 256 KiB".to_string());
    }
    if super::plugin_contract::ot_hook_kind(hook).is_none() {
        return Err(format!("unsupported OT hook: {hook}"));
    }
    let runtime = Runtime::new().map_err(|error| format!("JS runtime unavailable: {error}"))?;
    runtime.set_memory_limit(JS_MEMORY_LIMIT);
    runtime.set_max_stack_size(256 * 1024);
    let clock = HookClock::new();
    let interrupt_clock = Arc::clone(&clock);
    runtime.set_interrupt_handler(Some(Box::new(move || interrupt_clock.expired())));
    let context_json = ot_context(context, config)?;
    let js_context =
        Context::full(&runtime).map_err(|error| format!("JS context unavailable: {error}"))?;

    let body_literal = js_literal(body)?;
    let context_literal = js_literal(&Value::String(context_json))?;
    let config_literal = js_literal(config)?;
    let hook_literal = js_literal(&Value::String(hook.to_string()))?;
    let wrapped = format!(
        r#"
         const __body = JSON.parse({body_literal});
         const __context = JSON.parse(JSON.parse({context_literal}));
         const __config = JSON.parse({config_literal});
         const __hook = JSON.parse({hook_literal});
         var __fn = (typeof globalThis[__hook] === 'function') ? globalThis[__hook] : null;
         var __result = __fn === null ? undefined : (__hook === 'policy' ? __fn(__config, __context) : __fn(__body, __context));
         JSON.stringify({{ present: __fn !== null, value: __result === undefined ? null : __result }});
         "#,
        body_literal = body_literal,
        context_literal = context_literal,
        config_literal = config_literal,
        hook_literal = hook_literal,
    );

    let access = HostAccess::new(plugin_id, capabilities);
    let output: String = js_context
        .with(|ctx| {
            let active = Arc::clone(&access.active);
            bind_ot_host(&ctx, access, clock, fetch_image)?;
            ctx.eval::<(), _>(include_str!("builtin_plugins/scripts/sdk.js"))?;
            ctx.eval::<(), _>(script)?;
            active.store(true, Ordering::Relaxed);
            ctx.eval(wrapped)
        })
        .map_err(|error| format!("OT middleware hook failed: {error}"))?;
    let parsed: Value = serde_json::from_str(&output)
        .map_err(|error| format!("OT middleware returned invalid JSON: {error}"))?;
    let present = parsed
        .get("present")
        .and_then(Value::as_bool)
        .ok_or_else(|| "OT middleware result is missing presence marker".to_string())?;
    if !present || parsed.get("value").map_or(true, Value::is_null) {
        return Ok(OtHookResult {
            body: body.clone(),
            bytes: None,
            headers: Vec::new(),
        });
    }
    parse_ot_result(hook, body, parsed["value"].clone())
}

const MAX_OT_CODEC_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_OT_CODEC_BASE64_BYTES: usize = MAX_OT_CODEC_INPUT_BYTES.div_ceil(3) * 4;

fn host_compress_brotli(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_OT_CODEC_BASE64_BYTES {
        return None;
    }
    let input = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    if input.len() > MAX_OT_CODEC_INPUT_BYTES {
        return None;
    }
    let compressed = super::brotli_codec::compress(&input).ok()?;
    if compressed.len() > MAX_OT_CODEC_INPUT_BYTES {
        return None;
    }
    serde_json::to_string(&json!({
        "__aiSwitchBytes": base64::engine::general_purpose::STANDARD.encode(compressed),
        "__aiSwitchHeaders": {"content-encoding":"br", "content-length":null}
    }))
    .ok()
}

fn host_decompress_brotli(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_OT_CODEC_BASE64_BYTES {
        return None;
    }
    let compressed = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    if compressed.len() > MAX_OT_CODEC_INPUT_BYTES {
        return None;
    }
    let mut decoder = brotli::Decompressor::new(compressed.as_slice(), 4096);
    let mut decoded = Vec::new();
    std::io::Read::take(&mut decoder, (MAX_OT_CODEC_INPUT_BYTES + 1) as u64)
        .read_to_end(&mut decoded)
        .ok()?;
    if decoded.len() > MAX_OT_CODEC_INPUT_BYTES {
        return None;
    }
    Some(base64::engine::general_purpose::STANDARD.encode(decoded))
}

fn host_match_rules(rules_json: &str, event_json: &str) -> Option<String> {
    if rules_json.len() > plugin_actions::MAX_PAYLOAD_BYTES
        || event_json.len() > plugin_actions::MAX_PAYLOAD_BYTES
    {
        return None;
    }
    super::failure_rules::ot::match_json(rules_json, event_json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_host_runs_a_bounded_script() {
        let outcome = execute_script(
            "function handle(event, config, host) { host.log('ok'); return { ...event, tagged: true }; }",
            "request.transform",
            &json!({"a": 1}),
            &json!({"capabilities": ["log"]}),
        )
        .unwrap();
        assert_eq!(outcome.value["tagged"], true);
        assert_eq!(outcome.effects.len(), 1);
    }

    #[test]
    fn js_host_rejects_unauthorized_effect() {
        let outcome = execute_script(
            "function handle(event, config, host) { host.log('x'); return event; }",
            "request.transform",
            &json!({}),
            &json!({}),
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn js_host_bounds_infinite_loop() {
        let outcome = execute_script(
            "function handle() { while (true) {} }",
            "response.transform",
            &json!({}),
            &json!({}),
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn js_host_rejects_oversized_script() {
        let script = " ".repeat(plugin_actions::MAX_SCRIPT_BYTES + 1);
        assert!(execute_script(&script, "request.transform", &json!({}), &json!({})).is_err());
    }

    #[test]
    fn ot_policy_hook_receives_config_and_context() {
        let original = json!({"unchanged": true});
        let result = execute_ot_hook(
            "function policy(config, ctx) { return { retries: config.retries, domain: ctx.domain }; }",
            "policy",
            &original,
            &json!({"domain": "request"}),
            &json!({"retries": 3}),
        )
        .unwrap();
        assert_eq!(result.body, json!({"retries": 3, "domain": "request"}));
        assert_eq!(result.bytes, None);
        assert!(result.headers.is_empty());
    }

    #[test]
    fn ot_request_hook_transforms_json_body_with_merged_config() {
        let result = execute_ot_hook(
            "function onRequest(body, ctx) { return { ...body, model: ctx.config.model, path: ctx.path }; }",
            "onRequest",
            &json!({"prompt": "hello"}),
            &json!({"path": "/v1/chat/completions"}),
            &json!({"model": "test-model"}),
        )
        .unwrap();
        assert_eq!(
            result.body,
            json!({"prompt": "hello", "model": "test-model", "path": "/v1/chat/completions"})
        );
    }

    #[test]
    fn ot_response_hook_transforms_json_body() {
        let result = execute_ot_hook(
            "function onResponse(body, ctx) { return { ...body, normalized: ctx.status === 200 }; }",
            "onResponse",
            &json!({"answer": "ok"}),
            &json!({"status": 200}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(result.body, json!({"answer": "ok", "normalized": true}));
    }

    #[test]
    fn ot_stream_event_hook_transforms_event() {
        let result = execute_ot_hook(
            "function onStreamEvent(event, ctx) { return { ...event, sequence: ctx.sequence }; }",
            "onStreamEvent",
            &json!({"text": "chunk"}),
            &json!({"sequence": 4}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(result.body, json!({"text": "chunk", "sequence": 4}));
    }

    #[test]
    fn ot_hook_without_matching_function_returns_original_body() {
        let original = json!({"prompt": "keep me"});
        let result = execute_ot_hook(
            "function onResponse(body) { return {changed: true}; }",
            "onRequest",
            &original,
            &json!({}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(result.body, original);
        assert_eq!(result.bytes, None);
        assert!(result.headers.is_empty());
    }

    #[test]
    fn ot_transform_hook_decodes_raw_bytes_and_header_mutations() {
        let original = json!({"wire": "json"});
        let result = execute_ot_hook(
            "function onRequest() { return {__aiSwitchBytes:'AQID',__aiSwitchHeaders:{'content-encoding':'br','content-length':null}}; }",
            "onRequest",
            &original,
            &json!({}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(result.body, original);
        assert_eq!(result.bytes, Some(vec![1, 2, 3]));
        assert_eq!(
            result.headers,
            vec![
                ("content-encoding".to_string(), Some("br".to_string())),
                ("content-length".to_string(), None),
            ]
        );
    }

    #[test]
    fn ot_wire_tags_are_rejected_outside_transform_hooks() {
        let script = "function policy() { return {__aiSwitchBytes:'AQID'}; }";
        assert!(execute_ot_hook(script, "policy", &json!({}), &json!({}), &json!({})).is_err());
        let script = "function onStreamEvent(event) { return {__aiSwitchBytes:'AQID'}; }";
        assert!(
            execute_ot_hook(script, "onStreamEvent", &json!({}), &json!({}), &json!({})).is_err()
        );
    }

    #[test]
    fn ot_hook_errors_timeout_and_invalid_serialization_are_reported() {
        let body = json!({"keep": true});
        assert!(execute_ot_hook(
            "function onRequest() { throw new Error('failed'); }",
            "onRequest",
            &body,
            &json!({}),
            &json!({}),
        )
        .is_err());
        assert!(execute_ot_hook(
            "function onRequest() { while (true) {} }",
            "onRequest",
            &body,
            &json!({}),
            &json!({}),
        )
        .is_err());
        assert!(execute_ot_hook(
            "function onRequest() { var value = {}; value.self = value; return value; }",
            "onRequest",
            &body,
            &json!({}),
            &json!({}),
        )
        .is_err());
        assert!(execute_ot_hook(
            "function policy() { return ['not', 'an', 'object']; }",
            "policy",
            &body,
            &json!({}),
            &json!({}),
        )
        .is_err());
    }

    #[test]
    fn ot_hook_rejects_malformed_wire_tags() {
        assert!(execute_ot_hook(
            "function onRequest() { return {__aiSwitchBytes:'not base64!'}; }",
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
        )
        .is_err());
        assert!(execute_ot_hook(
            "function onResponse() { return {__aiSwitchHeaders:{'x-test':42}}; }",
            "onResponse",
            &json!({}),
            &json!({}),
            &json!({}),
        )
        .is_err());
    }

    #[test]
    fn ot_host_brotli_capability_round_trips_only_when_declared() {
        let script = r#"
          function onRequest(body) {
            var compressed = JSON.parse(__host.compressBrotli('eyJvayI6dHJ1ZX0='));
            if (!compressed || typeof compressed.__aiSwitchBytes !== 'string') return { denied: true };
            return { decoded: __host.decompressBrotli(compressed.__aiSwitchBytes) };
          }
        "#;
        let allowed = execute_ot_hook_with_capabilities(
            script,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "test",
            &["codec.brotli".to_string()],
        )
        .unwrap();
        assert_eq!(allowed.body, json!({"decoded":"eyJvayI6dHJ1ZX0="}));

        let denied = execute_ot_hook_with_capabilities(
            "function onRequest() { return __host.compressBrotli('e30='); }",
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "test",
            &[],
        )
        .unwrap();
        assert_eq!(denied.body, json!("null"));
    }

    #[test]
    fn ot_host_match_rules_uses_ot_failure_rule_contract() {
        let script = r#"
          function onRequest() {
            return JSON.parse(__host.matchRules(
              JSON.stringify([{
                id:'rate', name:'Rate limit', enabled:true,
                groups:[[{field:'code_or_type',op:'equals',value:'too_many_requests'}]],
                exclude:[], action:'retry', class:'rate_limit'
              }]),
              JSON.stringify({code:'too_many_requests',status:429,transport:false})
            ));
          }
        "#;
        let matched = execute_ot_hook_with_capabilities(
            script,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "test",
            &["policy.configure".to_string()],
        )
        .unwrap();
        assert_eq!(matched.body["action"], "retry");
        assert_eq!(matched.body["rule_id"], "rate");
        assert_eq!(matched.body["class"], "rate_limit");

        let source_schema = serde_json::json!([{
            "id":"semantic",
            "name":"Rate family",
            "enabled":true,
            "groups":[[{
                "field":"code_or_type",
                "op":"equals_any",
                "value":"rate_limit_exceeded\ntoo_many_requests"
            }]],
            "exclude":[{"field":"message","op":"contains","value":"quota exhausted"}],
            "action":"retry",
            "class":"capacity"
        }]);
        let source_rules = serde_json::to_string(&source_schema.to_string()).unwrap();
        let source_script = format!(
            r#"function onRequest() {{
          return JSON.parse(__host.matchRules(
            {source_rules},
            JSON.stringify({{code:'rate_limit_exceeded',message:'temporarily limited',status:200,transport:false}})
          ));
        }}"#
        );
        let semantic = execute_ot_hook_with_capabilities(
            &source_script,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "test",
            &["policy.configure".to_string()],
        )
        .unwrap();
        assert_eq!(semantic.body["action"], "retry");
        assert_eq!(semantic.body["class"], "capacity");

        let denied = execute_ot_hook_with_capabilities(
            script,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "test",
            &[],
        )
        .unwrap();
        assert_eq!(denied.body, json!({}));
    }

    #[test]
    fn ot_sdk_exposes_codec_and_rule_helpers() {
        let result = execute_ot_hook_with_capabilities(
            r#"
            function onRequest() {
                var compressed = host.codec.compressBrotli('eyJvayI6dHJ1ZX0=');
                var decision = host.errors.match([{
                    id:'transport', name:'Transport', enabled:true,
                    groups:[[{field:'transport',op:'equals',value:'true'}]],
                    exclude:[], action:'next_account', class:'transport'
                }], {transport:true});
                return {decoded:__host.decompressBrotli(compressed.__aiSwitchBytes),
                    action:host.retry.nextAccount(decision).type};
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "sdk-fixture",
            &["codec.brotli".into(), "policy.configure".into()],
        )
        .unwrap();
        assert_eq!(
            result.body,
            json!({"decoded":"eyJvayI6dHJ1ZX0=", "action":"next_account"})
        );
    }

    #[test]
    fn js_hosts_bound_native_allocations() {
        let legacy = execute_script(
            "function handle() { return new Uint8Array(96 * 1024 * 1024).byteLength; }",
            "request.transform",
            &json!({}),
            &json!({}),
        );
        assert!(legacy.is_err(), "legacy hook allocated 96 MiB: {legacy:?}");
        let ot = execute_ot_hook(
            "function onRequest() { return new Uint8Array(96 * 1024 * 1024).byteLength; }",
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
        );
        assert!(ot.is_err(), "OT hook allocated 96 MiB: {ot:?}");
    }

    #[test]
    fn ot_rule_present_matches_false_and_numeric_values() {
        for event in [json!({"transport":false}), json!({"status":429})] {
            let field = if event.get("transport").is_some() {
                "transport"
            } else {
                "status"
            };
            let rules = json!([{
                "id":"present", "name":"Present", "groups":[[{
                    "field":field, "op":"present", "value":"yes"
                }]], "action":"record", "class":"other"
            }]);
            let result = host_match_rules(&rules.to_string(), &event.to_string()).unwrap();
            let decision: Value = serde_json::from_str(&result).unwrap();
            assert_eq!(decision["rule_id"], "present", "event {event}");
        }
    }

    #[test]
    fn ot_rule_validation_rejects_entire_invalid_rule_sets() {
        let valid = json!({
            "id":"first", "name":"First", "groups":[[{
                "field":"status", "op":"range", "value":"500-599"
            }]], "exclude":[], "action":"retry", "class":"server_error"
        });
        let mut invalids = vec![];
        let mut invalid = valid.clone();
        invalid["groups"][0][0]["value"] = json!("0-999");
        invalids.push(json!([invalid]));
        let mut invalid = valid.clone();
        invalid["groups"][0][0]["field"] = json!("secret");
        invalid["groups"][0][0]["op"] = json!("present");
        invalids.push(json!([invalid]));
        let mut invalid = valid.clone();
        invalid["enabled"] = json!("yes");
        invalids.push(json!([invalid]));
        let mut invalid = valid.clone();
        invalid["groups"] = json!([]);
        invalids.push(json!([valid.clone(), invalid]));
        invalids.push(json!([valid.clone(), valid.clone()]));
        let mut invalid = valid.clone();
        invalid["exclude"] = json!(vec![
            json!({"field":"code","op":"equals","value":"different"});
            65
        ]);
        invalids.push(json!([invalid]));
        for rules in invalids {
            assert!(
                host_match_rules(&rules.to_string(), r#"{"status":503}"#).is_none(),
                "accepted invalid OT rules: {rules}"
            );
        }
    }

    #[test]
    fn ot_rule_observed_event_is_normalized_and_allowlisted() {
        let result = host_match_rules("[]", r#"{"status":70000,"code":123,"message":null,"secret":"sk-must-not-return","transport":"true"}"#).unwrap();
        let decision: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            decision["observed"],
            json!({
                "status":null,"code":null,"type":null,"message":"","transport":false
            })
        );
        assert!(!result.contains("sk-must-not-return"));
    }

    fn slow_image_fixture(_url: String) -> Option<String> {
        std::thread::sleep(Duration::from_millis(80));
        Some("data:image/png;base64,iVBORwAB".into())
    }

    fn image_fixture(_url: String) -> Option<String> {
        Some("data:image/png;base64,iVBORwAB".into())
    }

    #[test]
    fn ot_initialization_cannot_fetch_or_read_invocation_data() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static FETCHES: AtomicUsize = AtomicUsize::new(0);
        let result = execute_ot_hook_with_image_fetcher(
            r#"
            const fetch = host.images.fetchAsDataUrl;
            const initialized = !!fetch('https://images.invalid/init');
            const sawBody = typeof __body !== 'undefined';
            function onRequest(body) {
                return {initialized, sawBody, fetched: !!fetch(body.url)};
            }
            "#,
            "onRequest",
            &json!({"url":"https://images.invalid/hook"}),
            &json!({}),
            &json!({}),
            "init-image-fixture",
            &["network.image".into()],
            |url| {
                FETCHES.fetch_add(1, Ordering::Relaxed);
                image_fixture(url)
            },
        )
        .unwrap();
        assert_eq!(FETCHES.load(Ordering::Relaxed), 1);
        assert_eq!(result.body, json!({"initialized":false,"sawBody":false,"fetched":true}));
    }

    #[test]
    fn ot_host_image_wait_does_not_consume_js_cpu_deadline() {
        let result = execute_ot_hook_with_image_fetcher(
            r#"
            function onRequest() {
                var data = host.images.fetchAsDataUrl('https://images.invalid/a.png');
                var count = 0;
                for (var i=0; i<20000; i++) count++;
                return {image:data, count:count};
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "slow-image-fixture",
            &["network.image".into()],
            slow_image_fixture,
        )
        .unwrap();
        assert_eq!(
            result.body,
            json!({"image":"data:image/png;base64,iVBORwAB", "count":20000})
        );
        // Suspending the budget for I/O must not disable loop interruption.
        assert!(execute_ot_hook_with_image_fetcher(
            r#"
            function onRequest() {
                host.images.fetchAsDataUrl('https://images.invalid/a.png');
                while (true) {}
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "loop-after-image-fixture",
            &["network.image".into()],
            slow_image_fixture
        )
        .is_err());
    }

    #[test]
    fn ot_host_bounds_external_image_calls_per_hook() {
        let result = execute_ot_hook_with_image_fetcher(
            r#"
            function onRequest() {
                var fetched = 0;
                for (var i=0; i<17; i++) {
                    if (host.images.fetchAsDataUrl('https://images.invalid/a.png')) fetched++;
                }
                return {fetched:fetched};
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            "image-budget-fixture",
            &["network.image".into()],
            image_fixture,
        )
        .unwrap();
        assert_eq!(result.body, json!({"fetched":16}));
    }

    #[test]
    fn ot_denied_host_calls_emit_only_sanitized_metadata() {
        let id = "denied-host-diagnostic-fixture";
        let result = execute_ot_hook(r#"
            function onRequest() {
                return {denied:!__host.fetchAsDataUrl('https://private.invalid/?token=sk-do-not-log')};
            }
        "#, "onRequest", &json!({}), &json!({}), &json!({})).unwrap();
        assert_eq!(result.body, json!({"denied":true}));
        execute_ot_hook_with_capabilities(
            r#"
            function onRequest() {
                __host.fetchAsDataUrl('https://private.invalid/?token=sk-do-not-log');
                __host.log('warn','sk-do-not-log');
                return {};
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            id,
            &[],
        )
        .unwrap();
        let rows: Vec<_> = super::super::plugin_host::diagnostics()
            .into_iter()
            .filter(|row| row.plugin_id == id)
            .collect();
        assert!(rows
            .iter()
            .any(|row| !row.allowed && row.action == "network.image"));
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("sk-do-not-log"));
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("private.invalid"));
    }

    #[test]
    fn ot_host_codec_rejects_invalid_and_oversized_wire_input() {
        assert!(host_compress_brotli("not base64!").is_none());
        assert!(host_decompress_brotli("not base64!").is_none());
        assert!(host_decompress_brotli("e30=").is_none());
        let oversized = "A".repeat(MAX_OT_CODEC_BASE64_BYTES + 1);
        assert!(host_compress_brotli(&oversized).is_none());
        assert!(host_decompress_brotli(&oversized).is_none());
        let oversized_plain = vec![0u8; MAX_OT_CODEC_INPUT_BYTES + 1];
        let compressed = super::super::brotli_codec::compress(&oversized_plain).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        assert!(host_decompress_brotli(&encoded).is_none());
    }

    #[test]
    fn ot_authorized_host_log_keeps_only_level_and_identity() {
        let id = "authorized-host-log-fixture";
        execute_ot_hook_with_capabilities(
            r#"
            function onRequest() {
                __host.log('warn', 'sk-secret-message');
                __host.log('sk-secret-level', 'request body');
                return {};
            }
        "#,
            "onRequest",
            &json!({}),
            &json!({}),
            &json!({}),
            id,
            &["diagnostics.log".into()],
        )
        .unwrap();
        let rows: Vec<_> = super::super::plugin_host::diagnostics()
            .into_iter()
            .filter(|row| row.plugin_id == id && row.allowed)
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].reason, "warn");
        assert_eq!(rows[1].reason, "info");
        let serialized = serde_json::to_string(&rows).unwrap();
        assert!(!serialized.contains("sk-secret"));
        assert!(!serialized.contains("request body"));
    }

    #[test]
    fn real_scripts_inline_images_use_the_restricted_host_and_keep_failed_urls() {
        fn fetch(url: String) -> Option<String> {
            match url.as_str() {
                "https://images.invalid/a.png" => Some("data:image/png;base64,QQ==".into()),
                "https://images.invalid/b.png" => Some("data:image/png;base64,Qg==".into()),
                "https://images.invalid/missing.png" => None,
                _ => panic!("unexpected image fixture URL: {url}"),
            }
        }
        let id = "builtin.request.imageProcessing";
        let descriptor = super::super::builtin_plugins::get(id).unwrap();
        let source = super::super::builtin_plugins::embedded_script(id).unwrap();
        let body = json!({"messages":[{"role":"user","content":[
            {"type":"image_url","image_url":{"url":"https://images.invalid/b.png"}},
            {"type":"image_url","image_url":{"url":"https://images.invalid/a.png"}},
            {"type":"image_url","image_url":{"url":"https://images.invalid/a.png"}},
            {"type":"image_url","image_url":{"url":"https://images.invalid/missing.png"}}
        ]}]});
        let expected = json!({"messages":[{"role":"user","content":[
            {"type":"image_url","image_url":{"url":"data:image/png;base64,Qg=="}},
            {"type":"image_url","image_url":{"url":"data:image/png;base64,QQ=="}},
            {"type":"image_url","image_url":{"url":"data:image/png;base64,QQ=="}},
            {"type":"image_url","image_url":{"url":"https://images.invalid/missing.png"}}
        ]}]});
        let context = json!({"stage":"inlineRemote"});
        let config = Value::Object(descriptor.defaults);
        let allowed = execute_ot_hook_with_image_fetcher(
            source,
            "onRequest",
            &body,
            &context,
            &config,
            id,
            &descriptor.capabilities.unwrap(),
            fetch,
        )
        .unwrap();
        assert_eq!(allowed.body, expected);
        let denied = execute_ot_hook_with_image_fetcher(
            source,
            "onRequest",
            &body,
            &context,
            &config,
            id,
            &[],
            |_| panic!("missing capability must not reach network"),
        )
        .unwrap();
        assert_eq!(denied.body, body);
        let legacy_id = "builtin.request.inlineRemoteImages";
        let legacy = super::super::builtin_plugins::get(legacy_id).unwrap();
        let legacy_result = execute_ot_hook_with_image_fetcher(
            super::super::builtin_plugins::embedded_script(legacy_id).unwrap(),
            "onRequest",
            &body,
            &context,
            &json!({}),
            legacy_id,
            &legacy.capabilities.unwrap(),
            fetch,
        )
        .unwrap();
        assert_eq!(legacy_result.body, expected);
    }
}
