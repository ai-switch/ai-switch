use super::*;
#[tokio::test]
async fn official_provider_refresh_uses_vendor_metadata_in_unified_pool() {
    let pool = crate::database::create_memory_pool().await.unwrap();
    crate::database::run_migrations(&pool).await.unwrap();
    for (vendor, config) in [
        (
            "gemini",
            json!({"type":"gemini", "raw":{"expiry_date":1000}}),
        ),
        ("grok", json!({"type":"grok", "expired":true})),
    ] {
        let credential = SelectedCredential {
            id: format!("fixture-{vendor}"),
            platform: "codex".into(),
            kind: "official".into(),
            display_name: "fixture".into(),
            status: "ok".into(),
            route_priority: 0,
            max_concurrency: 1,
            secret_payload_json: json!({"access_token":"fixture-private-access"}).to_string(),
            config_json: config.to_string(),
        };
        let error = maybe_refresh_official_credential(&pool, &credential, None)
            .await
            .expect_err("expired vendor access must not silently skip refresh");
        assert!(error.contains("refresh_token"));
        assert!(!error.contains("fixture-private-access"));
    }
}

#[tokio::test]
async fn global_privacy_masking_is_optional_and_retains_per_account_records() {
    let credential = SelectedCredential {
        id: "mask".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "mask".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: json!({"api_key":"private-key"}).to_string(),
        config_json: json!({"base_url":"https://example.com","interface_format":"openai"})
            .to_string(),
    };
    let mut request = build_upstream_request_with_bridge(
        &credential,
        "codex",
        "/v1/chat/completions",
        None,
        HeaderMap::new(),
        br#"{"model":"x","messages":[{"role":"user","content":"hello person@example.com"}]}"#,
        TurnReminderMode::Apply,
    )
    .unwrap();
    let settings = std::sync::RwLock::new(
        crate::services::privacy_mask_service::GlobalPrivacySettings::default(),
    );
    let original = request.body.clone();
    apply_global_privacy(&mut request, &settings, None)
        .await
        .unwrap();
    assert_eq!(request.body, original);
    request
        .privacy_records
        .insert("previous-placeholder".into(), "previous-value".into());
    settings.write().unwrap().enabled = true;
    apply_global_privacy(&mut request, &settings, None)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&request.body).contains("person@example.com"));
    assert_eq!(
        request.privacy_records["previous-placeholder"],
        "previous-value"
    );
    assert!(request
        .privacy_records
        .values()
        .any(|value| value == "person@example.com"));
}

#[tokio::test]
async fn global_privacy_preserves_multipart_transcription_bytes_and_empty_bodies() {
    let credential = SelectedCredential {
        id: "audio".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "audio".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: json!({"api_key":"private-key"}).to_string(),
        config_json: json!({"base_url":"https://example.com/v1","interface_format":"openai"})
            .to_string(),
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("multipart/form-data; boundary=offline"),
    );
    let body = b"--offline\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n--offline\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF\x00\xffperson@example.com\r\n--offline--\r\n";
    let mut request = build_upstream_request_with_bridge(
        &credential,
        "codex",
        "/v1/audio/transcriptions",
        None,
        headers,
        body,
        TurnReminderMode::Apply,
    )
    .unwrap();
    let settings = std::sync::RwLock::new(
        crate::services::privacy_mask_service::GlobalPrivacySettings {
            enabled: true,
            ..Default::default()
        },
    );
    let original_headers = request.headers.clone();
    apply_global_privacy(&mut request, &settings, None)
        .await
        .expect("JSON-only privacy rules must not disable binary audio");
    assert_eq!(request.body, body);
    assert_eq!(request.headers, original_headers);
    assert!(request.privacy_records.is_empty());
    request.body.clear();
    request.headers.remove(axum::http::header::CONTENT_TYPE);
    apply_global_privacy(&mut request, &settings, None)
        .await
        .expect("empty requests have nothing to mask");
    assert!(request.body.is_empty());
    request.body = b"invalid-json".to_vec();
    request.headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    assert!(
        apply_global_privacy(&mut request, &settings, None)
            .await
            .is_err(),
        "declared JSON must not silently bypass masking"
    );
}

fn pii_test_request(text: &str) -> BuiltUpstreamRequest {
    let credential = SelectedCredential {
        id: "pii-model-fixture".into(),
        platform: "codex".into(),
        kind: "api".into(),
        display_name: "fixture".into(),
        status: "ok".into(),
        route_priority: 0,
        max_concurrency: 1,
        secret_payload_json: json!({"api_key":"private-key"}).to_string(),
        config_json: json!({"base_url":"https://example.com","interface_format":"openai"})
            .to_string(),
    };
    build_upstream_request_with_bridge(
        &credential,
        "codex",
        "/v1/chat/completions",
        None,
        HeaderMap::new(),
        &serde_json::to_vec(&json!({"model":"x","messages":[{"role":"user","content":text}]}))
            .unwrap(),
        TurnReminderMode::Apply,
    )
    .unwrap()
}

#[tokio::test]
async fn pii_model_unavailable_blocks_before_forwarding_and_never_downloads() {
    let temp = tempfile::tempdir().unwrap();
    let paths = crate::paths::AppPaths::from_data_dir(temp.path().into());
    let model =
        std::sync::Arc::new(crate::services::pii_model::runtime::PiiModelManager::default());
    model.configure(paths.clone());
    model.set_enabled(true, 80);
    let settings = std::sync::RwLock::new(
        crate::services::privacy_mask_service::GlobalPrivacySettings {
            enabled: true,
            model: Some(model.clone()),
            ..Default::default()
        },
    );
    for enabled in [true, false] {
        settings.write().unwrap().enabled = enabled;
        let mut request = pii_test_request("hello 张三 person@example.com");
        let err = apply_global_privacy(&mut request, &settings, None)
            .await
            .expect_err("an explicitly enabled detector must never silently fail open");
        assert!(err.starts_with("route_proxy.pii_detection_failed"), "{err}");
        assert!(!err.contains("张三") && !err.contains("person@example.com"));
        assert!(!paths.data_dir.join("pii-model").exists());
    }
    settings.write().unwrap().model = None;
    settings.write().unwrap().enabled = true;
    let mut request = pii_test_request("hello 张三 person@example.com");
    apply_global_privacy(&mut request, &settings, None)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&request.body).contains("person@example.com"));
    assert!(String::from_utf8_lossy(&request.body).contains("张三"));
}

#[tokio::test]
#[ignore = "requires explicitly supplied real ONNX Runtime; run separately with AI_SWITCH_TEST_ORT_LIBRARY"]
async fn pii_real_fixture_masks_in_proxy_restores_response_and_redacts_audit() {
    use crate::services::privacy_mask_service::{
        privacy_mask_insights, restore_placeholders, restore_placeholders_stream,
        GlobalPrivacySettings,
    };
    let model = crate::services::pii_model::runtime::test_support::manager();
    let settings = std::sync::RwLock::new(GlobalPrivacySettings {
        enabled: false,
        model: Some(model),
        ..Default::default()
    });
    let pool = crate::database::create_memory_pool().await.unwrap();
    crate::database::run_migrations(&pool).await.unwrap();
    let mut request = pii_test_request("hello 😀 张三 world");
    request
        .privacy_records
        .insert("old-placeholder".into(), "old-value".into());
    request.headers.insert(
        axum::http::header::CONTENT_LENGTH,
        HeaderValue::from_static("123"),
    );
    apply_global_privacy(&mut request, &settings, Some((&pool, "codex")))
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    let masked = body["messages"][0]["content"].as_str().unwrap();
    assert!(
        !masked.contains("张三"),
        "model-only privacy must run even with regex disabled"
    );
    assert!(masked.contains("⟦PM_"));
    assert_eq!(request.privacy_records["old-placeholder"], "old-value");
    assert!(!request
        .headers
        .contains_key(axum::http::header::CONTENT_LENGTH));
    assert_eq!(
        restore_placeholders(masked, &request.privacy_records),
        "hello 😀 张三 world"
    );
    let split = masked.find('⟧').unwrap();
    let mut pending = String::new();
    let restored =
        restore_placeholders_stream(&mut pending, &masked[..split], &request.privacy_records)
            + &restore_placeholders_stream(
                &mut pending,
                &masked[split..],
                &request.privacy_records,
            );
    assert_eq!(restored, "hello 😀 张三 world");
    assert!(pending.is_empty());
    let rows = privacy_mask_insights(&pool, 50).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].rule_kind, "model:NAME");
    assert_eq!(rows[0].char_length, 2);
    assert!(rows[0].prefix.is_empty());
    assert!(!rows[0].placeholder.contains("张三"));
}
