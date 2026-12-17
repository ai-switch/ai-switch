use super::*;
use crate::database::{create_memory_pool, run_migrations};
use crate::services::route_config_service::RouteConfigService;
use serde_json::json;

async fn fixture() -> (
    tempfile::TempDir,
    AppPaths,
    SqlitePool,
    ConfigWriteRuntimeState,
) {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(root.path().join("data"));
    paths.ensure().await.unwrap();
    let pool = create_memory_pool().await.unwrap();
    run_migrations(&pool).await.unwrap();
    (root, paths, pool, ConfigWriteRuntimeState::default())
}

async fn api_account(pool: &SqlitePool, platform: &str, key: &str) -> String {
    RouteCredentialRepository::create(pool, platform, "api", key, None, "ok", None,
        &json!({"api_key":key}).to_string(),
        &json!({"base_url":"https://upstream.example/v1", "interface_format": if platform=="codex" {"openai-responses"} else {"anthropic"},
          "model_mappings":[{"from":"alias","to":"native-model"}]}).to_string(), "{}")
        .await.unwrap().id
}

#[tokio::test]
async fn switching_accounts_is_one_to_one_and_status_has_no_secrets() {
    let (root, paths, pool, runtime) = fixture().await;
    let a = api_account(&pool, "codex", "secret-a").await;
    let b = api_account(&pool, "codex", "secret-b").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &a)
        .await
        .unwrap();
    let result = DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &b)
        .await
        .unwrap();
    assert_eq!(result.credential_id, b);
    let statuses = DirectModeService::statuses(&pool).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].status, "active");
    let public = serde_json::to_string(&statuses).unwrap();
    assert!(!public.contains("secret-b"));
    assert!(!public.contains("auth_backup"));
    let config = std::fs::read_to_string(root.path().join(".codex/config.toml")).unwrap();
    assert!(config.contains("secret-b"));
    assert!(!config.contains("secret-a"));
}

#[tokio::test]
async fn only_checked_client_leaves_direct_mode_and_original_auth_is_restored() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".claude")).unwrap();
    let original = br#"{"claudeAiOauth":{"accessToken":"original"},"other":{"keep":true}}"#;
    std::fs::write(root.path().join(".claude/.credentials.json"), original).unwrap();
    let a = api_account(&pool, "codex", "codex-secret").await;
    let b = api_account(&pool, "claude", "claude-secret").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &a)
        .await
        .unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &b)
        .await
        .unwrap();
    let codex_config = std::fs::read(root.path().join(".codex/config.toml")).unwrap();
    let codex_auth = std::fs::read(root.path().join(".codex/auth.json")).unwrap();
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "claude",
        root.path(),
        Some(&["claude_code".into()]),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(root.path().join(".codex/config.toml")).unwrap(),
        codex_config
    );
    assert_eq!(
        std::fs::read(root.path().join(".codex/auth.json")).unwrap(),
        codex_auth
    );
    let statuses = DirectModeService::statuses(&pool).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].client_key, "codex");
    let restored: serde_json::Value = serde_json::from_slice(
        &std::fs::read(root.path().join(".claude/.credentials.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(restored["claudeAiOauth"]["accessToken"], "original");
    let config = std::fs::read_to_string(root.path().join(".claude/settings.json")).unwrap();
    assert!(!config.contains("claude-secret"));
    assert!(config.contains("19527"));
}

#[tokio::test]
async fn automatic_route_rewrites_preserve_direct_clients() {
    let (root, paths, pool, runtime) = fixture().await;
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "codex",
        root.path(),
        Some(&["codex".into()]),
    )
    .await
    .unwrap();
    let a = api_account(&pool, "codex", "direct-secret").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &a)
        .await
        .unwrap();
    let config = std::fs::read(root.path().join(".codex/config.toml")).unwrap();
    RouteConfigService::write_existing_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19528",
        root.path(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(root.path().join(".codex/config.toml")).unwrap(),
        config
    );
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "active"
    );
}

#[tokio::test]
async fn invalid_auth_preserves_all_files_and_does_not_record_direct_mode() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".codex")).unwrap();
    std::fs::write(
        root.path().join(".codex/config.toml"),
        "model_provider = \"ai-switch\"\n",
    )
    .unwrap();
    std::fs::write(root.path().join(".codex/auth.json"), "invalid").unwrap();
    let a = api_account(&pool, "codex", "test-secret").await;
    assert!(
        DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &a)
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join(".codex/config.toml")).unwrap(),
        "model_provider = \"ai-switch\"\n"
    );
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn changed_managed_config_is_not_reported_as_active() {
    let (root, paths, pool, runtime) = fixture().await;
    let a = api_account(&pool, "codex", "test-secret").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &a)
        .await
        .unwrap();
    std::fs::write(
        root.path().join(".codex/config.toml"),
        "model_provider = \"external\"\n",
    )
    .unwrap();
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "changed"
    );
}

#[tokio::test]
async fn state_failure_restores_every_written_file() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("config");
    let b = root.path().join("auth");
    std::fs::write(&a, b"original config").unwrap();
    std::fs::write(&b, b"original auth").unwrap();
    let changes = vec![
        Change {
            location: Location::file(a.clone()),
            before: ConfigWriter::inspect(&a).await.unwrap(),
            after: Some(b"new config".to_vec()),
        },
        Change {
            location: Location::file(b.clone()),
            before: ConfigWriter::inspect(&b).await.unwrap(),
            after: Some(b"new auth".to_vec()),
        },
    ];
    assert!(apply_changes(&changes, async { Err(state_error()) })
        .await
        .is_err());
    assert_eq!(std::fs::read(&a).unwrap(), b"original config");
    assert_eq!(std::fs::read(&b).unwrap(), b"original auth");
}

#[tokio::test]
async fn auth_store_failure_rolls_back_config_and_does_not_persist() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("config");
    let b = root.path().join("auth");
    std::fs::write(&a, b"before").unwrap();
    let absent = ConfigWriter::inspect(&b).await.unwrap();
    // 准备后该路径变为目录，认证写入必然失败。
    std::fs::create_dir(&b).unwrap();
    let changes = vec![
        Change {
            location: Location::file(a.clone()),
            before: ConfigWriter::inspect(&a).await.unwrap(),
            after: Some(b"new".to_vec()),
        },
        Change {
            location: Location::file(b),
            before: absent,
            after: Some(b"token".to_vec()),
        },
    ];
    let called = std::sync::atomic::AtomicBool::new(false);
    assert!(apply_changes(&changes, async {
        called.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    })
    .await
    .is_err());
    assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(std::fs::read(a).unwrap(), b"before");
}

#[tokio::test]
async fn rollback_never_overwrites_external_edits() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("config");
    std::fs::write(&a, b"before").unwrap();
    let changes = vec![Change {
        location: Location::file(a.clone()),
        before: ConfigWriter::inspect(&a).await.unwrap(),
        after: Some(b"ours".to_vec()),
    }];
    let error = apply_changes(&changes, async {
        std::fs::write(&a, b"external").unwrap();
        Err(state_error())
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        AppError::Validation {
            code: "direct_mode.rollback_conflict",
            ..
        }
    ));
    assert_eq!(std::fs::read(a).unwrap(), b"external");
}

#[tokio::test]
async fn codex_official_refresh_is_adopted_before_switching_back_to_api() {
    let (root, paths, pool, runtime) = fixture().await;
    let official=RouteCredentialRepository::create(&pool,"codex","official","official",None,"ok",None,
        &json!({"access_token":"old-at","refresh_token":"old-rt","id_token":"id","account_id":"account"}).to_string(),"{}","{}").await.unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &official.id)
        .await
        .unwrap();
    let auth_path = root.path().join(".codex/auth.json");
    let mut auth: Value = serde_json::from_slice(&std::fs::read(&auth_path).unwrap()).unwrap();
    auth["tokens"]["access_token"] = json!("native-refreshed-at");
    auth["tokens"]["refresh_token"] = json!("native-refreshed-rt");
    std::fs::write(&auth_path, auth.to_string()).unwrap();
    let selected = SelectedCredential {
        id: official.id.clone(),
        platform: "codex".into(),
        kind: "official".into(),
        display_name: "official".into(),
        status: "ok".into(),
        route_priority: 3,
        max_concurrency: 5,
        secret_payload_json: official.secret_payload_json,
        config_json: official.config_json,
    };
    let refreshed = crate::services::route_proxy_service::maybe_refresh_official_credential(
        &pool, &selected, None,
    )
    .await
    .unwrap();
    assert!(refreshed
        .secret_payload_json
        .contains("native-refreshed-at"));
    let api = api_account(&pool, "codex", "api-key").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &api)
        .await
        .unwrap();
    let saved = RouteCredentialRepository::get(&pool, &official.id)
        .await
        .unwrap();
    assert!(saved.secret_payload_json.contains("native-refreshed-rt"));
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(auth_path).unwrap()).unwrap()["auth_mode"],
        "apikey"
    );
}

#[tokio::test]
async fn claude_api_official_and_router_switch_without_losing_other_credentials() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".claude")).unwrap();
    std::fs::write(
        root.path().join(".claude/.credentials.json"),
        r#"{"other":{"keep":true}}"#,
    )
    .unwrap();
    let api = api_account(&pool, "claude", "api-key").await;
    let official = RouteCredentialRepository::create(
        &pool,
        "claude",
        "official",
        "official",
        None,
        "ok",
        None,
        r#"{"access_token":"at","refresh_token":"rt"}"#,
        r#"{"expired":"2099-01-01T00:00:00Z","scopes":["user:inference","user:profile"]}"#,
        "{}",
    )
    .await
    .unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &api)
        .await
        .unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &official.id)
        .await
        .unwrap();
    let auth_path = root.path().join(".claude/.credentials.json");
    let auth: Value = serde_json::from_slice(&std::fs::read(&auth_path).unwrap()).unwrap();
    assert_eq!(auth["claudeAiOauth"]["accessToken"], "at");
    assert_eq!(auth["other"]["keep"], true);
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "claude",
        root.path(),
        Some(&["claude_code".into()]),
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(&auth_path).unwrap()).unwrap(),
        json!({"other":{"keep":true}})
    );
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn corrupt_auth_backup_keeps_direct_mode_and_files_untouched() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".codex")).unwrap();
    std::fs::write(root.path().join(".codex/auth.json"), "{}").unwrap();
    let api = api_account(&pool, "codex", "api-key").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &api)
        .await
        .unwrap();
    let row = record(&pool, "codex").await.unwrap().unwrap();
    std::fs::write(row.auth_backup_path.unwrap(), b"corrupt backup").unwrap();
    let before = std::fs::read(root.path().join(".codex/config.toml")).unwrap();
    assert!(RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "codex",
        root.path(),
        Some(&["codex".into()])
    )
    .await
    .is_err());
    assert_eq!(
        std::fs::read(root.path().join(".codex/config.toml")).unwrap(),
        before
    );
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "active"
    );
}

async fn codex_official(pool: &SqlitePool) -> String {
    RouteCredentialRepository::create(
        pool,
        "codex",
        "official",
        "official",
        None,
        "ok",
        None,
        r#"{"access_token":"at","refresh_token":"rt","id_token":"id","account_id":"account"}"#,
        "{}",
        "{}",
    )
    .await
    .unwrap()
    .id
}

#[tokio::test]
async fn official_model_change_does_not_prevent_explicit_return_to_router() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = codex_official(&pool).await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &id)
        .await
        .unwrap();
    let path = root.path().join(".codex/config.toml");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("model = \"gpt-user-selected\"\n{original}")).unwrap();
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "codex",
        root.path(),
        Some(&["codex".into()]),
    )
    .await
    .unwrap();
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn official_login_changed_externally_is_not_reported_as_active() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = codex_official(&pool).await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &id)
        .await
        .unwrap();
    let path = root.path().join(".codex/auth.json");
    let mut auth: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    auth["tokens"]["account_id"] = json!("another-account");
    std::fs::write(&path, auth.to_string()).unwrap();
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "changed"
    );
}

#[tokio::test]
async fn unchecked_native_client_is_untouched_when_writing_another_codex_client() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = api_account(&pool, "codex", "direct-key").await;
    crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
        &pool,
        "codex",
        std::slice::from_ref(&id),
    )
    .await
    .unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &id)
        .await
        .unwrap();
    let before_config = std::fs::read(root.path().join(".codex/config.toml")).unwrap();
    let before_auth = std::fs::read(root.path().join(".codex/auth.json")).unwrap();
    let before_status = DirectModeService::statuses(&pool).await.unwrap();
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "codex",
        root.path(),
        Some(&["zcode".into()]),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(root.path().join(".codex/config.toml")).unwrap(),
        before_config
    );
    assert_eq!(
        std::fs::read(root.path().join(".codex/auth.json")).unwrap(),
        before_auth
    );
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap(),
        before_status
    );
    assert!(!root
        .path()
        .join(".codex/ai-switch-model-catalog.json")
        .exists());
    assert!(root.path().join(".zcode/v2/provider_config.json").exists());
}

#[tokio::test]
async fn database_failure_restores_files_and_leaves_no_active_binding() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".codex")).unwrap();
    std::fs::write(
        root.path().join(".codex/config.toml"),
        b"model_provider = \"openai\"\n",
    )
    .unwrap();
    std::fs::write(root.path().join(".codex/auth.json"), b"{}").unwrap();
    let id = api_account(&pool, "codex", "direct-key").await;
    sqlx::query("CREATE TRIGGER reject_direct_state BEFORE INSERT ON client_direct_modes BEGIN SELECT RAISE(ABORT, 'fixture'); END").execute(&pool).await.unwrap();
    assert!(
        DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &id)
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read(root.path().join(".codex/config.toml")).unwrap(),
        b"model_provider = \"openai\"\n"
    );
    assert_eq!(
        std::fs::read(root.path().join(".codex/auth.json")).unwrap(),
        b"{}"
    );
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[test]
fn gemini_identity_requires_a_matching_nonempty_native_or_account_token() {
    assert!(!same_gemini_account(&json!({}), &json!({})));
    assert!(same_gemini_account(
        &json!({"refresh_token":"same-refresh"}),
        &json!({"refresh_token":"same-refresh"})
    ));
    assert!(!same_gemini_account(
        &json!({"refresh_token":"native-account"}),
        &json!({"refresh_token":"saved-account"})
    ));
}

#[test]
fn an_existing_empty_auth_file_is_restored_as_a_file() {
    let row = Record {
        client_key: "codex".into(),
        credential_id: "credential".into(),
        platform: "codex".into(),
        credential_kind: "official".into(),
        config_path: String::new(),
        auth_location: String::new(),
        config_fingerprint: String::new(),
        config_backup_path: None,
        auth_backup_path: None,
        auth_slot: None,
        updated_at: String::new(),
    };
    assert_eq!(
        restore_auth(&row, Some(br#"{"OPENAI_API_KEY":"test"}"#), Some(b"{}")).unwrap(),
        Some(b"{}".to_vec())
    );
}

#[tokio::test]
async fn official_logout_does_not_block_an_explicit_new_direct_account() {
    let (root, paths, pool, runtime) = fixture().await;
    let official = codex_official(&pool).await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &official)
        .await
        .unwrap();
    std::fs::remove_file(root.path().join(".codex/auth.json")).unwrap();
    let api = api_account(&pool, "codex", "new-api-key").await;
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &api)
        .await
        .unwrap();
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].credential_id,
        api
    );
    let old = RouteCredentialRepository::get(&pool, &official)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&old.secret_payload_json).unwrap()["account_id"],
        "account"
    );
}

#[tokio::test]
async fn review_restore_same_official_keeps_rotated_tokens() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = codex_official(&pool).await;
    std::fs::create_dir_all(root.path().join(".codex")).unwrap();
    let path = root.path().join(".codex/auth.json");
    std::fs::write(&path,json!({"auth_mode":"chatgpt","tokens":{"access_token":"at","refresh_token":"rt","id_token":"id","account_id":"account"}}).to_string()).unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &id)
        .await
        .unwrap();
    let mut auth: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    auth["tokens"]["refresh_token"] = json!("rotated");
    auth["tokens"]["access_token"] = json!("new-at");
    std::fs::write(&path, auth.to_string()).unwrap();
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "codex",
        root.path(),
        Some(&["codex".into()]),
    )
    .await
    .unwrap();
    let restored: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(restored["tokens"]["refresh_token"], "rotated");
}

#[tokio::test]
async fn review_refresh_lock_allows_other_accounts_and_status_reads() {
    let _first = DirectModeService::refresh_guard("review-client", "account-a").await;
    let sibling = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        DirectModeService::refresh_guard("review-client", "account-b"),
    )
    .await;
    assert!(sibling.is_ok(), "无关账号不能被网络刷新阻塞");
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(200),
        DirectModeService::status_guard("review-client")
    )
    .await
    .is_ok());
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(20),
        DirectModeService::refresh_guard("review-client", "account-a")
    )
    .await
    .is_err());
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(20),
        DirectModeService::authentication_guard("review-client")
    )
    .await
    .is_err());
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(200),
        DirectModeService::authentication_guard("other-client")
    )
    .await
    .is_ok());
}

#[tokio::test]
async fn review_claude_baseline_follows_multiple_token_rotations() {
    let (root, paths, pool, runtime) = fixture().await;
    std::fs::create_dir_all(root.path().join(".claude")).unwrap();
    let path = root.path().join(".claude/.credentials.json");
    std::fs::write(&path,json!({"claudeAiOauth":{"accessToken":"at","refreshToken":"rt","expiresAt":4070908800000i64,"scopes":["user:inference"]},"other":"keep"}).to_string()).unwrap();
    let credential = RouteCredentialRepository::create(
        &pool,
        "claude",
        "official",
        "test",
        None,
        "ok",
        None,
        r#"{"access_token":"at","refresh_token":"rt"}"#,
        r#"{"expired":4070908800,"scopes":["user:inference"]}"#,
        "{}",
    )
    .await
    .unwrap();
    DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &credential.id)
        .await
        .unwrap();
    for token in ["rotation-1", "rotation-2"] {
        let mut auth: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        auth["claudeAiOauth"]["refreshToken"] = json!(token);
        std::fs::write(&path, auth.to_string()).unwrap();
        DirectModeService::enable_for_home(&paths, &pool, &runtime, root.path(), &credential.id)
            .await
            .unwrap();
    }
    RouteConfigService::write_configs_for_home(
        &paths,
        &pool,
        &runtime,
        "http://127.0.0.1:19527",
        "claude",
        root.path(),
        Some(&["claude_code".into()]),
    )
    .await
    .unwrap();
    let auth: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(auth["claudeAiOauth"]["refreshToken"], "rotation-2");
    assert_eq!(auth["other"], "keep");
    assert!(auth.get("aiSwitchDirectCredentialId").is_none());
}

#[tokio::test]
async fn review_waiting_request_reloads_latest_credential() {
    let (root, _paths, pool, _runtime) = fixture().await;
    let _root = root;
    let id = codex_official(&pool).await;
    let row = RouteCredentialRepository::get(&pool, &id).await.unwrap();
    let stale = SelectedCredential {
        id: id.clone(),
        platform: "codex".into(),
        kind: "official".into(),
        display_name: "test".into(),
        status: "ok".into(),
        route_priority: 3,
        max_concurrency: 5,
        secret_payload_json: row.secret_payload_json.clone(),
        config_json: r#"{"expired":1,"token_endpoint":"http://127.0.0.1:1"}"#.into(),
    };
    let guard = DirectModeService::refresh_guard("codex", &id).await;
    let task_pool = pool.clone();
    let task = tokio::spawn(async move {
        crate::services::route_proxy_service::maybe_refresh_official_credential(
            &task_pool, &stale, None,
        )
        .await
    });
    let mut secret: Value = serde_json::from_str(&row.secret_payload_json).unwrap();
    secret["access_token"] = json!("new-valid-token");
    secret["refresh_token"] = json!("new-refresh");
    RouteCredentialRepository::update_secret_and_config(
        &pool,
        &id,
        &secret.to_string(),
        r#"{"expired":4070908800}"#,
    )
    .await
    .unwrap();
    drop(guard);
    let updated = task.await.unwrap().unwrap();
    assert!(updated.secret_payload_json.contains("new-valid-token"));
}

async fn direct_target_account(
    pool: &SqlitePool,
    platform: &str,
    kind: &str,
    provider: &str,
    interface_format: &str,
) -> String {
    let credential = RouteCredentialRepository::create(
        pool,
        platform,
        kind,
        "direct target fixture",
        None,
        "ok",
        None,
        r#"{"api_key":"target-key","access_token":"access","refresh_token":"refresh","id_token":"id","account_id":"account"}"#,
        &json!({"base_url":"https://upstream.example/v1","interface_format":interface_format,"model_mappings":[{"from":"alias","to":"native-model"}]}).to_string(),
        "{}",
    )
    .await
    .unwrap();
    sqlx::query("UPDATE route_credentials SET provider = ? WHERE id = ?")
        .bind(provider)
        .bind(&credential.id)
        .execute(pool)
        .await
        .unwrap();
    credential.id
}

#[tokio::test]
async fn direct_mode_targets_are_bound_to_real_clients_and_protocols() {
    let (root, paths, pool, runtime) = fixture().await;
    for (provider, client, platform) in [
        ("openai", "codex", "codex"),
        ("claude", "claude_code", "claude"),
        ("gemini", "gemini_cli", "gemini"),
        ("grok", "grok", "grok"),
    ] {
        let targets = crate::services::direct_mode_targets::targets_for("official", provider, "{}");
        assert_eq!(targets.len(), 1, "{provider}");
        assert_eq!((targets[0].client_key.as_str(), targets[0].platform.as_str()), (client, platform));
    }
    let id = direct_target_account(&pool, "codex", "api", "custom", "openai").await;
    let status = DirectModeService::enable_for_home_target(
        &paths, &pool, &runtime, root.path(), &id, "opencode", "opencode",
    ).await.unwrap();
    assert_eq!(status.platform, "opencode");
    assert!(!status.restart_required);
    let pi = DirectModeService::enable_for_home_target(
        &paths, &pool, &runtime, root.path(), &id, "pi", "codex",
    ).await.unwrap();
    assert_eq!(pi.client_key, "pi");
    assert_eq!(pi.platform, "codex");
}

#[tokio::test]
async fn direct_mode_migration_supports_scoped_slots() {
    let (_root, _paths, pool, _) = fixture().await;
    let result: Option<String> = sqlx::query_scalar(
        "SELECT name FROM pragma_table_info('client_direct_modes') WHERE name = 'auth_slot'"
    ).fetch_optional(&pool).await.unwrap();
    assert_eq!(result.as_deref(), Some("auth_slot"));
}

#[tokio::test]
async fn targets_map_official_accounts_to_their_native_clients() {
    let (_, _, pool, _) = fixture().await;
    for (provider, client, platform) in [
        ("openai", "codex", "codex"),
        ("claude", "claude_code", "claude"),
        ("gemini", "gemini_cli", "gemini"),
        ("grok", "grok", "grok"),
    ] {
        let id =
            direct_target_account(&pool, "codex", "official", provider, "openai-responses").await;
        let targets = DirectModeService::targets(&pool, &id).await.unwrap();
        assert_eq!(
            targets.len(),
            1,
            "official {provider} must not be offered to other clients"
        );
        assert_eq!(targets[0].client_key, client);
        assert_eq!(targets[0].platform, platform);
    }
}

#[tokio::test]
async fn targets_list_registered_clients_by_api_wire_dialect() {
    let (_, _, pool, _) = fixture().await;
    let cases = [
        ("openai-responses", "codex", &["codex", "zcode"][..]),
        ("anthropic", "claude_code", &["claude_code", "zcode"][..]),
        ("gemini", "gemini_cli", &["gemini_cli", "agy"][..]),
        (
            "openai",
            "opencode",
            &["grok", "opencode", "openclaw", "hermes", "pi", "kimi_code", "minimax_agent"][..],
        ),
    ];
    for (dialect, expected_first, expected_subset) in cases {
        let id = direct_target_account(&pool, "codex", "api", "custom", dialect).await;
        let targets = DirectModeService::targets(&pool, &id).await.unwrap();
        let keys = targets
            .iter()
            .map(|target| target.client_key.as_str())
            .collect::<Vec<_>>();
        assert!(keys.contains(&expected_first), "{dialect}: {keys:?}");
        for expected in expected_subset {
            assert!(
                keys.contains(expected),
                "{dialect} should include {expected}: {keys:?}"
            );
        }
        assert!(
            !keys.contains(&"gemini_cli_env") && !keys.contains(&"agy_launcher"),
            "companion files are not selectable targets"
        );
        if dialect == "gemini" {
            assert_eq!(
                keys,
                ["gemini_cli", "agy"],
                "companion files must not become separate clients"
            );
        }
    }
}

#[tokio::test]
async fn chat_only_clients_are_not_offered_for_responses_accounts() {
    let (_, _, pool, _) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "openai-responses").await;
    let targets = DirectModeService::targets(&pool, &id).await.unwrap();
    for key in ["pi", "kimi_code", "minimax_agent"] {
        assert!(
            !targets.iter().any(|target| target.client_key == key),
            "Chat Completions client {key} cannot consume Responses accounts"
        );
    }
}

#[tokio::test]
async fn chat_only_clients_write_chat_accounts_and_reject_responses_before_writing() {
    for (client, relative_path) in [
        ("pi", ".pi/agent/models.json"),
        ("kimi_code", ".kimi/config.toml"),
        ("minimax_agent", ".mini-agent/config/config.yaml"),
    ] {
        let (root, paths, pool, runtime) = fixture().await;
        let responses =
            direct_target_account(&pool, "codex", "api", "custom", "openai-responses").await;
        DirectModeService::enable_for_home_target(
            &paths,
            &pool,
            &runtime,
            root.path(),
            &responses,
            client,
            "codex",
        )
        .await
        .expect_err("Responses credentials must be rejected before writing Chat configs");
        let path = root.path().join(relative_path);
        assert!(!path.exists(), "rejected {client} write created a config file");
        assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());

        let chat = direct_target_account(&pool, "codex", "api", "custom", "openai").await;
        DirectModeService::enable_for_home_target(
            &paths,
            &pool,
            &runtime,
            root.path(),
            &chat,
            client,
            "codex",
        )
        .await
        .unwrap_or_else(|error| panic!("{client} must accept Chat credentials: {error:?}"));
        let config = std::fs::read_to_string(&path).unwrap();
        assert!(config.contains("https://upstream.example/v1"), "{client}");
        assert!(config.contains("target-key"), "{client}");
        assert!(config.contains("native-model"), "{client}");
        assert!(
            !config.contains("alias"),
            "direct writes need upstream model IDs, not gateway aliases"
        );
        let statuses = DirectModeService::statuses(&pool).await.unwrap();
        assert_eq!(statuses.len(), 1, "{client}");
        assert_eq!(statuses[0].status, "active", "{client}");
    }
}

#[tokio::test]
async fn targets_reject_unknown_providers_and_api_dialects() {
    let (_, _, pool, _) = fixture().await;
    let unknown_official = direct_target_account(
        &pool,
        "codex",
        "official",
        "unmapped-vendor",
        "openai-responses",
    )
    .await;
    let unknown_api = direct_target_account(&pool, "codex", "api", "custom", "unrecognized").await;
    assert!(
        DirectModeService::targets(&pool, &unknown_official)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        DirectModeService::targets(&pool, &unknown_api)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn official_gemini_credentials_are_injected_and_route_files_are_restored_as_a_group() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "official", "gemini", "openai-responses").await;
    let secret = json!({"access_token":"gemini-access","refresh_token":"gemini-refresh"});
    let config = json!({"expired":"2099-01-01T00:00:00Z","raw":{
        "access_token":"gemini-access","refresh_token":"gemini-refresh",
        "token_type":"Bearer","scope":"https://www.googleapis.com/auth/generative-language",
        "expiry_date":4070908800000i64
    }});
    RouteCredentialRepository::update_secret_and_config(
        &pool,
        &id,
        &secret.to_string(),
        &config.to_string(),
    )
    .await
    .unwrap();
    std::fs::create_dir_all(root.path().join(".gemini")).unwrap();
    std::fs::write(root.path().join(".gemini/settings.json"),
        r#"{"security":{"auth":{"selectedType":"gemini-api-key"}},"env":{"GEMINI_API_KEY":"old","OTHER":"keep"},"aiSwitch":{"routeProxy":{"enabled":true}}}"#)
        .unwrap();
    std::fs::write(root.path().join(".gemini/.env"),
        "# user comment\nOTHER=keep\nGEMINI_API_KEY=route-key\nGOOGLE_GEMINI_BASE_URL=http://127.0.0.1:19527\n")
        .unwrap();

    DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "gemini_cli",
        "gemini",
    )
    .await
    .expect("official Gemini account should target the Gemini CLI");

    let auth: serde_json::Value = serde_json::from_slice(
        &std::fs::read(root.path().join(".gemini/oauth_creds.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(auth["access_token"], "gemini-access");
    assert_eq!(auth["refresh_token"], "gemini-refresh");
    assert_eq!(auth["expiry_date"], 4070908800000i64);
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(
        settings["security"]["auth"]["selectedType"],
        "oauth-personal"
    );
    assert_eq!(settings["env"]["OTHER"], "keep");
    assert!(settings["env"].get("GEMINI_API_KEY").is_none());
    assert!(settings["aiSwitch"].get("routeProxy").is_none());
    assert_eq!(
        std::fs::read_to_string(root.path().join(".gemini/.env")).unwrap(),
        "# user comment\nOTHER=keep\n"
    );
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "active"
    );

    let registry = TargetAdapterRegistry::new();
    let input = RouteConfigInput {
        base_url: "http://127.0.0.1:19527".into(),
        route_proxy_key: "route-gemini-key".into(),
        route_proxy_key_aliases: vec![],
        claude_env: Default::default(),
        client_models: vec![],
        codex_keep_login_state: false,
        codex_default_model: None,
    };
    let requests = ["gemini_cli", "gemini_cli_env"]
        .into_iter()
        .map(|target_key| ConfigWriteRequest {
            adapter: registry.by_target_key(target_key).unwrap(),
            home: root.path().to_path_buf(),
            path_context: RouteConfigPathContext::default(),
            input: input.clone(),
        })
        .collect();
    DirectModeService::write_route_group(&paths, &pool, &runtime, requests, false)
        .await
        .unwrap();
    let route_env = std::fs::read_to_string(root.path().join(".gemini/.env")).unwrap();
    assert!(route_env.contains("route-gemini-key"));
    assert!(route_env.contains("OTHER=keep"));
    assert!(!root.path().join(".gemini/oauth_creds.json").exists());
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn api_account_can_write_direct_credentials_through_an_alternate_registered_adapter() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "openai").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"direct-api-key"}"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "opencode",
        "opencode",
    )
    .await
    .expect("OpenCode is registered as an OpenAI-compatible direct target");

    let path = root.path().join(".config/opencode/opencode.json");
    let config = std::fs::read_to_string(path).unwrap();
    assert!(config.contains("https://upstream.example/v1"));
    assert!(config.contains("direct-api-key"));
    assert!(config.contains("native-model"));
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "active"
    );
}

#[tokio::test]
async fn gemini_direct_config_and_env_are_validated_before_either_file_is_written() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "gemini").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"gemini-direct-key"}"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    std::fs::create_dir_all(root.path().join(".gemini")).unwrap();
    std::fs::write(root.path().join(".gemini/.env"), "not an assignment\n").unwrap();

    let error = DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "gemini_cli",
        "gemini",
    )
    .await
    .expect_err("malformed companion env must reject the grouped direct write");
    assert!(matches!(error, crate::error::AppError::Validation { .. }));
    assert!(!root.path().join(".gemini/settings.json").exists());
    assert_eq!(
        std::fs::read_to_string(root.path().join(".gemini/.env")).unwrap(),
        "not an assignment\n"
    );
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn returning_an_alternate_api_client_to_route_preserves_unrelated_settings() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "openai").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"direct-api-key"}"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let client_path = root.path().join(".config/opencode/opencode.json");
    std::fs::create_dir_all(client_path.parent().unwrap()).unwrap();
    std::fs::write(&client_path, r#"{"userSetting":"keep"}"#).unwrap();
    DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "opencode",
        "opencode",
    )
    .await
    .unwrap();

    let adapter = TargetAdapterRegistry::new()
        .by_client_and_platform("opencode", PlatformId::OpenCode)
        .unwrap();
    let request = ConfigWriteRequest {
        adapter,
        home: root.path().to_path_buf(),
        path_context: RouteConfigPathContext::default(),
        input: RouteConfigInput {
            base_url: "http://127.0.0.1:19527".into(),
            route_proxy_key: "route-key".into(),
            route_proxy_key_aliases: vec![],
            claude_env: Default::default(),
            client_models: vec![ClientModel {
                id: "routed-model".into(),
                context_window: 128_000,
                max_output_tokens: 8_192,
                reasoning_levels: vec![],
                supports_image_input: false,
            }],
            codex_keep_login_state: false,
            codex_default_model: None,
        },
    };
    DirectModeService::write_route(&paths, &pool, &runtime, request, false)
        .await
        .unwrap();

    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(client_path).unwrap()).unwrap();
    assert_eq!(config["userSetting"], "keep");
    let rendered = config.to_string();
    assert!(rendered.contains("127.0.0.1:19527"));
    assert!(rendered.contains("route-key"));
    assert!(!rendered.contains("direct-api-key"));
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn enable_rejects_a_target_that_does_not_match_the_account_protocol_before_writing() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "openai-responses").await;
    let error = DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "claude_code",
        "claude",
    )
    .await
    .expect_err("Claude Code cannot receive an OpenAI Responses credential");
    assert!(matches!(
        error,
        crate::error::AppError::Validation {
            code: "direct_mode.target_invalid",
            ..
        }
    ));
    assert!(!root.path().join(".codex/config.toml").exists());
    assert!(!root.path().join(".claude/settings.json").exists());
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn official_grok_credentials_are_written_to_the_native_scoped_auth_store() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "official", "grok", "openai-responses").await;
    let secret = json!({
        "access_token":"grok-access",
        "refresh_token":"grok-refresh",
        "account_id":"grok-user",
        "email":"grok@example.test"
    });
    let config = json!({
        "client_id":"grok-client-id",
        "expired":"2099-01-01T00:00:00Z",
        "principal_type":"Team",
        "principal_id":"team-1",
        "interface_format":"openai-responses",
        "model_mappings":[{"from":"alias","to":"native-model"}]
    });
    RouteCredentialRepository::update_secret_and_config(
        &pool,
        &id,
        &secret.to_string(),
        &config.to_string(),
    )
    .await
    .unwrap();
    std::fs::create_dir_all(root.path().join(".grok")).unwrap();
    std::fs::write(
        root.path().join(".grok/settings.json"),
        r#"{"env":{"XAI_API_KEY":"route","EDITOR":"vim"},"userPreference":true}"#,
    )
    .unwrap();
    std::fs::write(
        root.path().join(".grok/auth.json"),
        r#"{"other-scope":{"key":"preserve","auth_mode":"api_key"}}"#,
    )
    .unwrap();

    DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "grok",
        "grok",
    )
    .await
    .unwrap();

    let auth: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".grok/auth.json")).unwrap())
            .unwrap();
    assert_eq!(
        auth["https://auth.x.ai::grok-client-id"]["key"],
        "grok-access"
    );
    assert_eq!(
        auth["https://auth.x.ai::grok-client-id"]["refresh_token"],
        "grok-refresh"
    );
    assert_eq!(auth["other-scope"]["key"], "preserve");
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".grok/settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["env"]["EDITOR"], "vim");
    assert!(settings["env"].get("XAI_API_KEY").is_none());
    assert_eq!(
        DirectModeService::statuses(&pool).await.unwrap()[0].status,
        "active"
    );

    let request = ConfigWriteRequest {
        adapter: TargetAdapterRegistry::new()
            .by_client_and_platform("grok", PlatformId::Grok)
            .unwrap(),
        home: root.path().to_path_buf(),
        path_context: RouteConfigPathContext::default(),
        input: RouteConfigInput {
            base_url: "http://127.0.0.1:19527".into(),
            route_proxy_key: "route-grok-key".into(),
            route_proxy_key_aliases: vec![],
            claude_env: Default::default(),
            client_models: vec![],
            codex_keep_login_state: false,
            codex_default_model: None,
        },
    };
    DirectModeService::write_route(&paths, &pool, &runtime, request, false)
        .await
        .unwrap();
    let restored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".grok/auth.json")).unwrap())
            .unwrap();
    assert_eq!(restored["other-scope"]["key"], "preserve");
    assert!(restored.get("https://auth.x.ai::grok-client-id").is_none());
    let route_config = std::fs::read_to_string(root.path().join(".grok/settings.json")).unwrap();
    assert!(route_config.contains("route-grok-key"));
    assert!(!route_config.contains("grok-access"));
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn api_handover_preserves_official_auth_restore_point() {
    let (root, paths, pool, runtime) = fixture().await;
    let official = direct_target_account(&pool, "codex", "official", "gemini", "openai-responses").await;
    let official_secret = json!({"access_token":"gemini-access","refresh_token":"gemini-refresh"});
    let official_config = json!({"expired":"2099-01-01T00:00:00Z","raw":{
        "access_token":"gemini-access","refresh_token":"gemini-refresh",
        "token_type":"Bearer","scope":"https://www.googleapis.com/auth/generative-language",
        "expiry_date":4070908800000i64
    }});
    RouteCredentialRepository::update_secret_and_config(
        &pool, &official, &official_secret.to_string(), &official_config.to_string(),
    ).await.unwrap();
    std::fs::create_dir_all(root.path().join(".gemini")).unwrap();
    let original_auth = br#"{"refresh_token":"preexisting-native-session"}"#;
    let auth_path = root.path().join(".gemini/oauth_creds.json");
    std::fs::write(&auth_path, original_auth).unwrap();
    std::fs::write(root.path().join(".gemini/settings.json"), "{}").unwrap();
    std::fs::write(root.path().join(".gemini/.env"), "OTHER=keep\n").unwrap();
    DirectModeService::enable_for_home_target(
        &paths, &pool, &runtime, root.path(), &official, "gemini_cli", "gemini",
    ).await.unwrap();

    let api = direct_target_account(&pool, "codex", "api", "custom", "gemini").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"gemini-upstream-key"}"#)
        .bind(&api)
        .execute(&pool).await.unwrap();
    DirectModeService::enable_for_home_target(
        &paths, &pool, &runtime, root.path(), &api, "gemini_cli", "gemini",
    ).await.unwrap();
    let switched = record(&pool, "gemini_cli").await.unwrap().unwrap();
    assert!(switched.auth_backup_path.is_some(), "the original auth backup must survive an API handover");
    assert_ne!(switched.auth_location, serde_json::to_string(&Location::no_auth()).unwrap());

    let registry = TargetAdapterRegistry::new();
    let input = RouteConfigInput {
        base_url: "http://127.0.0.1:19527".into(),
        route_proxy_key: "route-gemini-key".into(),
        route_proxy_key_aliases: vec![],
        claude_env: Default::default(),
        client_models: vec![],
        codex_keep_login_state: false,
        codex_default_model: None,
    };
    let requests = ["gemini_cli", "gemini_cli_env"].into_iter().map(|target_key| ConfigWriteRequest {
        adapter: registry.by_target_key(target_key).unwrap(),
        home: root.path().to_path_buf(),
        path_context: RouteConfigPathContext::default(),
        input: input.clone(),
    }).collect();
    DirectModeService::write_route_group(&paths, &pool, &runtime, requests, false).await.unwrap();
    let restored_auth: Value = serde_json::from_slice(&std::fs::read(&auth_path).unwrap()).unwrap();
    assert_eq!(restored_auth["refresh_token"], "preexisting-native-session");
}

#[tokio::test]
async fn gemini_api_direct_write_and_route_return_cover_settings_and_env_together() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "gemini").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"gemini-upstream-key"}"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    std::fs::create_dir_all(root.path().join(".gemini")).unwrap();
    std::fs::write(
        root.path().join(".gemini/settings.json"),
        r#"{"userSetting":"keep","env":{"OTHER":"preserve"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.path().join(".gemini/.env"),
        "# user comment\nOTHER=keep\n",
    )
    .unwrap();

    DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "gemini_cli",
        "gemini",
    )
    .await
    .unwrap();
    let direct_settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".gemini/settings.json")).unwrap())
            .unwrap();
    let direct_env = std::fs::read_to_string(root.path().join(".gemini/.env")).unwrap();
    assert_eq!(
        direct_settings["security"]["auth"]["selectedType"],
        "gemini-api-key"
    );
    assert_eq!(direct_settings["userSetting"], "keep");
    assert!(direct_env.contains("gemini-upstream-key"));
    assert!(direct_env.contains("OTHER=keep"));

    let registry = TargetAdapterRegistry::new();
    let input = RouteConfigInput {
        base_url: "http://127.0.0.1:19527".into(),
        route_proxy_key: "route-gemini-key".into(),
        route_proxy_key_aliases: vec![],
        claude_env: Default::default(),
        client_models: vec![],
        codex_keep_login_state: false,
        codex_default_model: None,
    };
    let requests = ["gemini_cli", "gemini_cli_env"]
        .into_iter()
        .map(|target_key| ConfigWriteRequest {
            adapter: registry.by_target_key(target_key).unwrap(),
            home: root.path().to_path_buf(),
            path_context: RouteConfigPathContext::default(),
            input: input.clone(),
        })
        .collect();
    DirectModeService::write_route_group(&paths, &pool, &runtime, requests, false)
        .await
        .unwrap();
    let route_env = std::fs::read_to_string(root.path().join(".gemini/.env")).unwrap();
    assert!(route_env.contains("route-gemini-key"));
    assert!(!route_env.contains("gemini-upstream-key"));
    assert!(route_env.contains("OTHER=keep"));
    let route_settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.path().join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(route_settings["userSetting"], "keep");
    assert_eq!(
        route_settings["security"]["auth"]["selectedType"],
        "gemini-api-key"
    );
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn gemini_companion_write_failure_rolls_back_primary_settings() {
    let (root, paths, pool, runtime) = fixture().await;
    let id = direct_target_account(&pool, "codex", "api", "custom", "gemini").await;
    sqlx::query("UPDATE route_credentials SET secret_payload_json = ? WHERE id = ?")
        .bind(r#"{"api_key":"gemini-upstream-key"}"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    std::fs::create_dir_all(root.path().join(".gemini")).unwrap();
    let settings_path = root.path().join(".gemini/settings.json");
    let env_path = root.path().join(".gemini/.env");
    let original_settings =
        br#"{"userSetting":"preserve","security":{"auth":{"selectedType":"oauth-personal"}}}"#;
    let original_env = b"# preserve\nOTHER=keep\n";
    std::fs::write(&settings_path, original_settings).unwrap();
    std::fs::write(&env_path, original_env).unwrap();
    sqlx::query("CREATE TRIGGER fail_direct_mode_insert BEFORE INSERT ON client_direct_modes BEGIN SELECT RAISE(ABORT, 'injected persistence failure'); END")
        .execute(&pool).await.unwrap();

    let error = DirectModeService::enable_for_home_target(
        &paths,
        &pool,
        &runtime,
        root.path(),
        &id,
        "gemini_cli",
        "gemini",
    )
    .await
    .expect_err("database failure after both writes should roll back both Gemini files");
    assert!(matches!(error, crate::error::AppError::Validation { .. }));
    assert_eq!(std::fs::read(&settings_path).unwrap(), original_settings);
    assert_eq!(std::fs::read(&env_path).unwrap(), original_env);
    assert!(DirectModeService::statuses(&pool).await.unwrap().is_empty());
}
