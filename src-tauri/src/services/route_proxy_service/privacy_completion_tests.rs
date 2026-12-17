// Real HTTP/SSE regressions, without an account plugin pipeline.
fn delta_frames(text: &str, split: bool, item: &str) -> String {
    let parts: Vec<String> = if split {
        text.chars().map(|ch| ch.to_string()).collect()
    } else {
        vec![text.into()]
    };
    let mut frames = format!(
        "data: {}\n\ndata: {}\n\n",
        json!({"type":"response.created","response":{"id":"echo"}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":item,"type":"message"}})
    );
    for part in parts {
        frames += &format!(
            "data: {}\n\n",
            json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"item_id":item,"delta":part})
        );
    }
    frames += &format!(
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"type":"response.completed","response":{"id":"echo","status":"completed"}})
    );
    frames
}
fn echo_text(body: &[u8]) -> String {
    crate::services::privacy_mask_service::collect_json_strings(body)
        .unwrap()
        .into_iter()
        .map(|(_, text)| text)
        .find(|text| text.contains("⟦PM_"))
        .expect("upstream must receive a placeholder")
}
async fn assert_privacy_echo(stream: bool, split: bool, real_model: bool) {
    let source = if real_model {
        "hello 😀 张三 world"
    } else {
        "private \"quoted\" \\path\nvalue"
    };
    let app = Router::new().fallback(move |body: axum::body::Bytes| async move {
        let text = echo_text(&body);
        let body = if stream { delta_frames(&text, split, "msg-echo") } else {
            json!({"id":"echo","object":"response","status":"completed","output":[{"id":"msg-echo","type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}]}).to_string()
        };
        ([("content-type", if stream {"text/event-stream"} else {"application/json"})], body)
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (state, _, _) = fixture(&url, json!({"interface_format":"openai-responses"})).await;
    {
        let mut settings = state.privacy_settings.write().unwrap();
        settings.enabled = !real_model;
        settings.rules.custom_words = vec![source.into()];
        if real_model {
            settings.model = Some(crate::services::pii_model::runtime::test_support::manager());
        }
    }
    let (headers, _) = request("sk-activity-fixture.zcode", stream);
    let response = forward_request(
        &state,
        Method::POST,
        headers,
        "/v1/responses".parse().unwrap(),
        Body::from(json!({"model":"activity-model","input":source,"stream":stream}).to_string()),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    server.abort();

    if stream {
        let mut framer = SseFramer::new();
        let mut payloads = framer.push(&bytes);
        payloads.extend(framer.finish());
        let text: String = payloads
            .iter()
            .filter_map(|payload| serde_json::from_str::<Value>(payload).ok())
            .filter(|value| value["type"] == "response.output_text.delta")
            .filter_map(|value| value["delta"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            text, source,
            "downstream SSE must restore token-split placeholders"
        );
    } else {
        let value: Value =
            serde_json::from_slice(&bytes).expect("restoration must preserve JSON escaping");
        assert_eq!(
            value
                .pointer("/output/0/content/0/text")
                .and_then(Value::as_str),
            Some(source)
        );
    }
}
#[tokio::test]
async fn pii_plain_account_json_echo_restores_and_preserves_escaping() {
    assert_privacy_echo(false, false, false).await;
}
#[tokio::test]
async fn pii_plain_account_sse_echo_restores() {
    assert_privacy_echo(true, false, false).await;
}
#[tokio::test]
async fn pii_plain_account_sse_restores_placeholder_split_across_valid_delta_events() {
    assert_privacy_echo(true, true, false).await;
}
#[tokio::test]
#[ignore = "requires explicitly supplied real ONNX Runtime"]
async fn pii_real_fixture_runs_full_forward_request_and_stream_restoration() {
    assert_privacy_echo(false, false, true).await;
    assert_privacy_echo(true, true, true).await;
}

async fn continuation_case(second_usage: Value, same_account: bool, privacy: bool) {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first_calls = calls.clone();
    let continued_bodies = Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
    let saved = continued_bodies.clone();
    let suffix_usage = second_usage.clone();
    let handler = move |body: axum::body::Bytes| {
        let calls = first_calls.clone();
        let saved = saved.clone();
        let usage = suffix_usage.clone();
        async move {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            let output = if n == 0 {
                format!(
                    "data: {}\n\ndata: {}\n\ndata: {}\n\n",
                    json!({"type":"response.created","sequence_number":0,"response":{"id":"first","usage":{"input_tokens":2,"cost_usd":0.125}}}),
                    json!({"type":"response.output_item.added","sequence_number":1,"output_index":0,"item":{"id":"first-message","type":"message"}}),
                    json!({"type":"response.output_text.delta","sequence_number":2,"item_id":"first-message","delta":if privacy {"张三"} else {"first half"}})
                )
            } else {
                saved.lock().unwrap().push(body.to_vec());
                let text = if privacy {
                    echo_text(&body)
                } else {
                    "second half".into()
                };
                format!(
                    "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\n",
                    json!({"type":"response.created","sequence_number":0,"response":{"id":"second"}}),
                    json!({"type":"response.output_item.added","sequence_number":1,"output_index":0,"item":{"id":"second-message","type":"message"}}),
                    json!({"type":"response.output_text.delta","sequence_number":2,"item_id":"second-message","delta":text}),
                    json!({"type":"response.output_item.done","sequence_number":3,"output_index":0,"item":{"id":"second-message","type":"message","content":[{"type":"output_text","text":text}]}}),
                    json!({"type":"response.completed","sequence_number":4,"response":{"id":"second","status":"completed","usage":usage}})
                )
            };
            ([("content-type", "text/event-stream")], output)
        }
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(handler);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (state, runtime, first_id) = fixture(
        &url,
        json!({"interface_format":"openai-responses",
        "failure_policy":{"stream_continue_enabled":true,"failover_enabled":!same_account}}),
    )
    .await;
    let second_id = if same_account {
        first_id.clone()
    } else {
        let next = RouteCredentialRepository::create(
            &state.pool,
            "codex",
            "api",
            "B",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-next"}"#,
            &json!({"base_url":url,"interface_format":"openai-responses",
                "model_mappings":[{"from":"activity-model","to":"activity-model"}]})
            .to_string(),
            "{}",
        )
        .await
        .unwrap();
        RoutePoolRepository::replace_members(
            &state.pool,
            "codex",
            &[first_id.clone(), next.id.clone()],
        )
        .await
        .unwrap();
        next.id
    };
    RoutePoolRepository::save_model_mode(&state.pool, "codex", PoolModelMode::Aggregate)
        .await
        .unwrap();
    if privacy {
        let mut settings = state.privacy_settings.write().unwrap();
        settings.enabled = true;
        settings.rules.custom_words = vec!["张三".into()];
    }
    let events = Arc::new(WebEventBroadcaster::new());
    let mut receiver = events.subscribe();
    runtime
        .active_attempts()
        .set_emitter(EventEmitter::Web(events));
    let (headers, _) = request("sk-activity-fixture.zcode", true);
    let response=forward_request(&state,Method::POST,headers,"/v1/responses".parse().unwrap(),
        Body::from(json!({"model":"activity-model","stream":true,"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}]}).to_string())).await.unwrap();
    let bytes = tokio::time::timeout(
        Duration::from_secs(10),
        axum::body::to_bytes(response.into_body(), 1024 * 1024),
    )
    .await
    .unwrap()
    .unwrap();
    server.abort();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "fixture must actually continue"
    );
    if privacy {
        assert!(!continued_bodies.lock().unwrap()[0]
            .windows("张三".len())
            .any(|w| w == "张三".as_bytes()));
        assert!(
            !String::from_utf8_lossy(&bytes).contains("⟦PM_"),
            "new continuation mappings must reach downstream restoration"
        );
    }
    let events = drain_events(&mut receiver);
    let finishes: Vec<_> = events
        .iter()
        .filter(|e| e["payload"]["action"] == "finished")
        .collect();
    assert_eq!(finishes.len(), 2);
    assert_eq!(finishes[0]["payload"]["attempt"]["credential_id"], first_id);
    assert_eq!(
        finishes[0]["payload"]["charge"],
        json!({"amount_micros":125000,"currency":"usd"})
    );
    assert_eq!(
        finishes[1]["payload"]["attempt"]["credential_id"],
        second_id
    );
    let expected = if second_usage.get("cost_cny").is_some() {
        json!({"amount_micros":250000,"currency":"cny"})
    } else if second_usage.get("cost_usd").is_some() {
        json!({"amount_micros":250000,"currency":"usd"})
    } else {
        Value::Null
    };
    assert_eq!(
        finishes[1]["payload"]["charge"], expected,
        "B must not inherit A's price or currency"
    );
    let rows:Vec<(String,Option<i64>,Option<i64>)>=sqlx::query_as("SELECT route_credential_id,price_usd_micros,price_cny_micros FROM usage_events WHERE metric_type='request' ORDER BY rowid")
        .fetch_all(&state.pool).await.unwrap();
    assert_eq!(
        rows.len(),
        2,
        "one usage settlement per actual upstream attempt"
    );
    assert_eq!(rows[0], (first_id, Some(125000), None));
    assert_eq!(rows[1].0, second_id);
    assert_eq!(
        rows[1].1,
        if second_usage.get("cost_usd").is_some() {
            Some(250000)
        } else {
            None
        }
    );
    assert_eq!(
        rows[1].2,
        if second_usage.get("cost_cny").is_some() {
            Some(250000)
        } else {
            None
        }
    );
}
#[tokio::test]
async fn pii_continuation_new_records_reach_real_downstream_and_usage_is_per_attempt() {
    continuation_case(json!({"cost_usd":0.25}), false, true).await;
}
#[tokio::test]
async fn live_continuation_a_priced_b_unpriced_has_no_phantom_b_charge() {
    continuation_case(json!({}), false, false).await;
}
#[tokio::test]
async fn live_continuation_each_account_gets_its_own_currency() {
    continuation_case(json!({"cost_cny":0.25}), false, false).await;
}
#[tokio::test]
async fn live_continuation_same_account_settles_each_round_once() {
    continuation_case(json!({"cost_usd":0.25}), true, false).await;
}

#[tokio::test]
async fn pii_interleaved_sse_items_do_not_join_other_items_or_swallow_an_unfinished_tail() {
    let credential = SelectedCredential {
        id: "echo".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "echo".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: "{}".into(),
        config_json: "{}".into(),
    };
    let records = std::collections::HashMap::from([
        ("⟦PM_123456⟧".into(), "张三".into()),
        ("⟦PM_abcdef⟧".into(), "李四".into()),
    ]);
    let mut frames = String::new();
    for (item, delta) in [
        ("A", "⟦PM_12"),
        ("B", "⟦PM_abc"),
        ("A", "3456⟧"),
        ("B", "def⟧"),
        ("C", "⟦PM_12"),
    ] {
        frames += &format!(
            "data: {}\n\n",
            json!({"type":"response.output_text.delta","item_id":item,"delta":delta})
        );
    }
    frames += "data: [DONE]\n\n";
    let output = apply_plugin_stream_response(
        Body::from(frames),
        &credential,
        "codex",
        "/v1/responses",
        &HeaderMap::new(),
        records,
    );
    let bytes = axum::body::to_bytes(output, 1024 * 1024).await.unwrap();
    let mut framer = SseFramer::new();
    let events = framer.push(&bytes);
    let mut texts = std::collections::HashMap::<String, String>::new();
    for event in events {
        if let Ok(value) = serde_json::from_str::<Value>(&event) {
            if let (Some(id), Some(delta)) = (value["item_id"].as_str(), value["delta"].as_str()) {
                texts.entry(id.into()).or_default().push_str(delta);
            }
        }
    }
    assert_eq!(texts["A"], "张三");
    assert_eq!(texts["B"], "李四");
    assert_eq!(
        texts["C"], "⟦PM_12",
        "unfinished literal tail must be flushed on terminal"
    );
}

#[tokio::test]
async fn pii_sse_chat_and_claude_channels_restore_without_crossing_or_losing_eof() {
    let credential = SelectedCredential {
        id: "echo".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "echo".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: "{}".into(),
        config_json: "{}".into(),
    };
    let records = std::collections::HashMap::from([("⟦PM_123456⟧".into(), "张三".into())]);
    for claude in [false, true] {
        let mut frames = String::new();
        for (index, delta) in [
            (0, "⟦PM_12"),
            (1, "unrelated ⟦not-a-token"),
            (0, "3456⟧"),
            (2, "⟦PM_12"),
        ] {
            let event = if claude {
                json!({"type":"content_block_delta","index":index,"delta":{"type":"text_delta","text":delta}})
            } else {
                json!({"choices":[{"index":index,"delta":{"content":delta},"finish_reason":null}]})
            };
            frames += &format!("data: {event}\n\n");
        }
        // EOF, deliberately without a terminal event.
        let output = apply_plugin_stream_response(
            Body::from(frames),
            &credential,
            "codex",
            "/v1/responses",
            &HeaderMap::new(),
            records.clone(),
        );
        let bytes = axum::body::to_bytes(output, 1024 * 1024).await.unwrap();
        let mut framer = SseFramer::new();
        let mut texts = std::collections::HashMap::<u64, String>::new();
        for payload in framer.push(&bytes) {
            let value: Value = serde_json::from_str(&payload).unwrap();
            if claude {
                texts
                    .entry(value["index"].as_u64().unwrap())
                    .or_default()
                    .push_str(value["delta"]["text"].as_str().unwrap());
            } else {
                for choice in value["choices"].as_array().unwrap() {
                    texts
                        .entry(choice["index"].as_u64().unwrap())
                        .or_default()
                        .push_str(choice["delta"]["content"].as_str().unwrap());
                }
            }
        }
        assert_eq!(texts[&0], "张三");
        assert_eq!(texts[&1], "unrelated ⟦not-a-token");
        assert_eq!(texts[&2], "⟦PM_12");
    }
}

#[test]
fn pii_chat_terminal_delta_completes_its_held_placeholder_before_flushing() {
    let records = std::collections::HashMap::from([("⟦PM_123456⟧".into(), "张三".into())]);
    let mut restorer = PrivacySseRestorer::new(records.into());
    let a = restorer.rewrite(&format!(
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":{"content":"⟦PM_12"},"finish_reason":null}]})
    ));
    let b = restorer.rewrite(&format!(
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":{"content":"3456⟧"},"finish_reason":"stop"}]})
    ));
    let mut framer = SseFramer::new();
    let text: String = framer
        .push(format!("{a}{b}").as_bytes())
        .into_iter()
        .map(|payload| {
            serde_json::from_str::<Value>(&payload).unwrap()["choices"][0]["delta"]["content"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(text, "张三");
    assert!(restorer.pending.is_empty());
}
#[test]
fn pii_done_flushes_only_its_own_item_content_and_text_channel() {
    let records = std::collections::HashMap::from([("⟦PM_123456⟧".into(), "张三".into())]);
    let mut restorer = PrivacySseRestorer::new(records.into());
    let mut output = String::new();
    for value in [
        json!({"type":"response.output_text.delta","item_id":"A","output_index":0,"content_index":0,"delta":"⟦PM_12"}),
        json!({"type":"response.output_text.delta","item_id":"A","output_index":0,"content_index":1,"delta":"⟦PM_12"}),
        json!({"type":"response.output_text.done","item_id":"A","output_index":0,"content_index":0,"text":"⟦PM_12"}),
        json!({"type":"response.output_text.delta","item_id":"A","output_index":0,"content_index":1,"delta":"3456⟧"}),
    ] {
        output.push_str(&restorer.rewrite(&format!("data: {value}\n\n")));
    }
    let mut framer = SseFramer::new();
    let text: String = framer
        .push(output.as_bytes())
        .into_iter()
        .map(|payload| serde_json::from_str::<Value>(&payload).unwrap())
        .filter(|value| {
            value["type"] == "response.output_text.delta" && value["content_index"] == 1
        })
        .map(|value| value["delta"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(text, "张三");
}
#[test]
fn pii_sse_holdback_is_bounded_and_error_flush_sequence_is_monotonic() {
    let records = std::collections::HashMap::from([("⟦PM_123456⟧".into(), "张三".into())]);
    let mut restorer = PrivacySseRestorer::new(records.into());
    let mut output = String::new();
    for index in 0..150 {
        output.push_str(&restorer.rewrite(&format!("data: {}\n\n",json!({"type":"response.output_text.delta","item_id":format!("item-{index}"),"sequence_number":index,"delta":"⟦PM_12"}))));
        assert!(restorer.pending.len() <= 128);
        assert!(restorer
            .pending
            .values()
            .all(|tail| tail.suffix.len() < "⟦PM_123456⟧".len()));
    }
    output.push_str(
        &restorer.rewrite("event: error\ndata: {\"error\":{\"message\":\"interrupted\"}}\n\n"),
    );
    assert!(
        restorer.pending.is_empty(),
        "an error must flush all held literal prefixes"
    );
    let mut framer = SseFramer::new();
    let mut previous = None;
    let mut literal_count = 0;
    for payload in framer.push(output.as_bytes()) {
        let value: Value = serde_json::from_str(&payload).unwrap();
        if value["delta"] == "⟦PM_12" {
            literal_count += 1;
        }
        if let Some(sequence) = value["sequence_number"].as_u64() {
            if let Some(last) = previous {
                assert!(sequence > last);
            }
            previous = Some(sequence);
        }
    }
    assert_eq!(literal_count, 150);
}

#[tokio::test]
async fn pii_inactive_stream_preserves_raw_chunk_latency_and_can_activate_for_continuation() {
    let credential = SelectedCredential {
        id: "echo".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "echo".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: "{}".into(),
        config_json: "{}".into(),
    };
    let context = PrivacyRestoreContext::default();
    let (sender, receiver) =
        tokio::sync::mpsc::unbounded_channel::<Result<axum::body::Bytes, std::io::Error>>();
    let input = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|chunk| (chunk, receiver))
    });
    let output = apply_plugin_stream_response(
        Body::from_stream(input),
        &credential,
        "codex",
        "/v1/responses",
        &HeaderMap::new(),
        context.clone(),
    );
    let mut output = output.into_data_stream();
    let raw = axum::body::Bytes::from_static(b"data: {\"delta\":\"unmasked\"}\r\n");
    sender.send(Ok(raw.clone())).unwrap();
    let chunk = tokio::time::timeout(
        Duration::from_millis(200),
        futures_util::StreamExt::next(&mut output),
    )
    .await
    .expect("inactive privacy must not wait for a complete SSE frame")
    .unwrap()
    .unwrap();
    assert_eq!(
        chunk, raw,
        "without pipeline/privacy the wire bytes remain untouched"
    );
    // Finish the raw event while still inactive. Continuation can then install
    // records before emitting its own independent complete events.
    sender
        .send(Ok(axum::body::Bytes::from_static(b"\r\n")))
        .unwrap();
    assert_eq!(
        futures_util::StreamExt::next(&mut output)
            .await
            .unwrap()
            .unwrap(),
        "\r\n"
    );
    context.extend(std::collections::HashMap::from([(
        "⟦PM_123456⟧".into(),
        "张三".into(),
    )]));
    sender
        .send(Ok(axum::body::Bytes::from(format!(
            "data: {}\n\n",
            json!({"type":"response.output_text.delta","item_id":"next","delta":"⟦PM_12"})
        ))))
        .unwrap();
    sender
        .send(Ok(axum::body::Bytes::from(format!(
            "data: {}\n\ndata: [DONE]\n\n",
            json!({"type":"response.output_text.delta","item_id":"next","delta":"3456⟧"})
        ))))
        .unwrap();
    drop(sender);
    let mut bytes = Vec::new();
    while let Some(chunk) = futures_util::StreamExt::next(&mut output).await {
        bytes.extend_from_slice(&chunk.unwrap());
    }
    let mut framer = SseFramer::new();
    let text: String = framer
        .push(&bytes)
        .into_iter()
        .map(|payload| {
            serde_json::from_str::<Value>(&payload).unwrap()["delta"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    assert_eq!(text, "张三");
}

#[tokio::test]
async fn pii_model_failure_stops_before_any_upstream_or_credential_fallback() {
    let (state, _, _) = fixture("http://127.0.0.1:1", json!({"interface_format":"openai-responses"})).await;
    let temp = tempfile::tempdir().unwrap();
    let paths = crate::paths::AppPaths::from_data_dir(temp.path().into());
    let manager = std::sync::Arc::new(crate::services::pii_model::runtime::PiiModelManager::default());
    manager.configure(paths.clone());
    manager.set_enabled(true, 80);
    state.privacy_settings.write().unwrap().model = Some(manager);
    let (headers, _) = request("sk-activity-fixture.zcode", false);
    let err = forward_request(
        &state, Method::POST, headers, "/v1/responses".parse().unwrap(),
        Body::from(json!({"model":"activity-model","input":"private-sensitive-body"}).to_string()),
    ).await.expect_err("blocked locally");
    assert!(err.starts_with("route_proxy.pii_detection_failed"), "{err}");
    assert!(!err.contains("private-sensitive-body"));
    assert!(!paths.data_dir.join("pii-model").exists());
}
