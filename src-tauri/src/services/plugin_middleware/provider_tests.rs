use super::*;
use crate::paths::AppPaths;
use serde_json::json;
async fn install_dual(paths: &AppPaths, script: &str, defaults: Value, version: u32) {
    use crate::services::plugin_service::PluginService;
    let folder = paths.data_dir.join("dual-source");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "schema_version":2, "id":"dual", "version":version.to_string(), "name":"Dual",
        "description":"test", "author":"test", "license":"MIT",
        "contributes":{
            "middleware":{"file":"middleware.js", "descriptor":{
                "id":"dual", "name":"dual", "description":"test", "lane":"both", "kind":"transform",
                "stage":"perAttempt", "stages":["preBridge","response"], "hooks":["onRequest","onResponse"],
                "capabilities":["request.transform","response.transform","diagnostics.log"], "defaults":defaults
            }},
            "providers":[{"id":"main","label":"Dual","template_version":version,
                "features":[{"id":"convert","kind":"pipeline","label":"Conversion","targets":[
                    {"lane":"request","plugin_id":"pack:dual"}, {"lane":"response","plugin_id":"pack:dual"}]}]}]
        }
    });
    std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("middleware.js"), script).unwrap();
    let pack = PluginService::install_folder(paths, folder.to_str().unwrap())
        .await
        .unwrap();
    assert!(!pack.enabled);
    PluginService::set_enabled(paths, "dual", true)
        .await
        .unwrap();
    PluginService::configure(paths);
}

fn dual_config(config: Value) -> PipelineConfig {
    serde_json::from_value(json!({"version":2,"response":{"mode":"process","chain":[]},"request":{"mode":"process","chain":[
            {"id":"pack:dual", "enabled":true, "config":config}
        ]}}))
        .unwrap()
}

#[tokio::test]
async fn provider_review_middleware_invocations_do_not_share_js_state() {
    let _guard = test_lock();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(dir.path().into());
    let script = r#"
            let runs = 0;
            function onRequest(body, ctx) {
                globalThis.calls = (globalThis.calls || 0) + 1;
                body.runs = ++runs;
                body.calls = globalThis.calls;
                body.owner = ctx.config.owner;
                return body;
            }
        "#;
    install_dual(&paths, script, json!({}), 1).await;
    for owner in ["A", "B", "A"] {
        let pipeline = dual_config(json!({"owner":owner}));
        let result = apply_chain(&pipeline, b"{}", "perAttempt", &json!({}));
        assert_eq!(
            serde_json::from_slice::<Value>(&result.bytes).unwrap(),
            json!({"owner":owner,"runs":1,"calls":1})
        );
    }
}

#[tokio::test]
async fn provider_review_middleware_initialization_has_no_host_side_effects() {
    let _guard = test_lock();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(dir.path().into());
    let script = r#"
            __host.log("warn", "dual-init");
            function onRequest(b) { __host.log("info", "dual-hook"); return b; }
        "#;
    install_dual(&paths, script, json!({}), 1).await;
    let messages = || {
        crate::services::plugin_host::diagnostics()
            .into_iter()
            .filter(|row| row.plugin_id == "pack:dual" && row.action == "log")
            .map(|row| row.reason)
            .collect::<Vec<_>>()
    };
    assert!(messages().is_empty());
    apply_chain(&dual_config(json!({})), b"{}", "perAttempt", &json!({}));
    assert_eq!(messages(), vec!["info"]);
}

#[tokio::test]
async fn provider_review_middleware_only_pack_requires_confirmed_content() {
    use crate::services::plugin_service::PluginService;
    let _guard = test_lock();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(dir.path().into());
    let script = "function onRequest(b){b.rev=1;return b;}";
    install_dual(&paths, script, json!({}), 1).await;
    let pipeline = dual_config(json!({}));
    let run = || apply_chain(&pipeline, b"{}", "perAttempt", &json!({})).bytes;
    assert_eq!(run(), br#"{"rev":1}"#);
    std::fs::write(
        crate::services::plugin_service::packs_dir(&paths).join("dual/middleware.js"),
        "function onRequest(b){b.rev=2;return b;}",
    )
    .unwrap();
    PluginService::configure(&paths);
    assert_eq!(run(), b"{}");
    assert!(
        !PluginService::get_detail(&paths, "dual")
            .unwrap()
            .summary
            .enabled
    );
    assert!(!PluginService::list(&paths).unwrap()[0].enabled);
    let catalog = PluginService::provider_catalog(&paths).await.unwrap();
    assert!(catalog
        .providers
        .iter()
        .any(|p| p.id == "dual:main" && !p.available));
    assert!(PluginService::set_enabled(&paths, "dual", true)
        .await
        .is_err());
    install_dual(&paths, script, json!({}), 1).await;
    assert_eq!(run(), br#"{"rev":1}"#);
}

#[tokio::test]
async fn provider_review_existing_pipeline_does_not_inherit_new_defaults() {
    use crate::services::plugin_service::PluginService;
    let _guard = test_lock();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(dir.path().into());
    let script = "function onRequest(b,c){b.level=c.config.level; if(c.config.rewrite)b.rewritten=true; return b;}";
    let old = dual_config(json!({"level":2}));
    let run = |pipeline: &PipelineConfig| {
        serde_json::from_slice::<Value>(
            &apply_chain(pipeline, b"{}", "perAttempt", &json!({})).bytes,
        )
        .unwrap()
    };
    install_dual(&paths, script, json!({"level":2}), 1).await;
    assert_eq!(run(&old), json!({"level":2}));
    install_dual(&paths, script, json!({"level":4,"rewrite":true}), 2).await;
    assert_eq!(run(&old), json!({"level":2}));
    let fresh = PluginService::list(&paths)
        .unwrap()
        .remove(0)
        .middleware_descriptor
        .unwrap();
    assert_eq!(
        run(&dual_config(json!(fresh.defaults))),
        json!({"level":4,"rewritten":true})
    );
}

#[tokio::test]
async fn provider_pipeline_once_per_stage() {
    use crate::services::provider_account::{
        apply_reviewed, preview_account, ProviderDraft, ProviderDraftInput,
    };
    let _guard = test_lock();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_data_dir(dir.path().into());
    let script = r#"
            function onRequest(b) { b.req = (b.req || 0) + 1; return b; }
            function onResponse(b) { b.res = (b.res || 0) + 1; return b; }
        "#;
    install_dual(&paths, script, json!({"level":2}), 1).await;
    let catalog = crate::services::plugin_service::PluginService::provider_catalog(&paths)
        .await
        .unwrap();
    let input: ProviderDraftInput = serde_json::from_value(json!({"provider":"dual:main","selection":"manual",
            "template_version":1,"base_url":"https://example.test","changes":[{"id":"convert","enabled":true}]})).unwrap();
    let info = preview_account(&catalog, &input, None).unwrap();
    assert!(info
        .changes
        .iter()
        .any(|c| c["id"] == "convert" && c["after"] == "on"));
    let draft = ProviderDraft {
        input,
        revision: info.revision,
        base_revision: info.base_revision,
        pipeline_materialized: false,
    };
    let mut config = json!({"base_url":"https://example.test","pipeline":{"version":2,"catalog_revision":1,
            "request":{"chain":[{"id":"pack:gone","config":{"private":5}}]},
            "response":{"chain":[{"id":"pack:dual","enabled":false,"config":{"private_field":42}}]}}});
    for _ in 0..2 {
        apply_reviewed(&mut config, "dual:main", None, &draft, &catalog).unwrap();
    }
    let p = crate::models::pipeline::resolve_pipeline(&config.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(p.request.chain.len(), 2);
    assert_eq!(p.request.chain[0].config["private"], 5);
    assert_eq!(p.request.chain[1].config["level"], 2);
    assert_eq!(p.response.chain.len(), 1);
    assert_eq!(p.response.chain[0].config["private_field"], 42);
    let mut bytes = b"{}".to_vec();
    for stage in ["perAttempt", "preBridge", "response"] {
        bytes = apply_chain(&p, &bytes, stage, &json!({})).bytes;
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"req":2,"res":1})
    );
    config["pipeline"]["response"]["mode"] = json!("passthrough");
    let original = config.clone();
    assert!(apply_reviewed(&mut config, "dual:main", None, &draft, &catalog).is_err());
    assert_eq!(config, original);
}
