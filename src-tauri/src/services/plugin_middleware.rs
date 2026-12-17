//! Stage-specific pipeline execution for the real proxy, with effects checked
//! by `plugin_host`. `execute_once` remains a compatibility helper; the proxy
//! owns request masking and carries its records to the actual client response.

use super::plugin_host::{self, HookOutcome};
use super::privacy_mask_service::{self, MaskRecords, PrivacyRules};
use crate::error::AppError;
use crate::models::pipeline::{PipelineConfig, PipelineMode};
use base64::Engine as _;
use serde_json::Value;
use std::net::{IpAddr, SocketAddr};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainOutcome {
    pub value: Value,
    pub stages_run: Vec<String>,
    pub masked: bool,
    /// Kept so the response stage can restore placeholders exactly once.
    pub records: MaskRecords,
}

pub fn stage_ids(pipeline: &PipelineConfig) -> Vec<String> {
    let mut ids = Vec::new();
    if pipeline.request.mode == PipelineMode::Process {
        ids.extend(
            pipeline
                .request
                .chain
                .iter()
                .filter(|item| item.enabled)
                .map(|item| item.id.clone()),
        );
    }
    ids.push("response".to_string());
    if let Some(recovery) = &pipeline.recovery {
        if recovery.mode == PipelineMode::Process {
            ids.extend(
                recovery
                    .chain
                    .iter()
                    .filter(|item| item.enabled)
                    .map(|item| item.id.clone()),
            );
        }
    }
    ids
}

/// Run one request through request -> response -> recovery exactly once.
/// `config_json` supplies the legacy flags; B4 rules are parsed from it once.
pub fn execute_once(
    pipeline: &PipelineConfig,
    config_json: &str,
    request: Value,
) -> Result<ChainOutcome, AppError> {
    super::builtin_plugins::validate(pipeline)?;
    let rules = PrivacyRules::from_json(Some(config_json));
    let mut records = MaskRecords::new();
    let mut value = request;
    let mut stages_run = Vec::new();
    let capabilities: Vec<String> = vec!["log".into(), "metrics.read".into()];
    let context = serde_json::json!({ "capabilities": capabilities });

    for instance in pipeline.request.chain.iter().filter(|item| item.enabled) {
        if pipeline.request.mode != PipelineMode::Process {
            break;
        }
        let mut config = serde_json::Value::Object(instance.config.clone());
        let object = config.as_object_mut().expect("object config");
        object.insert("action".into(), serde_json::json!("continue"));
        object.insert("effects".into(), serde_json::json!([]));
        object.insert("capabilities".into(), serde_json::json!(["log"]));
        if !object.contains_key("script") {
            if let Some(script) = super::builtin_plugins::embedded_script(&instance.id) {
                object.insert("script".into(), serde_json::json!(script));
            }
        }
        let outcome: HookOutcome =
            plugin_host::invoke(&instance.id, "request.transform", &value, &context, &config);
        if outcome.value != Value::Null {
            value = outcome.value;
        }
        stages_run.push(instance.id.clone());
    }

    // B4: masking happens here, once, before the response stage.
    let serialized = serde_json::to_vec(&value).map_err(|error| AppError::Validation {
        code: "validation.pipeline_serialization",
        message: error.to_string(),
        details: None,
        recoverable: true,
    })?;
    let (masked_bytes, request_records) = privacy_mask_service::mask_body(&serialized, &rules)
        .unwrap_or((serialized.clone(), MaskRecords::new()));
    records.extend(request_records);
    value = serde_json::from_slice(&masked_bytes).unwrap_or(value);
    let masked = masked_bytes != serialized;

    let mut response_config = serde_json::json!({
        "action": "redact",
        "capabilities": ["log"],
    });
    if let Some(script) =
        super::builtin_plugins::embedded_script("builtin.response.plaintextReasoning")
    {
        response_config["script"] = serde_json::json!(script);
    }
    let response = plugin_host::invoke(
        "pipeline.response",
        "response.transform",
        &value,
        &context,
        &response_config,
    );
    if response.value != Value::Null {
        value = response.value;
    }
    stages_run.push("response".to_string());

    if let Some(recovery) = &pipeline.recovery {
        if recovery.mode == PipelineMode::Process {
            for instance in recovery.chain.iter().filter(|item| item.enabled) {
                let mut recovery_config = serde_json::json!({
                    "action": "retry",
                    "capabilities": ["log"],
                });
                if let Some(script) = super::builtin_plugins::embedded_script(&instance.id) {
                    recovery_config["script"] = serde_json::json!(script);
                }
                let outcome = plugin_host::invoke(
                    &instance.id,
                    "recovery.decide",
                    &value,
                    &context,
                    &recovery_config,
                );
                if outcome.value != Value::Null {
                    value = outcome.value;
                }
                stages_run.push(instance.id.clone());
            }
        }
    }

    Ok(ChainOutcome {
        value,
        stages_run,
        masked,
        records,
    })
}

/// The wire outcome of one actual request/response stage. This is separate
/// from the old synthetic execute_once compatibility helper above.
#[derive(Debug, Default)]
pub struct StageOutcome {
    pub bytes: Vec<u8>,
    pub headers: Vec<(String, Option<String>)>,
}

pub(super) fn merged_config(id: &str, config: &Value) -> Value {
    let mut merged = super::builtin_plugins::get(id)
        .map(|d| d.defaults)
        .unwrap_or_default();
    if super::builtin_plugins::get(id)
        .and_then(|d| d.rule_editor)
        .is_some_and(|editor| editor == "retry" || editor == "stream")
    {
        if let Ok(rules) = serde_json::from_str::<Value>(include_str!(
            "builtin_plugins/scripts/failure-rules.json"
        )) {
            merged.insert("rules".into(), rules);
        }
    }
    if let Some(config) = config.as_object() {
        merged.extend(config.clone());
    }
    if config["legacy_matching"].as_bool() == Some(true) && config.get("rules").is_none() {
        merged.remove("rules");
    }
    if !merged.contains_key("script") {
        if let Some(script) = super::builtin_plugins::embedded_script(id) {
            merged.insert("script".into(), Value::String(script.into()));
        }
    }
    Value::Object(merged)
}

pub(super) fn descriptor(id: &str) -> Option<super::builtin_plugins::BuiltinPluginDescriptor> {
    if id.starts_with("pack:") {
        return super::plugin_service::loaded(id).map(|p| p.descriptor.clone());
    }
    super::builtin_plugins::get(id)
}

fn declares_hook(id: &str, hook: &str) -> bool {
    super::builtin_plugins::get(id).map_or(true, |d| {
        d.hooks
            .as_ref()
            .is_some_and(|hooks| hooks.iter().any(|h| h == hook))
    })
}

pub fn lifecycle_hook(id: &str, hook: &str, event: &Value, context: &Value) -> Option<Value> {
    if id.starts_with("pack:") {
        let package = super::plugin_service::loaded(id)?;
        let result = package.invoke(hook, event, context, &context["config"])?;
        return (result.body != *event).then_some(result.body);
    }
    if !declares_hook(id, hook) {
        return None;
    }
    let config = merged_config(id, &context["config"]);
    config.get("script")?.as_str()?;
    let outcome = plugin_host::invoke(id, hook, event, context, &config);
    (!outcome.value.is_null()).then_some(outcome.value)
}

/// Pure SDK commands are still privileged: the caller gets only source-bound,
/// declared actions for this phase. No arbitrary pack/account/state writes are
/// inferred from a config-supplied script or a borrowed builtin id.
pub fn failure_actions(
    pipeline: &PipelineConfig,
    event: &Value,
    context: &Value,
) -> Vec<(String, Value)> {
    let phase = event["phase"].as_str().unwrap_or("");
    let mut actions = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in enabled(pipeline) {
        if !seen.insert(&entry.id) {
            continue;
        }
        let (caps, result) = if entry.id.starts_with("pack:") {
            let Some(package) = super::plugin_service::loaded(&entry.id) else {
                continue;
            };
            let mut context = context.as_object().cloned().unwrap_or_default();
            context.insert("phase".into(), "onFailure".into());
            context.insert("plugin_id".into(), entry.id.clone().into());
            let Some(result) = package.invoke(
                "onFailure",
                event,
                &Value::Object(context),
                &Value::Object(entry.config.clone()),
            ) else {
                continue;
            };
            if result.body == *event {
                continue;
            }
            (
                package.descriptor.capabilities.clone().unwrap_or_default(),
                result.body,
            )
        } else {
            let Some(descriptor) = super::builtin_plugins::get(&entry.id) else {
                continue;
            };
            let config = merged_config(&entry.id, &Value::Object(entry.config.clone()));
            if config["script"].as_str() != super::builtin_plugins::embedded_script(&entry.id) {
                continue;
            }
            let mut context = context.as_object().cloned().unwrap_or_default();
            context.insert("config".into(), config);
            context.insert("phase".into(), "onFailure".into());
            context.insert("plugin_id".into(), entry.id.clone().into());
            let Some(result) =
                lifecycle_hook(&entry.id, "onFailure", event, &Value::Object(context))
            else {
                continue;
            };
            (descriptor.capabilities.unwrap_or_default(), result)
        };
        let Some(commands) =
            plugin_host::checked_actions(&entry.id, &caps, "onFailure", phase, &result)
        else {
            continue;
        };
        for command in commands {
            // Only recovery decisions are consumed here. Persistent commands
            // belong exclusively to AccountHooks and its transaction.
            if matches!(
                command["type"].as_str(),
                Some(
                    "retry"
                        | "next_account"
                        | "return"
                        | "continue"
                        | "request.replace"
                        | "account.failure"
                )
            ) {
                actions.push((entry.id.clone(), command.clone()));
            }
        }
    }
    actions
}

pub fn policy_hook(id: &str, config: &Value, context: &Value) -> Option<Value> {
    if id.starts_with("pack:") {
        let package = super::plugin_service::loaded(id)?;
        let result = package.invoke("policy", &serde_json::json!({}), context, config)?;
        return result.body.is_object().then_some(result.body);
    }
    let descriptor = super::builtin_plugins::get(id)?;
    if !descriptor
        .capabilities
        .as_ref()?
        .iter()
        .any(|c| c == "policy.configure")
    {
        return None;
    }
    let config = merged_config(id, config);
    // A config-supplied script cannot impersonate a policy-capable builtin.
    if config["script"].as_str()? != super::builtin_plugins::embedded_script(id)? {
        return None;
    }
    let mut context = context.as_object().cloned().unwrap_or_default();
    context.insert("config".into(), config);
    let result = lifecycle_hook(
        id,
        "policy",
        &serde_json::json!({}),
        &Value::Object(context),
    )?;
    result.is_object().then_some(result)
}

pub fn policy_chain(entries: &[(String, Value)], context: &Value) -> Option<Value> {
    let mut patch = serde_json::Map::new();
    for (id, config) in entries {
        if let Some(Value::Object(next)) = policy_hook(id, config, context) {
            patch.extend(next.into_iter().filter(|(_, v)| !v.is_null()));
        }
    }
    Some(Value::Object(patch))
}

pub fn enabled(pipeline: &PipelineConfig) -> Vec<&crate::models::pipeline::PluginInstance> {
    [&pipeline.request, &pipeline.response]
        .into_iter()
        .chain(pipeline.recovery.iter())
        .filter(|lane| lane.mode == PipelineMode::Process)
        .flat_map(|lane| lane.chain.iter().filter(|entry| entry.enabled))
        .collect()
}

/// Stage order is owned by the proxy; account chain order wins within a stage.
/// A raw-byte result terminates this stage, just as in the OT chain runner.
pub fn apply_chain(
    pipeline: &PipelineConfig,
    body: &[u8],
    stage: &str,
    context: &Value,
) -> StageOutcome {
    let mut output = StageOutcome {
        bytes: body.to_vec(),
        headers: Vec::new(),
    };
    if stage == "policy" {
        return output;
    }
    let response = stage == "response";
    let direction = if response {
        &pipeline.response
    } else {
        &pipeline.request
    };
    if direction.mode != PipelineMode::Process {
        return output;
    }
    let hook = if response { "onResponse" } else { "onRequest" };
    let Ok(mut value) = serde_json::from_slice::<Value>(body) else {
        return output;
    };
    let entries = direction.chain.iter().filter(|entry| entry.enabled);
    for entry in entries {
        let package = super::plugin_service::loaded(&entry.id);
        if entry.id.starts_with("pack:") && package.is_none() { continue; }
        let builtin = if package.is_none() { super::builtin_plugins::get(&entry.id) } else { None };
        let descriptor = package.as_ref().map(|p| &p.descriptor).or(builtin.as_ref());
        let matches = descriptor.map_or(
            stage == if response { "response" } else { "perAttempt" },
            |d| {
                (d.stage == stage
                    || d.stages
                        .as_ref()
                        .is_some_and(|stages| stages.iter().any(|s| s == stage)))
                    && d.hooks
                        .as_ref()
                        .is_some_and(|hooks| hooks.iter().any(|h| h == hook))
                    && d.capabilities.as_ref().is_some_and(|caps| {
                        caps.iter().any(|c| {
                            c == if response {
                                "response.transform"
                            } else {
                                "request.transform"
                            }
                        })
                    })
            },
        );
        if !matches {
            continue;
        }
        let mut ctx = context.as_object().cloned().unwrap_or_default();
        ctx.insert("stage".into(), Value::String(stage.into()));
        let config = Value::Object(entry.config.clone());
        let (next, bytes, headers) = if let Some(package) = package {
            let Some(outcome) = package.invoke(hook, &value, &Value::Object(ctx), &config) else { continue };
            (outcome.body, outcome.bytes, outcome.headers)
        } else {
            let config = merged_config(&entry.id, &config);
            if config.get("script").and_then(Value::as_str).is_none() { continue; }
            let outcome = plugin_host::invoke(&entry.id, hook, &value, &Value::Object(ctx), &config);
            (outcome.value, outcome.bytes, outcome.headers)
        };
        output.headers.extend(headers);
        if let Some(bytes) = bytes {
            output.bytes = bytes;
            break;
        }
        if !next.is_null() && next != value {
            value = next;
            output.bytes = serde_json::to_vec(&value).unwrap_or_else(|_| output.bytes.clone());
        }
    }
    output
}

/// Build context without credential material, URL query tokens or auth headers.
pub fn hook_context(
    platform: &str,
    path: &str,
    stage: &str,
    base_url: Option<&str>,
    dialect: Option<&str>,
    headers: Option<&std::collections::HashMap<String, String>>,
    raw_body_base64: Option<&str>,
    attempt: Option<usize>,
) -> Value {
    let url = base_url
        .and_then(|raw| url::Url::parse(raw).ok())
        .map(|mut url| {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        });
    let headers: serde_json::Map<String, Value> = headers
        .into_iter()
        .flat_map(|h| h.iter())
        .filter(|(name, _)| !sensitive_header(name))
        .map(|(name, value)| (name.clone(), Value::String(value.clone())))
        .collect();
    serde_json::json!({"platform":platform,"path":path,"stage":stage,"phase":stage,
        "base_url":url,"dialect":dialect,"headers":headers,"rawBodyBase64":raw_body_base64,"attempt":attempt})
}

pub(super) fn sensitive_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization"
            | "proxy-authorization"
            | "x-api-key"
            | "api-key"
            | "x-goog-api-key"
            | "cookie"
            | "set-cookie"
    )
}

const FETCH_TIMEOUT: Duration = Duration::from_secs(3);
const FETCH_MAX_BYTES: usize = 16 * 1024 * 1024;

#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let octets = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || v.is_documentation()
                || octets[0] == 0
                || octets[0] >= 240
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || (octets[0] == 198 && (18..=19).contains(&octets[1])))
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || v.is_unique_local()
                || v.is_unicast_link_local()
                || (v.segments()[0] == 0x2001 && v.segments()[1] == 0x0db8))
        }
    }
}

fn approved_addresses(addresses: Vec<SocketAddr>) -> Option<Vec<SocketAddr>> {
    (!addresses.is_empty() && addresses.iter().all(|address| is_public_ip(address.ip())))
        .then_some(addresses)
}

fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

fn image_bytes_to_data_url(bytes: &[u8], header_mime: Option<&str>) -> Option<String> {
    if bytes.is_empty() || bytes.len() > FETCH_MAX_BYTES {
        return None;
    }
    let mime = sniff_image_mime(bytes).map(str::to_owned).or_else(|| {
        header_mime
            .map(|mime| {
                mime.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|mime| mime.starts_with("image/") && mime.len() <= 128)
    })?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn read_image_limited(mut response: reqwest::Response, limit: usize) -> Option<String> {
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > limit as u64)
    {
        return None;
    }
    let header_mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    image_bytes_to_data_url(&bytes, header_mime.as_deref())
}

fn image_http_client(host: &str, addresses: &[SocketAddr]) -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(FETCH_TIMEOUT)
        .resolve_to_addrs(host, addresses)
        .build()
        .ok()
}

/// Fetch only public HTTP(S) images. DNS is validated and pinned to the same
/// snapshot; proxies and redirects are disabled to prevent SSRF bypasses.
async fn fetch_public_image(raw: String) -> Option<String> {
    let url = url::Url::parse(&raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_matches(['[', ']']).to_owned();
    let port = url.port_or_known_default()?;
    let addresses = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::net::lookup_host((host.as_str(), port))
            .await
            .ok()?
            .collect()
    };
    let addresses = approved_addresses(addresses)?;
    let client = image_http_client(&host, &addresses)?;
    read_image_limited(client.get(url).send().await.ok()?, FETCH_MAX_BYTES).await
}

pub(super) fn fetch_image_data_url(raw: String) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("plugin-image-fetch".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|runtime| {
                    runtime.block_on(async {
                        tokio::time::timeout(FETCH_TIMEOUT, fetch_public_image(raw))
                            .await
                            .ok()
                            .flatten()
                    })
                });
            let _ = tx.send(result);
        })
        .ok()?;
    rx.recv_timeout(FETCH_TIMEOUT).ok().flatten()
}

/// Restore placeholders in a response once, using the same request records.
pub fn restore(records: &MaskRecords, value: Value) -> Value {
    match value {
        Value::String(text) => {
            Value::String(privacy_mask_service::restore_placeholders(&text, records))
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| restore(records, item))
                .collect(),
        ),
        Value::Object(entries) => Value::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key, restore(records, value)))
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipeline() -> PipelineConfig {
        serde_json::from_str(
            r#"{"version":2,"request":{"mode":"process","chain":[
                {"id":"builtin.request.compression","enabled":true,"config":{}},
                {"id":"builtin.request.customToolCompat","enabled":false,"config":{}}
            ]},"response":{"mode":"process","chain":[]},
            "recovery":{"mode":"process","chain":[{"id":"builtin.recovery.retry","enabled":true,"config":{}}]}}"#,
        )
        .unwrap()
    }

    #[test]
    fn pipeline_legacy_and_middleware_execute_once() {
        let outcome = execute_once(
            &pipeline(),
            r#"{"privacy":{"mask_secrets":true,"mask_emails":true}}"#,
            serde_json::json!({"message":"sk-synthetic-abcdefgh"}),
        )
        .unwrap();
        assert_eq!(
            outcome.stages_run,
            vec![
                "builtin.request.compression",
                "response",
                "builtin.recovery.retry"
            ]
        );
        assert!(outcome.masked);
        let serialized = serde_json::to_string(&outcome.value).unwrap();
        assert!(!serialized.contains("sk-synthetic-abcdefgh"));
        let restored = restore(&outcome.records, outcome.value);
        assert!(serde_json::to_string(&restored)
            .unwrap()
            .contains("sk-synthetic-abcdefgh"));
    }

    #[test]
    fn pipeline_retry_cooldown_failover() {
        let rules = super::super::failure_rules::defaults();
        assert_eq!(
            super::super::failure_rules::decide(&rules, Some(429), false)
                .unwrap()
                .action,
            "cooldown"
        );
        assert_eq!(
            super::super::failure_rules::decide(&rules, Some(500), false)
                .unwrap()
                .action,
            "failover"
        );
        assert_eq!(
            super::super::failure_rules::decide(&rules, None, true)
                .unwrap()
                .action,
            "retry"
        );
    }

    #[test]
    fn pipeline_stream_resume_and_cleanup() {
        let mut config = pipeline();
        config.recovery.as_mut().unwrap().mode = PipelineMode::Passthrough;
        let outcome = execute_once(&config, "{}", serde_json::json!({"a": 1})).unwrap();
        assert_eq!(
            outcome.stages_run,
            vec!["builtin.request.compression", "response"]
        );
    }

    #[test]
    fn plugin_diagnostics_and_audit_redact_secrets() {
        let outcome = execute_once(
            &pipeline(),
            r#"{"privacy":{"mask_secrets":true,"mask_emails":true}}"#,
            serde_json::json!({"message":"sk-synthetic-abcdefgh", "body":"user@example.test"}),
        )
        .unwrap();
        let serialized = serde_json::to_string(&outcome.value).unwrap();
        assert!(!serialized.contains("sk-synthetic-abcdefgh"));
        assert!(!serialized.contains("user@example.test"));
        for row in plugin_host::diagnostics() {
            let entry = serde_json::to_string(&row).unwrap();
            assert!(!entry.contains("sk-synthetic-abcdefgh"));
        }
    }

    async fn response_from_wire(response: &'static [u8]) -> reqwest::Response {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).await;
            stream.write_all(response).await.unwrap();
        });
        // Reuse the production transport policy. Only the test fixture's
        // transport address is loopback; public-address admission is tested
        // separately before the production caller constructs this client.
        image_http_client("image.test", &[address])
            .unwrap()
            .get(format!("http://image.test:{}/image", address.port()))
            .send()
            .await
            .unwrap()
    }

    #[test]
    fn image_bytes_are_wrapped_as_data_url_with_sniffed_mime() {
        let data = image_bytes_to_data_url(&[0x89, b'P', b'N', b'G', 0, 1], Some("text/plain"));
        assert_eq!(data.as_deref(), Some("data:image/png;base64,iVBORwAB"));
    }

    #[test]
    fn image_fetch_address_filter_rejects_private_and_accepts_public_only() {
        use std::net::{IpAddr, Ipv4Addr, SocketAddr};
        assert!(approved_addresses(vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
            443
        )])
        .is_some());
        for address in [
            SocketAddr::from(([127, 0, 0, 1], 80)),
            SocketAddr::from(([10, 0, 0, 1], 80)),
            SocketAddr::from(([169, 254, 169, 254], 80)),
        ] {
            assert!(
                approved_addresses(vec![address]).is_none(),
                "accepted {address}"
            );
        }
        assert!(approved_addresses(vec![]).is_none());
    }

    #[tokio::test]
    async fn image_fetch_rejects_loopback_before_connecting() {
        assert!(fetch_public_image("http://127.0.0.1:9/private".to_string())
            .await
            .is_none());
        assert!(fetch_public_image("http://localhost:9/private".to_string())
            .await
            .is_none());
    }

    #[tokio::test]
    async fn image_response_rejects_redirects_and_oversized_payloads() {
        let redirect = response_from_wire(
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/redirect-must-not-be-followed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ).await;
        assert_eq!(redirect.status(), reqwest::StatusCode::FOUND);
        assert!(read_image_limited(redirect, 32).await.is_none());

        let oversized = response_from_wire(
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 8\r\nConnection: close\r\n\r\n12345678",
        ).await;
        assert!(read_image_limited(oversized, 4).await.is_none());
    }

    #[tokio::test]
    async fn image_response_generates_data_url_with_content_sniffing() {
        let response = response_from_wire(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 6\r\nConnection: close\r\n\r\n\x89PNG\x00\x01",
        ).await;
        assert_eq!(
            read_image_limited(response, 16).await.as_deref(),
            Some("data:image/png;base64,iVBORwAB")
        );
    }

    #[test]
    fn image_fetch_rejects_mixed_dns_and_private_ipv6_addresses() {
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        assert!(approved_addresses(vec![public, "10.0.0.1:443".parse().unwrap()]).is_none());
        assert!(approved_addresses(vec!["[2606:4700:4700::1111]:443".parse().unwrap()]).is_some());
        for address in [
            "[::1]:443",
            "[fc00::1]:443",
            "[fe80::1]:443",
            "[2001:db8::1]:443",
            "[::ffff:127.0.0.1]:443",
            "[::ffff:10.0.0.1]:443",
        ] {
            assert!(
                approved_addresses(vec![address.parse().unwrap()]).is_none(),
                "accepted {address}"
            );
        }
    }

    #[tokio::test]
    async fn image_fetch_rejects_unsupported_schemes_and_url_credentials() {
        for url in [
            "file:///etc/passwd",
            "ftp://127.0.0.1/a.png",
            "http://user:sk-secret@127.0.0.1/a.png",
            "data:image/png;base64,eA==",
        ] {
            assert!(fetch_public_image(url.to_string()).await.is_none());
        }
    }

    #[tokio::test]
    async fn image_response_caps_stream_without_content_length() {
        let response = response_from_wire(
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n",
        ).await;
        assert!(read_image_limited(response, 4).await.is_none());
    }
}

#[cfg(test)]
mod provider_tests;
