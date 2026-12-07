// Stage adapters for the existing proxy. Included in route_proxy_service so
// credentials, bridge internals and persistence stay at their existing boundary.
fn explicit_plugin_pipeline(config: &str) -> Option<crate::models::pipeline::PipelineConfig> {
    if !crate::models::pipeline::has_explicit_pipeline(config) {
        return None;
    }
    crate::models::pipeline::resolve_pipeline(config)
        .ok()
        .flatten()
}

fn plugin_context(
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    stage: &str,
    url: Option<&str>,
    headers: &HeaderMap,
    raw: Option<&[u8]>,
) -> Value {
    let config: Value = serde_json::from_str(&credential.config_json).unwrap_or_default();
    let map = headers
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_owned(), v.to_owned()))
        })
        .collect();
    let encoded =
        raw.map(|raw| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, raw));
    crate::services::plugin_middleware::hook_context(
        platform,
        path,
        stage,
        url.or_else(|| config["base_url"].as_str()),
        config["interface_format"].as_str(),
        Some(&map),
        encoded.as_deref(),
        None,
    )
}

fn apply_plugin_headers(headers: &mut HeaderMap, patch: Vec<(String, Option<String>)>) {
    for (name, value) in patch {
        if crate::services::plugin_middleware::sensitive_header(&name)
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "host" | "connection" | "transfer-encoding" | "accept-encoding" | "content-length"
            )
        {
            continue;
        }
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        match value {
            Some(value) => {
                if let Ok(value) = HeaderValue::from_str(&value) {
                    headers.insert(name, value);
                }
            }
            None => {
                headers.remove(name);
            }
        }
    }
}

fn apply_account_plugin_stage(
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    stage: &str,
    url: Option<&str>,
    body: &[u8],
    headers: &mut HeaderMap,
) -> Vec<u8> {
    let Some(pipeline) = explicit_plugin_pipeline(&credential.config_json) else {
        return body.to_vec();
    };
    let ctx = plugin_context(
        credential,
        platform,
        path,
        stage,
        url,
        headers,
        (stage == "wire").then_some(body),
    );
    let outcome = crate::services::plugin_middleware::apply_chain(&pipeline, body, stage, &ctx);
    apply_plugin_headers(headers, outcome.headers);
    if outcome.bytes != body {
        headers.remove(axum::http::header::CONTENT_LENGTH);
    }
    outcome.bytes
}

fn apply_account_header_hook(
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    hook: &str,
    phase: &str,
    status: Option<u16>,
    headers: &mut HeaderMap,
) {
    let Some(pipeline) = explicit_plugin_pipeline(&credential.config_json) else {
        return;
    };
    let direction = if hook == "onRequestHeaders" {
        &pipeline.request
    } else {
        &pipeline.response
    };
    if direction.mode != crate::models::pipeline::PipelineMode::Process {
        return;
    }
    for entry in direction.chain.iter().filter(|entry| entry.enabled) {
        let mut context = plugin_context(credential, platform, path, hook, None, headers, None);
        context["config"] = Value::Object(entry.config.clone());
        let event = json!({"headers":context["headers"],"phase":phase,"status":status});
        if let Some(result) =
            crate::services::plugin_middleware::lifecycle_hook(&entry.id, hook, &event, &context)
        {
            let value = result.get("value").unwrap_or(&result);
            if let Some(patch) = value.get("headers").and_then(Value::as_object) {
                let patch = patch
                    .iter()
                    .filter_map(|(name, value)| match value {
                        Value::Null => Some((name.clone(), None)),
                        Value::String(value) => Some((name.clone(), Some(value.clone()))),
                        _ => None,
                    })
                    .filter(|(name, _)| {
                        !matches!(
                            name.to_ascii_lowercase().as_str(),
                            "content-length" | "content-encoding"
                        )
                    })
                    .collect();
                apply_plugin_headers(headers, patch);
            }
        }
    }
}

fn prepare_plugin_wire(
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    url: &str,
    headers: &mut HeaderMap,
    body: Vec<u8>,
) -> Vec<u8> {
    if crate::models::pipeline::has_explicit_pipeline(&credential.config_json) {
        apply_account_plugin_stage(
            credential,
            platform,
            path,
            "wire",
            Some(url),
            &body,
            headers,
        )
    } else {
        request_compression::encode_request_body(
            url,
            headers,
            &body,
            &parse_json_object(&credential.config_json, "config").unwrap_or(Value::Null),
        )
        .unwrap_or(body)
    }
}

fn restore_plugin_privacy(
    bytes: &[u8],
    records: &crate::services::privacy_mask_service::MaskRecords,
) -> Vec<u8> {
    if records.is_empty() {
        return bytes.to_vec();
    }
    // Restore JSON string VALUES, not serialized bytes: source quotes,
    // backslashes and newlines must be escaped by the serializer.
    if let Ok(mut value) = serde_json::from_slice::<Value>(bytes) {
        restore_privacy_value(&mut value, records);
        return serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec());
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    crate::services::privacy_mask_service::restore_placeholders(text, records).into_bytes()
}

fn rewrite_plugin_sse_block(
    pipeline: &crate::models::pipeline::PipelineConfig,
    block: &str,
    context: &Value,
    records: &crate::services::privacy_mask_service::MaskRecords,
) -> String {
    let payload = block
        .lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim_start))
        .collect::<Vec<_>>()
        .join("\n");
    let Ok(original) = serde_json::from_str::<Value>(&payload) else {
        return block.to_owned();
    };
    let mut event = original.clone();
    let mut seen = HashSet::new();
    for direction in std::iter::once(&pipeline.response).chain(pipeline.recovery.iter()) {
        if direction.mode != crate::models::pipeline::PipelineMode::Process {
            continue;
        }
        for entry in direction.chain.iter().filter(|entry| entry.enabled) {
            if !seen.insert(&entry.id) {
                continue;
            }
            let mut context = context.clone();
            context["config"] = Value::Object(entry.config.clone());
            if let Some(result) = crate::services::plugin_middleware::lifecycle_hook(
                &entry.id,
                "onStreamEvent",
                &event,
                &context,
            ) {
                // Missing/failed hooks return the original event, which may
                // itself contain a legitimate `value` field (not an envelope).
                if result == event {
                    continue;
                }
                let next = result.get("value").unwrap_or(&result);
                if !next.is_null() && next.get("actions").is_none() {
                    event = next.clone();
                }
            }
        }
    }
    if !records.is_empty() {
        event = crate::services::plugin_middleware::restore(records, event);
    }
    if event == original {
        return block.to_owned();
    }
    let mut output = String::new();
    let mut emitted = false;
    for line in block.lines().filter(|line| !line.is_empty()) {
        if line.starts_with("data:") {
            if !emitted {
                output.push_str("data: ");
                output.push_str(&event.to_string());
                output.push('\n');
                emitted = true;
            }
        } else {
            output.push_str(line);
            output.push('\n');
        }
    }
    output.push('\n');
    output
}

fn apply_plugin_buffered_response(
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    body: &[u8],
    headers: &mut HeaderMap,
    records: &crate::services::privacy_mask_service::MaskRecords,
) -> Vec<u8> {
    let pipeline = explicit_plugin_pipeline(&credential.config_json);
    if pipeline.is_none() && records.is_empty() {
        return body.to_vec();
    }
    let result = if looks_like_sse(body) {
        let context = plugin_context(credential, platform, path, "stream", None, headers, None);
        let mut framer = crate::services::route_proxy_stream::SseFramer::new();
        let mut blocks = framer.push_blocks(body);
        blocks.extend(framer.finish_block());
        let mut restorer = PrivacySseRestorer::new(records.clone().into());
        let mut result = String::new();
        for block in blocks {
            let block = pipeline.as_ref().map_or(block.clone(), |pipeline| {
                rewrite_plugin_sse_block(pipeline, &block, &context, &Default::default())
            });
            result.push_str(&restorer.rewrite(&block));
        }
        result.push_str(&restorer.finish());
        result.into_bytes()
    } else {
        let transformed =
            apply_account_plugin_stage(credential, platform, path, "response", None, body, headers);
        restore_plugin_privacy(&transformed, records)
    };
    if result != body {
        headers.remove(axum::http::header::CONTENT_LENGTH);
    }
    result
}

fn apply_plugin_stream_response(
    body: Body,
    credential: &SelectedCredential,
    platform: &str,
    path: &str,
    headers: &HeaderMap,
    records: impl Into<PrivacyRestoreContext>,
) -> Body {
    let pipeline = explicit_plugin_pipeline(&credential.config_json);
    let context = plugin_context(credential, platform, path, "stream", None, headers, None);
    let input = body.into_data_stream();
    let state = (
        Box::pin(input),
        SseFramer::new(),
        false,
        pipeline,
        context,
        PrivacySseRestorer::new(records.into()),
        None::<axum::Error>,
    );
    let output = futures_util::stream::unfold(
        state,
        |(mut input, mut framer, mut done, pipeline, context, mut restorer, mut error)| async move {
            if let Some(error) = error.take() {
                return Some((
                    Err(error),
                    (input, framer, true, pipeline, context, restorer, None),
                ));
            }
            if done {
                return None;
            }
            loop {
                let blocks = match futures_util::StreamExt::next(&mut input).await {
                    // The context only grows. While it is empty and no plugin
                    // runs, keep the pre-existing byte-for-byte/zero-holdback
                    // path. A continuation can install records before yielding
                    // its next event and activate framing on that boundary.
                    Some(Ok(bytes)) if pipeline.is_none() && restorer.records.is_empty() => {
                        return Some((
                            Ok(bytes),
                            (input, framer, done, pipeline, context, restorer, error),
                        ));
                    }
                    Some(Ok(bytes)) => framer.push_blocks(&bytes),
                    Some(Err(err)) => {
                        done = true;
                        error = Some(err);
                        framer.finish_block().into_iter().collect()
                    }
                    None => {
                        done = true;
                        framer.finish_block().into_iter().collect()
                    }
                };
                let mut text = String::new();
                for block in blocks {
                    let block = pipeline.as_ref().map_or(block.clone(), |pipeline| {
                        rewrite_plugin_sse_block(pipeline, &block, &context, &Default::default())
                    });
                    text.push_str(&restorer.rewrite(&block));
                }
                if done {
                    text.push_str(&restorer.finish());
                }
                if !text.is_empty() {
                    return Some((
                        Ok(axum::body::Bytes::from(text)),
                        (input, framer, done, pipeline, context, restorer, error),
                    ));
                }
                if let Some(error) = error.take() {
                    return Some((
                        Err(error),
                        (input, framer, true, pipeline, context, restorer, None),
                    ));
                }
                if done {
                    return None;
                }
            }
        },
    );
    Body::from_stream(output)
}

fn has_account_plugin_stage(config: &str, stage: &str) -> bool {
    explicit_plugin_pipeline(config).is_some_and(|pipeline| {
        pipeline.request.mode == crate::models::pipeline::PipelineMode::Process
            && pipeline
                .request
                .chain
                .iter()
                .filter(|entry| entry.enabled)
                .any(|entry| {
                    crate::services::builtin_plugins::get(&entry.id).is_some_and(|d| {
                        d.stage == stage
                            || d.stages
                                .is_some_and(|stages| stages.iter().any(|s| s == stage))
                    })
                })
    })
}

fn plugin_failure_event(
    status: Option<u16>,
    body: Option<&[u8]>,
    transport: bool,
    phase: &str,
) -> Value {
    let failure = body.and_then(detect_response_failed);
    // Revoked OAuth credentials may surface as 400 (or even 200), not just 401/403.
    // A script's stop/return must not skip their authoritative failure settlement.
    let permanent_auth_failure = matches!(
        classify_proxy_failure(
            status.and_then(|status| StatusCode::from_u16(status).ok()),
            body.and_then(|body| std::str::from_utf8(body).ok()),
        ),
        ProxyFailureKind::Permanent
    );
    let terminal = permanent_auth_failure
        || status.is_some_and(|s| matches!(s, 401 | 403))
        || failure.as_ref().is_some_and(|failure| {
            is_context_length_failure(failure)
                || is_quota_exhaustion_failure(failure)
                || is_content_rejection(failure)
                || is_insufficient_permissions_failure(failure)
        });
    json!({"status":status,"code":failure.as_ref().and_then(|f|f.code.as_deref()),
        "type":failure.as_ref().and_then(|f|f.error_type.as_deref()),
        "message":failure.as_ref().map(|f|f.message.as_str()).or_else(||body.and_then(|b|std::str::from_utf8(b).ok())),
        "transport":transport,"phase":phase,"terminal":terminal})
}

fn account_plugin_failure_action(
    credential: &SelectedCredential,
    phase: &str,
    status: Option<u16>,
    body: Option<&[u8]>,
    transport: bool,
) -> Option<Value> {
    let pipeline = explicit_plugin_pipeline(&credential.config_json)?;
    let event = plugin_failure_event(status, body, transport, phase);
    let (_, mut action) = crate::services::plugin_middleware::failure_actions(
        &pipeline,
        &event,
        &json!({"output_committed":phase == "stream"}),
    )
    .into_iter()
    .next()?;
    if event["terminal"] == true {
        action["type"] = json!("return");
    }
    Some(action)
}

fn constrain_plugin_failure_policy(
    credential: &SelectedCredential,
    policy: &mut RouteCredentialFailurePolicy,
    status: Option<u16>,
    body: Option<&[u8]>,
    transport: bool,
) -> Option<Value> {
    let action =
        account_plugin_failure_action(credential, "before_output", status, body, transport)?;
    if action["type"] != "retry" {
        policy.retry_count = 0;
        policy.retry_class_limits = Default::default();
    }
    if action["type"] == "return" {
        policy.failover_enabled = false;
    }
    Some(action)
}

fn account_plugin_health_policy(
    credential: &SelectedCredential,
    status: Option<u16>,
    body: Option<&[u8]>,
    message: &str,
) -> Option<RouteCredentialFailurePolicy> {
    let pipeline = explicit_plugin_pipeline(&credential.config_json)?;
    let mut event = plugin_failure_event(status, body, body.is_none(), "account_failure");
    if event["message"].is_null() {
        event["message"] = json!(message);
    }
    let (_, action) =
        crate::services::plugin_middleware::failure_actions(&pipeline, &event, &json!({}))
            .into_iter()
            .find(|(_, action)| action["type"] == "account.failure")?;
    let mut policy = crate::services::builtin_plugins::effective_policy(&credential.config_json);
    policy.cooldown_enabled = action["cooldown_seconds"].is_u64();
    if let Some(seconds) = action["cooldown_seconds"].as_u64() {
        policy.cooldown_seconds = seconds.try_into().ok()?;
    }
    policy.error_status_enabled = action["error_status_enabled"].as_bool().unwrap_or(false);
    if let Some(threshold) = action["threshold"].as_u64() {
        policy.semantic_error_threshold = threshold.try_into().ok()?;
    }
    policy.validate().ok()?;
    Some(policy)
}

fn plugin_failure_class(action: Option<&Value>, fallback: RouteFailureClass) -> RouteFailureClass {
    action
        .and_then(|action| action.get("class"))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or(fallback)
}

fn recover_account_plugin_request(
    credential: &SelectedCredential,
    status: u16,
    response: &[u8],
    body: &[u8],
    used: &mut HashSet<String>,
) -> Option<Vec<u8>> {
    let pipeline = explicit_plugin_pipeline(&credential.config_json)?;
    let request: Value = serde_json::from_slice(body).ok()?;
    let event = plugin_failure_event(Some(status), Some(response), false, "request_recovery");
    for (id, action) in crate::services::plugin_middleware::failure_actions(
        &pipeline,
        &event,
        &json!({"request":request,"output_committed":false}),
    ) {
        if used.contains(&id) || action["type"] != "request.replace" || action["body"] == request {
            continue;
        }
        let body = serde_json::to_vec(&action["body"]).ok()?;
        used.insert(id);
        return Some(body);
    }
    None
}
