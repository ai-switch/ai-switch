//! Exercise the same command boundary as the account editor. Only provider I/O
//! is substituted; the catalog, trust pins, QuickJS and on-disk SQLite are real.
use crate::app_state::AppState;
use crate::database::{create_pool, run_migrations};
use crate::models::pipeline::resolve_pipeline;
use crate::paths::AppPaths;
use crate::services::plugin_service::PluginService;
use crate::services::{plugin_middleware, provider_tasks::test_transport::FixtureTransport};
use crate::web::handlers::dispatch_command;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

fn example(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../examples")
        .join(folder)
}
fn config(row: &Value) -> Value {
    serde_json::from_str(row["config_json"].as_str().unwrap()).unwrap()
}

struct Host(Arc<AppState>);
impl Host {
    async fn open(root: &Path, transport: &Arc<FixtureTransport>) -> Self {
        let paths = AppPaths::from_data_dir(root.join("app"));
        paths.ensure().await.unwrap();
        let pool = create_pool(&paths.database_file).await.unwrap();
        run_migrations(&pool).await.unwrap();
        Self(Arc::new(AppState {
            paths,
            pool,
            saas: Default::default(),
            web_service: Default::default(),
            tailscale_funnel: Default::default(),
            terminals: Default::default(),
            terminal_hub: Default::default(),
            provider_tasks: transport.tasks(),
            config_writes: Default::default(),
            deeplink_protocols: Default::default(),
            close_to_tray: Default::default(),
            route_proxy: Default::default(),
            event_broadcaster: Default::default(),
        }))
    }
    async fn close(self) {
        self.0.provider_tasks.shutdown();
        self.0.pool.close().await;
    }
    async fn call(&self, cmd: &str, args: Value) -> Value {
        Box::pin(dispatch_command(self.0.clone(), cmd, args))
            .await
            .unwrap_or_else(|e| panic!("{cmd}: {e:?}"))
    }
    async fn install(&self, path: &Path) {
        let pack = serde_json::to_value(
            PluginService::install_folder(&self.0.paths, path.to_str().unwrap())
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(pack["enabled"], pack["schema_version"] == 1);
        if pack["schema_version"] == 2 {
            self.call(
                "set_plugin_pack_enabled",
                json!({"id":pack["id"],"enabled":true}),
            )
            .await;
        }
    }
    async fn row(&self, id: &Value) -> Value {
        self.call("get_route_credential", json!({"id":id})).await
    }
    async fn review(&self, mut input: Value) -> Value {
        let preview = self
            .call("account_provider_preview", json!({"input":input}))
            .await;
        assert_eq!(preview["conflicts"], json!([]));
        for key in ["revision", "base_revision"] {
            input[key] = preview[key].clone();
        }
        input
    }
    async fn create(&self, name: &str, base: &str, owner: &str, changes: Value) -> Value {
        self.create_with_format(name, base, owner, "openai", changes)
            .await
    }
    async fn create_with_format(
        &self,
        name: &str,
        base: &str,
        owner: &str,
        format: &str,
        changes: Value,
    ) -> Value {
        let matched = self
            .call("account_provider_match", json!({"input":{"base_url":base}}))
            .await;
        assert_eq!(matched["selected"], owner);
        let draft = self.review(json!({"provider":owner,"selection":"auto","base_url":base,"template_version":1,"changes":changes})).await;
        let input = json!({"platform":"codex","display_name":name,"api_key":format!("fixture-{name}"),"base_url":base,
            "interface_format":format,"model_mappings_json":"[]","provider":owner});
        self.call(
            "create_api_route_credential",
            json!({"input":input,"providerDraft":draft}),
        )
        .await
    }
    async fn wallet(&self, id: &Value, request: &str) -> Value {
        self.run(id, "wallet", request).await
    }
    async fn run(&self, id: &Value, feature: &str, request: &str) -> Value {
        self.call(
            "account_provider_run",
            json!({"input":{"credential_id":id,"feature_id":feature,"request_id":request}}),
        )
        .await
    }
    async fn grant(&self, id: &Value) -> Value {
        self.grant_feature(id, "wallet", "https://api.deepseek.com")
            .await
    }
    async fn grant_feature(&self, id: &Value, feature: &str, origin: &str) -> Value {
        let mut args = json!({"credentialId":id,"featureId":feature});
        let consent = self.call("account_provider_consent", args.clone()).await;
        assert_eq!(consent["granted"], false);
        assert_eq!(consent["origins"], json!([origin]));
        args["revision"] = consent["revision"].clone();
        self.call("account_provider_grant", args.clone()).await;
        args
    }
    fn check_v1_response(&self, row: &Value) {
        PluginService::configure(&self.0.paths);
        let pipeline = resolve_pipeline(row["config_json"].as_str().unwrap())
            .unwrap()
            .unwrap();
        let result = plugin_middleware::apply_chain(
            &pipeline,
            br#"{"keep":7,"debug":true}"#,
            "response",
            &json!({}),
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&result.bytes).unwrap(),
            json!({"keep":7})
        );
    }
}

#[tokio::test]
async fn provider_journey_two_accounts_upgrade_disable_restore() {
    let _lock = plugin_middleware::test_lock();
    let dir = tempfile::tempdir().unwrap();
    let io = Arc::new(FixtureTransport::default());
    let host = Host::open(dir.path(), &io).await;
    let relay = example("providers/relay-demo");
    let url = "https://relay.example.test/v1";
    let owner = "relay-demo:main";
    host.install(&example("middleware/response-transform"))
        .await;
    host.install(&relay).await;
    let mut a = host
        .create("A", url, owner, json!([{"id":"format","enabled":true}]))
        .await;
    let b = host
        .create(
            "B",
            url,
            owner,
            json!([{"id":"wallet","enabled":true,"driver":"sub2api"}]),
        )
        .await;
    let id = a["id"].clone();
    let mut cfg = config(&a);
    let requests = cfg["pipeline"]["request"]["chain"].as_array_mut().unwrap();
    let mut matches = requests
        .iter_mut()
        .filter(|p| p["id"] == "builtin.request.plaintextReasoning");
    let transform = matches.next().unwrap();
    assert_eq!(transform["enabled"], true);
    assert!(matches.next().is_none());
    transform["config"]["mode"] = json!("on");
    cfg["pipeline"]["response"]["chain"] =
        json!([{"id":"pack:response-transform-example","enabled":true,"config":{}}]);
    a["config_json"] = json!(cfg.to_string());
    host.call("update_route_credential", json!({"id":id,"input":a}))
        .await;
    let saved = host.row(&id).await;
    host.check_v1_response(&saved);
    host.close().await;

    let host = Host::open(dir.path(), &io).await;
    assert_eq!(config(&host.row(&id).await)["pipeline"], cfg["pipeline"]);
    assert_eq!(
        config(&host.row(&b["id"]).await)["relay_balance"]["provider"],
        "sub2api"
    );
    // A write that happens to leave B unchanged must still fail the test.
    sqlx::query("CREATE TRIGGER protect_unselected BEFORE UPDATE ON route_credentials WHEN OLD.display_name='B' BEGIN SELECT RAISE(ABORT, 'unselected account write'); END").execute(&host.0.pool).await.unwrap();
    let review = |version| json!({"credential_id":id,"provider":owner,"selection":"auto","base_url":url,"template_version":version,"changes":[]});
    let obsolete = host.review(review(1)).await;
    let upgrade = dir.path().join("upgrade");
    fs::create_dir(&upgrade).unwrap();
    let mut pack: Value =
        serde_json::from_slice(&fs::read(relay.join("plugin.json")).unwrap()).unwrap();
    pack["version"] = json!("2.0.0");
    let provider = &mut pack["contributes"]["providers"][0];
    provider["template_version"] = json!(2);
    provider["features"][1]["enabled_by_default"] = json!(false);
    fs::write(upgrade.join("plugin.json"), pack.to_string()).unwrap();
    host.install(&upgrade).await;
    let err = Box::pin(dispatch_command(
        host.0.clone(),
        "account_provider_apply",
        json!({"providerDraft":obsolete}),
    ))
    .await
    .unwrap_err();
    assert_eq!(err.code, "provider.preview_stale");
    drop(host.review(review(2)).await); // cancel without applying
    assert_eq!(host.row(&id).await["config_json"], saved["config_json"]);
    let confirmed = host.review(review(2)).await;
    assert_eq!(
        host.call("account_provider_apply", json!({"providerDraft":confirmed}))
            .await,
        id
    );
    let upgraded = config(&host.row(&id).await);
    assert_eq!(upgraded["provider_options"]["template_version"], 2);
    assert_eq!(upgraded["pipeline"], cfg["pipeline"]);
    assert!(upgraded.get("relay_balance").is_none());
    for cmd in ["set_plugin_pack_enabled", "uninstall_plugin_pack"] {
        host.call(cmd, json!({"id":"relay-demo","enabled":false}))
            .await;
        let row = host.row(&id).await;
        assert_eq!(row["provider"], owner);
        assert_eq!(config(&row), upgraded);
        host.check_v1_response(&row);
        let matched = host
            .call("account_provider_match", json!({"input":{"base_url":url}}))
            .await;
        assert!(matched["selected"].is_null());
    }
    host.install(&relay).await;
    assert_eq!(config(&host.row(&id).await), upgraded);
    assert_eq!(host.row(&b["id"]).await["config_json"], b["config_json"]);
    assert!(io.calls.lock().unwrap().is_empty());
    host.close().await;
}

#[tokio::test]
async fn provider_journey_renamed_wallet_stops_in_flight_and_requires_fresh_grant() {
    let _lock = plugin_middleware::test_lock();
    let dir = tempfile::tempdir().unwrap();
    let io = Arc::new(FixtureTransport::default());
    let host = Host::open(dir.path(), &io).await;
    let src = example("providers/deepseek");
    let renamed = dir.path().join("wallet");
    fs::create_dir(&renamed).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(src.join("plugin.json")).unwrap()).unwrap();
    let pack = format!("wallet-{}", uuid::Uuid::new_v4());
    manifest["id"] = json!(pack);
    fs::write(renamed.join("plugin.json"), manifest.to_string()).unwrap();
    fs::copy(src.join("provider.js"), renamed.join("provider.js")).unwrap();
    host.install(&renamed).await;
    let owner = format!("{pack}:main");
    let create = |currency| json!([{"id":"wallet","enabled":true,"driver":format!("{owner}:wallet"),"settings":{"currency":currency}}]);
    let a = host
        .create("A", "https://api.deepseek.com", &owner, create("USD"))
        .await;
    let b = host
        .create("B", "https://api.deepseek.com", &owner, create("CNY"))
        .await;
    let id = &a["id"];
    let stale_grant = host.grant(id).await;
    assert_eq!(
        host.wallet(&b["id"], "denied").await["error_code"],
        "provider.grant_required"
    );
    assert!(io.calls.lock().unwrap().is_empty());
    let (cancelled, ()) = tokio::join!(host.wallet(id, "pending"), async {
        tokio::time::timeout(Duration::from_secs(5), io.started.notified())
            .await
            .unwrap();
        host.call(
            "set_plugin_pack_enabled",
            json!({"id":pack,"enabled":false}),
        )
        .await;
    });
    assert!(
        matches!(cancelled["status"].as_str(), Some("cancelled" | "stale")),
        "{cancelled}"
    );
    assert_eq!(
        host.wallet(id, "disabled").await["error_code"],
        "provider.unavailable"
    );
    host.call("uninstall_plugin_pack", json!({"id":pack})).await;
    let mut absent = host.row(id).await;
    absent["display_name"] = json!("Renamed while missing");
    let saved = host
        .call("update_route_credential", json!({"id":id,"input":absent}))
        .await;
    assert_eq!(saved["provider"], owner);
    assert_eq!(config(&saved), config(&a));
    assert_eq!(io.calls.lock().unwrap().len(), 1);
    host.install(&renamed).await;
    let err = Box::pin(dispatch_command(
        host.0.clone(),
        "account_provider_grant",
        stale_grant,
    ))
    .await
    .unwrap_err();
    assert_eq!(err.code, "provider.stale");
    assert_eq!(
        host.wallet(id, "not-reapproved").await["error_code"],
        "provider.grant_required"
    );
    assert_eq!(io.calls.lock().unwrap().len(), 1);
    host.grant(id).await;
    let cases: Value =
        serde_json::from_slice(&fs::read(example("providers/fixtures/deepseek.json")).unwrap())
            .unwrap();
    io.respond(cases[1]["data"].clone());
    let result = host.wallet(id, "restored").await;
    assert_eq!(result["status"], "completed", "{result}");
    let snapshot = &config(&host.row(id).await)["relay_balance_snapshot"];
    assert_eq!(snapshot["remaining"].as_f64(), Some(0.0));
    assert_eq!(snapshot["unit"], "USD");
    assert_eq!(snapshot["account_level"], true);
    assert_eq!(snapshot["driver_id"], format!("{owner}:wallet"));
    assert_eq!(host.row(&b["id"]).await["config_json"], b["config_json"]);
    assert_eq!(
        *io.calls.lock().unwrap(),
        ["https://api.deepseek.com/user/balance"; 2]
    );
    host.close().await;
}

#[tokio::test]
async fn provider_journey_xingchi_routes_and_grants_are_per_account() {
    use crate::services::route_proxy_service::{build_upstream_request, SelectedCredential};
    let _lock = plugin_middleware::test_lock();
    let dir = tempfile::tempdir().unwrap();
    let io = Arc::new(FixtureTransport::default());
    let host = Host::open(dir.path(), &io).await;
    let folder = example("providers/xingchi");
    assert!(
        folder.join("plugin.json").is_file(),
        "missing local Xingchi V2 package"
    );
    host.install(&folder).await;
    PluginService::configure(&host.0.paths);
    let presets = host.call("list_enabled_plugin_presets", json!({})).await;
    let preset = &presets[0];
    assert_eq!(preset["id"], "xingchi:responses");
    assert_eq!(preset["interface_format"], "openai-responses");
    let base = preset["base_url"].as_str().unwrap();
    assert_eq!(base, "https://api.xingchiapi.com/v1");
    for url in [
        "https://xingchiapi.com",
        "https://other.api.xingchiapi.com/v1",
        "http://api.xingchiapi.com/v1",
    ] {
        let result = host
            .call("account_provider_match", json!({"input":{"base_url":url}}))
            .await;
        assert!(result["selected"].is_null());
    }
    let wallet = json!({"id":"wallet", "enabled":true, "driver":"xingchi:main:wallet"});
    let a = host
        .create_with_format(
            "A",
            base,
            "xingchi:main",
            "openai-responses",
            json!([
                wallet, {"id":"models","enabled":true}, {"id":"responses","enabled":true}
            ]),
        )
        .await;
    let b = host
        .create_with_format(
            "B",
            base,
            "xingchi:main",
            "openai-responses",
            json!([wallet]),
        )
        .await;
    let body = |row: &Value, path: &str, input: Value| {
        let credential = SelectedCredential {
            id: row["id"].as_str().unwrap().into(),
            platform: "codex".into(),
            kind: "api".into(),
            display_name: row["display_name"].as_str().unwrap().into(),
            status: "ok".into(),
            route_priority: 1,
            max_concurrency: 1,
            secret_payload_json: row["secret_payload_json"].as_str().unwrap().into(),
            config_json: row["config_json"].as_str().unwrap().into(),
        };
        let (url, _, bytes) = build_upstream_request(
            &credential,
            "codex",
            path,
            None,
            Default::default(),
            &serde_json::to_vec(&input).unwrap(),
        )
        .unwrap();
        assert_eq!(url, "https://api.xingchiapi.com/v1/responses");
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    let input = json!({"model":"gpt-fixture","store":true,"previous_response_id":"old",
        "instructions":"first", "input":[{"role":"developer","content":"next"},{"role":"user","content":"hi"}],
        "reasoning":{"effort":"ultra"},"stream":true});
    let a_body = body(&a, "/v1/responses", input.clone());
    assert_eq!(a_body["store"], false);
    assert!(a_body.get("previous_response_id").is_none());
    assert_eq!(a_body["instructions"], "first\n\nnext");
    assert_eq!(
        a_body["reasoning"],
        json!({"effort":"max","summary":"auto"})
    );
    assert_eq!(a_body["input"], json!([{"role":"user","content":"hi"}]));
    assert_eq!(a_body["stream"], true);
    let chat = body(
        &a,
        "/v1/chat/completions",
        json!({"model":"gpt-fixture", "messages":[{"role":"user","content":"hi"}]}),
    );
    assert_eq!(chat["store"], false);
    assert!(chat["input"].is_array());
    let system_only = body(
        &a,
        "/v1/chat/completions",
        json!({"model":"gpt-fixture", "messages":[{"role":"system","content":"only"}]}),
    );
    assert_eq!(system_only["input"][0]["role"], "user");
    assert_eq!(system_only["input"][0]["content"][0]["text"], "only");
    assert!(system_only.get("instructions").is_none());
    assert_eq!(
        body(&b, "/v1/responses", input.clone())["previous_response_id"],
        "old"
    );

    let id = &a["id"];
    let origin = "https://api.xingchiapi.com";
    host.grant_feature(id, "wallet", origin).await;
    assert_eq!(
        host.wallet(&b["id"], "other").await["error_code"],
        "provider.grant_required"
    );
    assert_eq!(
        host.run(id, "models", "no-grant").await["error_code"],
        "provider.grant_required"
    );
    assert!(io.calls.lock().unwrap().is_empty());
    let fixtures: Value =
        serde_json::from_slice(&fs::read(example("providers/fixtures/xingchi.json")).unwrap())
            .unwrap();
    io.respond(fixtures["wallet"].clone());
    let reading = host.wallet(id, "read").await;
    assert_eq!(reading["status"], "completed", "{reading}");
    let saved = config(&host.row(id).await);
    let snapshot = &saved["relay_balance_snapshot"];
    assert_eq!(snapshot["account_level"], true);
    assert_eq!(snapshot["remaining"], 23.4);
    assert_eq!(
        snapshot["notes"],
        json!([
            "今日消费 1.25 USD · 17 次请求 · 2345 tokens",
            "累计消费 19.5 USD"
        ])
    );
    assert!(!saved.to_string().contains("private-fixture"));
    io.respond(json!({"mode":"unrestricted","unit":"USD"}));
    assert_eq!(
        host.wallet(id, "missing").await["error_code"],
        "provider.no_data"
    );
    assert_eq!(config(&host.row(id).await), saved);
    io.respond(fixtures["capped"].clone());
    let zero = host.wallet(id, "zero").await;
    assert_eq!(zero["status"], "completed", "{zero}");
    let capped = config(&host.row(id).await);
    let snapshot = &capped["relay_balance_snapshot"];
    assert_eq!(snapshot["account_level"], false);
    assert_eq!(snapshot["remaining"].as_f64(), Some(0.0));
    assert_eq!(snapshot["used"].as_f64(), Some(30.0));
    assert_eq!(snapshot["limit"].as_f64(), Some(30.0));
    host.grant_feature(id, "models", origin).await;
    io.respond(fixtures["models"].clone());
    let models = host.run(id, "models", "list").await;
    assert_eq!(models["status"], "completed", "{models}");
    assert_eq!(models["result"]["value"].as_array().unwrap().len(), 2);
    assert_eq!(models["result"]["value"][0]["id"], "gpt-fixture");
    assert_eq!(models["result"]["value"][1]["id"], "claude-fixture");
    assert_eq!(
        config(&host.row(id).await),
        capped,
        "model preview is read only"
    );
    host.call(
        "set_plugin_pack_enabled",
        json!({"id":"xingchi","enabled":false}),
    )
    .await;
    PluginService::configure(&host.0.paths);
    assert_eq!(
        body(&a, "/v1/responses", input)["previous_response_id"],
        "old"
    );
    assert_eq!(
        host.wallet(id, "disabled").await["error_code"],
        "provider.unavailable"
    );
    assert_eq!(host.row(&b["id"]).await["config_json"], b["config_json"]);
    let usage = "https://api.xingchiapi.com/v1/usage";
    assert_eq!(
        *io.calls.lock().unwrap(),
        [usage, usage, usage, "https://api.xingchiapi.com/v1/models"]
    );
    host.close().await;
}
