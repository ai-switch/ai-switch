use super::*;
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;

fn create_input(provider: &str) -> Value {
    json!({"platform":"codex","display_name":"Relay A","api_key":"fixture-key",
        "base_url":"https://relay.example.test/v1","interface_format":"openai-responses",
        "model_mappings_json":"[]","provider":provider})
}

async fn install(fixture: &TestState) {
    let pack = json!({"schema_version":2,"id":"demo-relay","name":"Demo","version":"1","author":"test","license":"MIT","description":"fixture",
        "contributes":{"providers":[{"id":"main","label":"Relay","template_version":1,"hosts":[{"hostname":"relay.example.test"}],
            "features":[{"id":"wallet","kind":"balance","drivers":["new_api","sub2api"],"recommended":"new_api"}]}]}});
    let path = fixture._temp.path();
    tokio::fs::write(path.join("plugin.json"), pack.to_string())
        .await
        .unwrap();
    let result = PluginService::install_folder(&fixture.state.paths, path.to_str().unwrap())
        .await
        .unwrap();
    assert!(!result.enabled);
    dispatch_command(
        fixture.state.clone(),
        "set_plugin_pack_enabled",
        json!({"id":"demo-relay","enabled":true}),
    )
    .await
    .unwrap();
}

async fn install_owned_driver(fixture: &TestState) {
    let pack = json!({
        "schema_version": 2,
        "id": "owned-relay",
        "name": "Owned",
        "version": "1",
        "author": "test",
        "license": "MIT",
        "description": "fixture",
        "contributes": {
            "provider_script": {"file": "provider.js", "api_version": 1},
            "providers": [{
                "id": "main",
                "label": "Owned Relay",
                "template_version": 1,
                "hosts": [{"hostname": "owned.example.test"}],
                "features": [{
                    "id": "wallet",
                    "kind": "balance",
                    "drivers": ["self", "new_api"],
                    "recommended": "self",
                    "handler": "query",
                    "setting_choices":{"region":["eu","us"]},
                    "requests": [{
                        "id": "read", "method": "GET", "auth": "api_key",
                        "origin": "https://owned.example.test", "path": "/balance",
                        "params": {}, "response_fields": ["data.amount"]
                    }]
                }]
            }]
        }
    });
    let path = fixture._temp.path().join("owned-plugin");
    tokio::fs::create_dir_all(&path).await.unwrap();
    tokio::fs::write(path.join("plugin.json"), pack.to_string())
        .await
        .unwrap();
    tokio::fs::write(
        path.join("provider.js"),
        "function providerStep(event,ctx){return {type:'done',value:{remaining:1,unit:'USD'}};}",
    )
    .await
    .unwrap();
    PluginService::install_folder(&fixture.state.paths, path.to_str().unwrap())
        .await
        .unwrap();
    dispatch_command(
        fixture.state.clone(),
        "set_plugin_pack_enabled",
        json!({"id":"owned-relay","enabled":true}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn provider_owned_balance_without_settings_saves_driver_identity() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install_owned_driver(&f).await;
    let input = json!({"provider":"owned-relay:main","selection":"manual","template_version":1,
        "base_url":"https://owned.example.test/v1","changes":[{"id":"wallet","enabled":true,"driver":"owned-relay:main:wallet"}]});
    let preview = dispatch_command(
        f.state.clone(),
        "account_provider_preview",
        json!({"input":input}),
    )
    .await
    .unwrap();
    assert_eq!(preview["changes"][1]["after"], "owned-relay:main:wallet");
    let mut draft = input;
    draft["revision"] = preview["revision"].clone();
    draft["base_revision"] = preview["base_revision"].clone();
    let mut create = create_input("owned-relay:main");
    create["base_url"] = json!("https://owned.example.test/v1");
    let row = dispatch_command(
        f.state.clone(),
        "create_api_route_credential",
        json!({"input":create,"providerDraft":draft}),
    )
    .await
    .unwrap();
    let cfg = config(&row);
    assert_eq!(
        cfg["relay_balance"],
        json!({"driver_id":"owned-relay:main:wallet","settings":{}})
    );
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let mut changed = row.clone();
    let mut raw = cfg.clone();
    raw["relay_balance"]["settings"] = json!({"region":"eu"});
    changed["config_json"] = json!(raw.to_string());
    let mut edit = draft.clone();
    edit["credential_id"] = row["id"].clone();
    for k in ["revision", "base_revision"] {
        edit.as_object_mut().unwrap().remove(k);
    }
    let mut empty = edit.clone();
    empty["changes"] = json!([]);
    let unrelated = self::preview(&f, empty).await;
    assert!(command(
        "update_route_credential",
        json!({"id":row["id"],"input":changed,"providerDraft":unrelated})
    )
    .await
    .is_err());
    edit["changes"][0]["settings"] = json!({"region":"eu"});
    let reviewed = self::preview(&f, edit.clone()).await;
    let saved = command(
        "update_route_credential",
        json!({"id":row["id"],"input":row,"providerDraft":reviewed}),
    )
    .await
    .unwrap();
    assert_eq!(config(&saved)["relay_balance"], raw["relay_balance"]);
    let args = json!({"credentialId":row["id"],"featureId":"wallet"});
    let consent = command("account_provider_consent", args.clone())
        .await
        .unwrap();
    assert_eq!(consent["granted"], false);
    assert_eq!(consent["origins"][0], "https://owned.example.test");
    assert!(!consent.to_string().contains("fixture-key"));
    let mut grant = args.clone();
    grant["revision"] = consent["revision"].clone();
    command("account_provider_grant", grant).await.unwrap();
    assert_eq!(
        command("account_provider_consent", args.clone())
            .await
            .unwrap()["granted"],
        true
    );
    // A disabled selection must not revive old authorization when switched back.
    let mut off = saved.clone();
    let mut cfg = config(&saved);
    cfg.as_object_mut().unwrap().remove("relay_balance");
    off["config_json"] = json!(cfg.to_string());
    let disabled = command(
        "update_route_credential",
        json!({"id":row["id"],"input":off}),
    )
    .await
    .unwrap();
    let restore = self::preview(&f, edit.clone()).await;
    command(
        "update_route_credential",
        json!({"id":row["id"],"input":disabled,"providerDraft":restore}),
    )
    .await
    .unwrap();
    assert_eq!(
        command("account_provider_consent", args.clone())
            .await
            .unwrap()["granted"],
        false
    );
    command("account_provider_revoke", args.clone())
        .await
        .unwrap();
    let failed=command("account_provider_run",json!({"input":{"credential_id":row["id"],"feature_id":"wallet","request_id":"unauthorized"}})).await.unwrap();
    assert_eq!(failed["error_code"], "provider.grant_required");
    assert_eq!(
        command(
            "account_provider_cancel",
            json!({"requestId":"unauthorized"})
        )
        .await
        .unwrap(),
        false
    );
    edit["changes"][0]["settings"] = json!({"api_key":"not-public"});
    assert!(command("account_provider_preview", json!({"input":edit}))
        .await
        .is_err());
}

#[tokio::test]
async fn provider_identity_roundtrip() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let fixture = test_state().await;
    install(&fixture).await;
    let command = |name, args| dispatch_command(fixture.state.clone(), name, args);
    let provider = "demo-relay:main";
    let input = create_input(provider);
    let m = command(
        "account_provider_match",
        json!({"input":{"base_url":input["base_url"]}}),
    )
    .await
    .unwrap();
    assert_eq!(m["selected"], provider);
    let mut row = command("create_api_route_credential", json!({"input":input}))
        .await
        .unwrap();
    assert_eq!(row["provider"], provider);
    let id = row["id"].clone();
    row["display_name"] = json!("renamed");
    let renamed = command("update_route_credential", json!({"id":id,"input":row}))
        .await
        .unwrap();
    assert_eq!(renamed["provider"], provider);
    let copy = command("copy_route_credential", json!({"id":id}))
        .await
        .unwrap();
    assert_eq!(copy["provider"], provider);
    command(
        "create_api_route_credential",
        json!({"input":create_input("custom")}),
    )
    .await
    .unwrap();
    let page = command("list_route_credentials_page",json!({"input":{"platform":"codex","kind":"api","provider":provider,"page":1,"page_size":20}})).await.unwrap();
    assert_eq!(page["total"], 2);
    let reordered = command("reorder_route_credentials",json!({"input":{"platform":"codex","kind":"api","provider":provider,"page_size":20,"moved_account_id":copy["id"],"next_account_id":id}})).await.unwrap();
    assert_eq!(reordered["items"][0]["id"], copy["id"]);
    command("uninstall_plugin_pack", json!({"id":"demo-relay"}))
        .await
        .unwrap();
    let catalog = command("account_provider_catalog", json!({}))
        .await
        .unwrap();
    assert_eq!(catalog["stored_ids"], json!(["custom", provider]));
    row["display_name"] = json!("missing package");
    let edited = command("update_route_credential", json!({"id":id,"input":row}))
        .await
        .unwrap();
    assert_eq!(edited["provider"], provider);
    assert!(
        command("create_api_route_credential", json!({"input":input}))
            .await
            .is_err()
    );
    row["provider"] = json!("other:main");
    assert!(
        command("update_route_credential", json!({"id":id,"input":row}))
            .await
            .is_err()
    );
    let export = command("export_route_credentials",json!({"input":{"credential_ids":[id],"selection_context":{"platform":"codex","pool_scope":"out_of_pool"}}})).await.unwrap();
    let dest = test_state().await;
    let outcome = dispatch_command(dest.state.clone(),"import_route_credentials",json!({"input":{"text":export["json_text"],"ambiguous_platform_choices":[],"restore_pool_membership":false}})).await.unwrap();
    assert_eq!(outcome["imported"], 1);
    let rows = RouteCredentialRepository::list_by_platform(&dest.state.pool, "codex")
        .await
        .unwrap();
    assert_eq!(rows[0].provider, provider);
}

#[tokio::test]
async fn provider_identity_official_guard() {
    let fixture = test_state().await;
    for id in [
        "openai",
        "claude",
        "grok",
        "gemini",
        "unknown:main",
        "extra:main:foo",
    ] {
        let result = dispatch_command(
            fixture.state.clone(),
            "create_api_route_credential",
            json!({"input":create_input(id)}),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "validation.account_provider");
    }
    let pool = &fixture.state.pool;
    let official = RouteCredentialRepository::create(
        pool,
        "claude",
        "official",
        "Subscription",
        None,
        "ok",
        None,
        "{}",
        "{}",
        "{}",
    )
    .await
    .unwrap();
    let mut input = serde_json::to_value(&official).unwrap();
    input["provider"] = json!("custom");
    let err = dispatch_command(
        fixture.state.clone(),
        "update_route_credential",
        json!({"id":official.id,"input":input}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "validation.official_provider_immutable");
    let config = json!({"note":"openrouter.ai", "base_url":"https://other.test/agentrouter.org?test=packycode"});
    let other = RouteCredentialRepository::create(
        pool,
        "codex",
        "api",
        "Other",
        None,
        "ok",
        None,
        "{}",
        &config.to_string(),
        "{}",
    )
    .await
    .unwrap();
    assert_eq!(other.provider, "custom");
    let mut input = create_input("custom");
    input["base_url"] = json!("https://OPENROUTER.AI.:443/api/v1");
    for expected in ["custom", "openrouter"] {
        let row = dispatch_command(
            fixture.state.clone(),
            "create_api_route_credential",
            json!({"input":input}),
        )
        .await
        .unwrap();
        assert_eq!(row["provider"], expected);
        input.as_object_mut().unwrap().remove("provider");
    }
}

fn draft_input(id: Option<&Value>, driver: &str) -> Value {
    json!({"provider":"demo-relay:main","selection":if id.is_none(){"auto"}else{"manual"},
        "base_url":"https://relay.example.test/v1","template_version":1,"credential_id":id,
        "changes":[{"id":"wallet","enabled":driver!="none","driver":driver}]})
}

async fn preview(f: &TestState, mut draft: Value) -> Value {
    let info = dispatch_command(
        f.state.clone(),
        "account_provider_preview",
        json!({"input":draft}),
    )
    .await
    .unwrap();
    assert_eq!(info["conflicts"], json!([]));
    assert!(info["changes"].is_array());
    assert!(!info.to_string().contains("fixture-key"));
    draft["revision"] = info["revision"].clone();
    draft["base_revision"] = info["base_revision"].clone();
    draft
}

async fn create_with_draft(f: &TestState, driver: &str) -> Value {
    let draft = preview(f, draft_input(None, driver)).await;
    dispatch_command(
        f.state.clone(),
        "create_api_route_credential",
        json!({"input":create_input("demo-relay:main"),"providerDraft":draft}),
    )
    .await
    .unwrap()
}

fn config(row: &Value) -> Value {
    serde_json::from_str(row["config_json"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn balance_driver_two_accounts_one_manifest() {
    use axum::{routing::get, Json, Router};
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let matched = command(
        "account_provider_match",
        json!({"input":{"base_url":"https://relay.example.test/v1"}}),
    )
    .await
    .unwrap();
    assert_eq!(matched["selected"], "demo-relay:main");
    let panel = Router::new()
        .route("/api/usage/token/", get(|| async {Json(json!({"code":true,"data":{"object":"token_usage","total_granted":500000,"total_used":500000,"total_available":0,"unlimited_quota":false}}))}))
        .route("/v1/usage", get(|| async {Json(json!({"mode":"quota_limited","isValid":true,"remaining":7.5,"unit":"USD"}))}));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, panel).await.unwrap();
    });
    let mut ids = vec![];
    for driver in ["new_api", "sub2api", "none"] {
        let mut input = create_input("demo-relay:main");
        input["base_url"] = json!(url);
        let mut draft = draft_input(None, driver);
        draft["base_url"] = json!(url);
        draft["selection"] = json!("manual");
        let review = preview(&f, draft).await;
        let row = command(
            "create_api_route_credential",
            json!({"input":input,"providerDraft":review}),
        )
        .await
        .unwrap();
        ids.push(row["id"].clone());
    }
    let one = command(
        "refresh_route_credential_relay_balance",
        json!({"id":ids[0]}),
    )
    .await
    .unwrap();
    assert_eq!(one["source"], "new_api");
    assert_eq!(
        config(&one["credential"])["relay_balance_snapshot"]["remaining"],
        0.0
    );
    let batch = command(
        "refresh_route_credentials_relay_balance",
        json!({"platform":"codex"}),
    )
    .await
    .unwrap();
    assert_eq!(batch.as_array().unwrap().len(), 2);
    for (i, driver) in ["new_api", "sub2api"].iter().enumerate() {
        let row = command("get_route_credential", json!({"id":ids[i]}))
            .await
            .unwrap();
        let cfg = config(&row);
        assert_eq!(cfg["relay_balance"]["provider"], *driver);
        assert_eq!(cfg["relay_balance_snapshot"]["provider"], *driver);
        assert_eq!(cfg["relay_balance_snapshot"]["remaining"], [0.0, 7.5][i]);
    }
}

#[tokio::test]
async fn balance_driver_switch_rejects_ambiguous_config_and_drops_old_authority() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let mut input = create_input("demo-relay:main");
    input["relay_balance_provider"] = json!("new_api");
    input["relay_balance_access_token"] = json!("fixture-panel");
    input["relay_balance_access_token_user_id"] = json!("18");
    let mut row = command("create_api_route_credential", json!({"input":input}))
        .await
        .unwrap();
    let mut cfg = config(&row);
    cfg["relay_balance"]["driver_id"] = json!("unknown:main:wallet");
    row["config_json"] = json!(cfg.to_string());
    assert!(command(
        "update_route_credential",
        json!({"id":row["id"],"input":row})
    )
    .await
    .is_err());
    cfg["relay_balance"] = json!({"provider":"ai-switch-saas"});
    cfg["relay_balance_snapshot"] = json!({"remaining":90});
    row["config_json"] = json!(cfg.to_string());
    let updated = command(
        "update_route_credential",
        json!({"id":row["id"],"input":row}),
    )
    .await
    .unwrap();
    let secrets: Value =
        serde_json::from_str(updated["secret_payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(secrets, json!({"api_key":"fixture-key"}));
    assert!(config(&updated).get("relay_balance_snapshot").is_none());
}

#[tokio::test]
async fn balance_driver_toggle_keeps_draft_but_does_not_transfer_secrets() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let mut input = create_input("demo-relay:main");
    input["relay_balance_provider"] = json!("new_api");
    input["relay_balance_access_token"] = json!("fixture-panel");
    let mut row = command("create_api_route_credential", json!({"input":input}))
        .await
        .unwrap();
    for target in [None, Some("new_api"), None, Some("ai-switch-saas")] {
        let mut cfg = config(&row);
        if let Some(driver) = target {
            cfg["relay_balance"] = json!({"provider":driver});
        } else {
            cfg.as_object_mut().unwrap().remove("relay_balance");
        }
        row["config_json"] = json!(cfg.to_string());
        row = command(
            "update_route_credential",
            json!({"id":row["id"],"input":row}),
        )
        .await
        .unwrap();
        let saved = config(&row);
        let draft = &saved["provider_options"]["disabled_drafts"]["wallet"];
        if target.is_none() {
            assert_eq!(draft["provider"], "new_api");
            assert!(saved.get("relay_balance").is_none());
        } else {
            assert!(draft.is_null());
        }
        assert!(!saved.to_string().contains("fixture-panel"));
        assert_eq!(
            row["secret_payload_json"]
                .as_str()
                .unwrap()
                .contains("fixture-panel"),
            target != Some("ai-switch-saas")
        );
    }
}

#[tokio::test]
async fn provider_review_editor_cannot_replace_a_stored_balance_reading() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let mut row = create_with_draft(&f, "new_api").await;
    let id = row["id"].as_str().unwrap().to_owned();
    let snapshot = |remaining| {
        json!({"provider":"new_api","remaining":remaining,"unit":"USD",
        "source_url":"https://relay.example.test/usage", "checked_at":"2026-12-14T12:00:00Z"})
    };
    for stored in [None, Some(snapshot(17))] {
        let mut cfg = config(&row);
        if let Some(saved) = &stored {
            cfg["relay_balance_snapshot"] = saved.clone();
            sqlx::query("UPDATE route_credentials SET config_json=? WHERE id=?")
                .bind(cfg.to_string())
                .bind(&id)
                .execute(&f.state.pool)
                .await
                .unwrap();
        }
        cfg["relay_balance_snapshot"] = snapshot(93);
        row["config_json"] = json!(cfg.to_string());
        row["display_name"] = json!("Renamed");
        let saved = dispatch_command(
            f.state.clone(),
            "update_route_credential",
            json!({"id":id,"input":row}),
        )
        .await
        .unwrap();
        assert_eq!(saved["display_name"], "Renamed");
        assert_eq!(
            config(&saved).get("relay_balance_snapshot"),
            stored.as_ref()
        );
    }
}

#[tokio::test]
async fn provider_review_feature_toggle_retains_opaque_local_fields() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install_owned_driver(&f).await;
    let folder = f._temp.path().join("owned-plugin");
    let file = folder.join("plugin.json");
    let mut pack: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let feature = &mut pack["contributes"]["providers"][0]["features"][0];
    feature["kind"] = json!("usage");
    for field in ["drivers", "recommended", "setting_choices"] {
        feature.as_object_mut().unwrap().remove(field);
    }
    std::fs::write(&file, pack.to_string()).unwrap();
    let cmd = |name, args| dispatch_command(f.state.clone(), name, args);
    PluginService::install_folder(&f.state.paths, folder.to_str().unwrap())
        .await
        .unwrap();
    cmd(
        "set_plugin_pack_enabled",
        json!({"id":"owned-relay","enabled":true}),
    )
    .await
    .unwrap();
    let mut input = create_input("owned-relay:main");
    input["base_url"] = json!("https://owned.example.test/v1");
    let row = cmd("create_api_route_credential", json!({"input":input}))
        .await
        .unwrap();
    let id = &row["id"];
    let mut cfg = config(&row);
    cfg["provider_options"] =
        json!({"version":1,"features":{"wallet":{"enabled":true,"future_field":{"keep":42}}}});
    sqlx::query("UPDATE route_credentials SET config_json=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(id.as_str().unwrap())
        .execute(&f.state.pool)
        .await
        .unwrap();
    for enabled in [false, true] {
        let current = cmd("get_route_credential", json!({"id":id})).await.unwrap();
        let draft = preview(&f,json!({"credential_id":id,"provider":"owned-relay:main","template_version":1,
            "base_url":input["base_url"],"selection":"manual","changes":[{"id":"wallet","enabled":enabled}]})).await;
        let saved = cmd(
            "update_route_credential",
            json!({"id":id,"input":current,"providerDraft":draft}),
        )
        .await
        .unwrap();
        assert_eq!(
            config(&saved)["provider_options"]["features"]["wallet"],
            json!({"enabled":enabled,"future_field":{"keep":42}})
        );
    }
}

#[tokio::test]
async fn provider_account_isolation() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let a = create_with_draft(&f, "new_api").await;
    let b = create_with_draft(&f, "none").await;
    assert_eq!(config(&a)["relay_balance"], json!({"provider":"new_api"}));
    assert_eq!(config(&a)["provider_options"]["selection"], "auto");
    assert!(config(&b).get("relay_balance").is_none());
    let id = &a["id"];
    let off = preview(&f, draft_input(Some(id), "none")).await;
    let args = json!({"id":id,"input":a,"providerDraft":off});
    let saved = command("update_route_credential", args.clone())
        .await
        .unwrap();
    assert!(config(&saved).get("relay_balance").is_none());
    assert_eq!(
        config(&saved)["provider_options"]["disabled_drafts"]["wallet"]["provider"],
        "new_api"
    );
    assert_eq!(
        command("update_route_credential", args)
            .await
            .unwrap_err()
            .code,
        "provider.preview_stale"
    );
    let on = preview(&f, draft_input(Some(id), "new_api")).await;
    assert!(command(
        "update_route_credential",
        json!({"id":b["id"],"input":b,"providerDraft":on})
    )
    .await
    .is_err());
    let again = command(
        "update_route_credential",
        json!({"id":id,"input":saved,"providerDraft":on}),
    )
    .await
    .unwrap();
    assert_eq!(config(&again)["relay_balance"], config(&a)["relay_balance"]);
    let fetched = command("get_route_credential", json!({"id":b["id"]}))
        .await
        .unwrap();
    assert_eq!(fetched["config_json"], b["config_json"]);
    let mut forged = b.clone();
    let mut cfg = config(&b);
    cfg["provider_options"]["grants"] = json!(["network"]);
    forged["config_json"] = json!(cfg.to_string());
    assert!(command(
        "update_route_credential",
        json!({"id":b["id"],"input":forged})
    )
    .await
    .is_err());
}

#[tokio::test]
async fn provider_pipeline_review_does_not_override_later_edits() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let pack = json!({"schema_version":2,"id":"demo-relay","version":"1","name":"Test","description":"","author":"test","license":"MIT",
        "contributes":{"providers":[{"id":"main","label":"Main","template_version":1,
            "features":[{"id":"tools","kind":"pipeline","enabled_by_default":true,
            "targets":[{"lane":"request","plugin_id":"builtin.request.customToolCompat"}]}]}]}});
    tokio::fs::write(f._temp.path().join("plugin.json"), pack.to_string())
        .await
        .unwrap();
    PluginService::install_folder(&f.state.paths, f._temp.path().to_str().unwrap())
        .await
        .unwrap();
    command(
        "set_plugin_pack_enabled",
        json!({"id":"demo-relay","enabled":true}),
    )
    .await
    .unwrap();
    let mut row = command(
        "create_api_route_credential",
        json!({"input":create_input("custom")}),
    )
    .await
    .unwrap();
    let mut input = draft_input(Some(&row["id"]), "none");
    input["changes"] = json!([{"id":"tools","enabled":true}]);
    let mut review = preview(&f, input).await;
    review["pipeline_materialized"] = json!(true);
    let mut cfg = config(&row);
    assert_eq!(cfg["pipeline"]["version"], 2);
    assert_eq!(cfg["pipeline"]["catalog_revision"], 1);
    assert_eq!(
        cfg["pipeline"]["recovery"]["chain"][0]["config"]["legacy_matching"],
        false
    );
    cfg["pipeline"]["request"]["chain"] =
        json!([{"id":"builtin.request.customToolCompat","enabled":false,"config":{"keep":1}}]);
    row["provider"] = json!("demo-relay:main");
    row["config_json"] = json!(cfg.to_string());
    let saved = command(
        "update_route_credential",
        json!({"id":row["id"],"input":row,"providerDraft":review}),
    )
    .await
    .unwrap();
    assert_eq!(config(&saved)["pipeline"], cfg["pipeline"]);
    assert_eq!(config(&saved)["provider_options"]["template_version"], 1);
}

#[tokio::test]
async fn provider_account_template_upgrade() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let a = create_with_draft(&f, "new_api").await;
    let before = preview(&f, draft_input(Some(&a["id"]), "none")).await;
    let path = f._temp.path().join("plugin.json");
    let mut pack: Value = serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
    pack["contributes"]["providers"][0]["template_version"] = json!(2);
    pack["contributes"]["providers"][0]["features"][0]["recommended"] = json!("sub2api");
    tokio::fs::write(&path, pack.to_string()).await.unwrap();
    PluginService::install_folder(&f.state.paths, f._temp.path().to_str().unwrap())
        .await
        .unwrap();
    command(
        "set_plugin_pack_enabled",
        json!({"id":"demo-relay","enabled":true}),
    )
    .await
    .unwrap();
    let catalog = command("account_provider_catalog", json!({}))
        .await
        .unwrap();
    let p = catalog["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == a["provider"])
        .unwrap();
    assert_eq!(p["features"][0]["recommended"], "sub2api");
    let err = command(
        "update_route_credential",
        json!({"id":a["id"],"input":a,"providerDraft":before}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "provider.preview_stale");
    assert_eq!(
        command("get_route_credential", json!({"id":a["id"]}))
            .await
            .unwrap()["config_json"],
        a["config_json"]
    );
}

#[tokio::test]
async fn provider_account_transfer() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let a = create_with_draft(&f, "new_api").await;
    let mut cfg = config(&a);
    cfg["provider_options"]["unknown"] = json!(42);
    cfg["provider_options"]["grants"] = json!(["sensitive"]);
    cfg["relay_balance_snapshot"] = json!({"remaining":42});
    sqlx::query("UPDATE route_credentials SET config_json=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(a["id"].as_str().unwrap())
        .execute(&f.state.pool)
        .await
        .unwrap();
    let copy = dispatch_command(
        f.state.clone(),
        "copy_route_credential",
        json!({"id":a["id"]}),
    )
    .await
    .unwrap();
    let cloned = config(&copy);
    assert_eq!(cloned["provider_options"]["unknown"], 42);
    assert!(cloned["provider_options"].get("grants").is_none());
    assert!(cloned.get("relay_balance_snapshot").is_none());
    let export=dispatch_command(f.state.clone(),"export_route_credentials",json!({"input":{"credential_ids":[a["id"]],"selection_context":{"platform":"codex","pool_scope":"out_of_pool"}}})).await.unwrap();
    let text = export["json_text"].as_str().unwrap();
    assert!(
        text.contains("provider_options")
            && !text.contains("sensitive")
            && !text.contains("unknown")
    );
    let dest = test_state().await;
    let report=dispatch_command(dest.state.clone(),"import_route_credentials",json!({"input":{"text":text,"ambiguous_platform_choices":[],"restore_pool_membership":false}})).await.unwrap();
    assert_eq!(report["imported"], 1);
    let rows = RouteCredentialRepository::list_by_platform(&dest.state.pool, "codex")
        .await
        .unwrap();
    let imported: Value = serde_json::from_str(&rows[0].config_json).unwrap();
    assert_eq!(imported["provider_options"]["template_version"], 1);
    assert!(imported.get("relay_balance").is_none());
}

#[tokio::test]
async fn provider_account_apply_uses_only_reviewed_id() {
    let _guard = crate::services::plugin_middleware::test_lock();
    let f = test_state().await;
    install(&f).await;
    let command = |name, args| dispatch_command(f.state.clone(), name, args);
    let a = command(
        "create_api_route_credential",
        json!({"input":create_input("custom")}),
    )
    .await
    .unwrap();
    let b = command(
        "create_api_route_credential",
        json!({"input":create_input("custom")}),
    )
    .await
    .unwrap();
    let mut input = draft_input(Some(&a["id"]), "none");
    input["changes"] = json!([]);
    let review = preview(&f, input).await;
    let result = command("account_provider_apply", json!({"providerDraft":review}))
        .await
        .unwrap();
    assert_eq!(result, a["id"]);
    assert_eq!(
        command("get_route_credential", json!({"id":a["id"]}))
            .await
            .unwrap()["provider"],
        "demo-relay:main"
    );
    assert_eq!(
        command("get_route_credential", json!({"id":b["id"]}))
            .await
            .unwrap()["provider"],
        "custom"
    );
    assert_eq!(
        command("account_provider_apply", json!({"providerDraft":review}))
            .await
            .unwrap_err()
            .code,
        "provider.preview_stale"
    );
}
