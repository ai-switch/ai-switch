//! Pure, deterministic projection of built-ins and validated package metadata.
use crate::models::account_provider::{
    normalize_hostname, ProviderCatalog, ProviderHost, RegisteredProvider,
};
use crate::models::plugin::PluginManifest;
use sha2::{Digest, Sha256};

pub fn catalog(packs: Vec<(PluginManifest, bool)>, mut warnings: Vec<String>) -> ProviderCatalog {
    let mut providers = Vec::new();
    for (id, label, hostname) in [
        ("custom", "Custom", None),
        ("openrouter", "OpenRouter", Some("openrouter.ai")),
        ("packycode", "PackyCode", None),
        ("agentrouter", "AgentRouter", Some("agentrouter.org")),
    ] {
        providers.push(RegisteredProvider {
            id: id.into(),
            label: label.into(),
            kind: "api",
            pack_id: None,
            available: true,
            middleware: None,
            hosts: hostname
                .into_iter()
                .map(|s| ProviderHost {
                    hostname: s.into(),
                    include_subdomains: true,
                })
                .collect(),
            presets: vec![],
            features: vec![],
            template_version: 1,
        });
    }
    let mut versions = std::collections::BTreeMap::new();
    for (pack, available) in packs {
        let middleware = pack.middleware_descriptor();
        versions.insert(pack.id.clone(), (pack.version, middleware.clone()));
        for mut p in pack.contributes.providers.unwrap_or_default() {
            for host in &mut p.hosts {
                host.hostname = normalize_hostname(&host.hostname).expect("validated hostname");
            }
            for feature in &mut p.features {
                if feature.kind == "balance" && feature.handler.is_some() {
                    let driver_id = format!("{}:{}:{}", pack.id, p.id, feature.id);
                    for id in feature
                        .drivers
                        .iter_mut()
                        .chain(feature.recommended.iter_mut())
                    {
                        if id == "self" {
                            *id = driver_id.clone();
                        }
                    }
                }
            }
            providers.push(RegisteredProvider {
                id: format!("{}:{}", pack.id, p.id),
                label: p.label,
                kind: "api",
                pack_id: Some(pack.id.clone()),
                available,
                middleware: middleware.clone(),
                hosts: p.hosts,
                presets: p
                    .presets
                    .iter()
                    .map(|id| format!("{}:{id}", pack.id))
                    .collect(),
                features: p.features,
                template_version: p.template_version,
            });
        }
    }
    providers.sort_by(|a, b| a.id.cmp(&b.id));
    warnings.sort();
    let bytes =
        serde_json::to_vec(&(&providers, versions)).expect("serializable provider metadata");
    let revision = format!("{:x}", Sha256::digest(bytes));
    ProviderCatalog {
        revision,
        providers,
        warnings,
        stored_ids: vec![],
    }
}

pub fn builtins() -> &'static ProviderCatalog {
    static BUILTINS: std::sync::OnceLock<ProviderCatalog> = std::sync::OnceLock::new();
    BUILTINS.get_or_init(|| catalog(vec![], vec![]))
}

pub fn builtin_for_config(config_json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(config_json)
        .ok()
        .and_then(|config| {
            match_provider(builtins(), config.get("base_url")?.as_str()?, None).selected
        })
        .unwrap_or_else(|| "custom".into())
}

pub fn validate_api_choice(
    catalog: &ProviderCatalog,
    requested: &str,
    current: Option<&str>,
) -> Result<String, crate::error::AppError> {
    let id = requested.trim().to_ascii_lowercase();
    if !id.is_empty()
        && crate::models::route_credential::AccountProvider::parse_official(&id).is_none()
        && (current == Some(&id)
            || catalog
                .providers
                .iter()
                .any(|p| p.kind == "api" && p.available && p.id == id))
    {
        return Ok(id);
    }
    Err(crate::error::AppError::Validation {
        code: "validation.account_provider",
        message: "请选择可用的 API 供应商，或保留此账号原来的供应商。".into(),
        details: None,
        recoverable: true,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderMatchInput {
    pub base_url: String,
    pub manual: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct ProviderMatch {
    pub revision: String,
    pub status: &'static str,
    pub candidates: Vec<String>,
    pub selected: Option<String>,
    pub reason: &'static str,
}

/// A suggestion is never an outbound permission. Do not include any part of
/// the URL in the returned reason, even when the input is malformed.
pub fn match_provider(
    catalog: &ProviderCatalog,
    base_url: &str,
    manual: Option<&str>,
) -> ProviderMatch {
    let result = |status, reason, candidates: Vec<String>, selected| ProviderMatch {
        revision: catalog.revision.clone(),
        status,
        candidates,
        selected,
        reason,
    };
    if let Some(id) = manual.map(str::trim).filter(|s| !s.is_empty()) {
        return if catalog
            .providers
            .iter()
            .any(|p| p.available && p.kind == "api" && p.id == id)
        {
            result("manual", "manual_choice", vec![id.into()], Some(id.into()))
        } else {
            result("unavailable", "provider_unavailable", vec![], None)
        };
    }
    let invalid = || result("invalid", "invalid_base_url", vec![], None);
    let raw = base_url.trim();
    let Ok(url) = url::Url::parse(raw) else {
        return invalid();
    };
    // URL parsing discards an empty userinfo prefix and tolerates backslashes.
    let Some((_, rest)) = raw.split_once("://") else {
        return invalid();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || authority.is_empty()
        || authority.contains(['@', '\\'])
        || raw.chars().any(char::is_control)
    {
        return invalid();
    }
    let Some(host) = url.domain().and_then(normalize_hostname) else {
        return result("none", "no_dns_match", vec![], None);
    };
    let mut winners = std::collections::BTreeSet::new();
    let mut best = 0;
    for p in catalog
        .providers
        .iter()
        .filter(|p| p.available && p.kind == "api")
    {
        if p.pack_id.is_some() && (url.scheme() != "https" || url.port().is_some()) {
            continue;
        }
        for rule in &p.hosts {
            let rank = if host == rule.hostname {
                usize::MAX
            } else if rule.include_subdomains
                && host
                    .strip_suffix(rule.hostname.as_str())
                    .is_some_and(|s| s.ends_with('.'))
            {
                rule.hostname.len()
            } else {
                continue;
            };
            if rank > best {
                best = rank;
                winners.clear();
            }
            if rank == best {
                winners.insert(p.id.clone());
            }
        }
    }
    let ids: Vec<_> = winners.into_iter().collect();
    match ids.len() {
        0 => result("none", "no_matching_rule", ids, None),
        1 => {
            let selected = ids.first().cloned();
            result(
                "unique",
                if best == usize::MAX {
                    "exact_host"
                } else {
                    "subdomain"
                },
                ids,
                selected,
            )
        }
        _ => result("ambiguous", "conflicting_rules", ids, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::plugin::parse_manifest;
    use serde_json::json;

    fn pack(id: &str, host: &str, subdomains: bool) -> PluginManifest {
        parse_manifest(&serde_json::to_vec(&json!({
            "schema_version":2,"id":id,"name":"Relay","version":"1","license":"MIT","description":"","author":"test",
            "contributes":{"providers":[{"id":"main","label":"Relay","template_version":1,
                "hosts":[{"hostname":host,"include_subdomains":subdomains}]}]}
        })).unwrap()).unwrap()
    }

    #[test]
    fn provider_pipeline_rejects_undeclared_or_unsafe_recipe_targets() {
        let mut m = serde_json::to_value(pack("demo", "demo.test", false)).unwrap();
        m["contributes"]["providers"][0]["features"] = json!([{"id":"format","kind":"pipeline","enabled_by_default":true,
            "targets":[{"lane":"request","plugin_id":"builtin.request.plaintextReasoning","fields":["mode"]}]}]);
        let valid = |m: &serde_json::Value| parse_manifest(m.to_string().as_bytes()).is_ok();
        assert!(valid(&m));
        for bad in [
            json!({"lane":"request","plugin_id":"pack:other"}),
            json!({"lane":"request","plugin_id":"pack:demo"}),
            json!({"lane":"request","plugin_id":"builtin.request.imageProcessing"}),
            json!({"lane":"recovery","plugin_id":"builtin.recovery.retry"}),
            json!({"lane":"response","plugin_id":"builtin.request.plaintextReasoning"}),
            json!({"lane":"request","plugin_id":"builtin.request.compression","fields":["secret"]}),
        ] {
            let mut other = m.clone();
            other["contributes"]["providers"][0]["features"][0]["targets"][0] = bad;
            assert!(!valid(&other));
        }
        let features = m["contributes"]["providers"][0]["features"]
            .as_array_mut()
            .unwrap();
        features.push(features[0].clone());
        features[1]["id"] = json!("second");
        assert!(!valid(&m));
    }

    #[test]
    fn provider_match_matrix() {
        let relay = pack("demo-relay", "relay.example.test", false);
        let mut providers = catalog(
            vec![
                (relay.clone(), true),
                (pack("idn", "例子.test", false), true),
                (pack("disabled", "off.test", false), false),
            ],
            vec![],
        );
        let selected = |url: &str| match_provider(&providers, url, None).selected;
        let url = "https://RELAY.example.test.:443/v1";
        assert_eq!(selected(url).as_deref(), Some("demo-relay:main"));
        assert_eq!(
            selected("https://xn--fsqu00a.test/api").as_deref(),
            Some("idn:main")
        );
        for bad in [
            "https://relay.example.test.evil.test",
            "https://notrelay.example.test",
            "https://else.test/relay.example.test?x=relay.example.test",
            "https://sub.relay.example.test",
            "https://off.test",
            "http://relay.example.test",
            "https://relay.example.test:8443",
        ] {
            assert_eq!(selected(bad), None, "{bad}");
        }
        for bad in [
            "not a URL",
            "ftp://relay.example.test",
            "https://a:secret@relay.example.test/?key=secret",
            "https://@relay.example.test",
        ] {
            let m = match_provider(&providers, bad, None);
            assert_eq!(m.status, "invalid", "{bad}");
            assert!(!serde_json::to_string(&m).unwrap().contains("secret"));
        }
        let manual = match_provider(&providers, url, Some("custom"));
        assert_eq!(manual.status, "manual");
        assert_eq!(manual.selected.as_deref(), Some("custom"));
        for unavailable in ["disabled:main", "deleted:main", "claude"] {
            let m = match_provider(&providers, url, Some(unavailable));
            assert_eq!(m.status, "unavailable");
            assert!(m.selected.is_none());
        }
        let mut other = catalog(
            vec![
                (pack("tie", "relay.example.test", true), true),
                (pack("broad", "example.test", true), true),
            ],
            vec![],
        );
        providers.providers.append(&mut other.providers);
        let tied = match_provider(&providers, url, None);
        assert_eq!(tied.status, "ambiguous");
        assert!(tied.selected.is_none());
        assert_eq!(tied.candidates, ["demo-relay:main", "tie:main"]);
        providers.providers.reverse();
        assert_eq!(
            match_provider(&providers, url, None).candidates,
            tied.candidates
        );
        assert_eq!(
            match_provider(&providers, "https://a.relay.example.test", None)
                .selected
                .as_deref(),
            Some("tie:main")
        );
        assert_eq!(
            match_provider(&providers, "https://a.example.test", None)
                .selected
                .as_deref(),
            Some("broad:main")
        );
    }
}

#[cfg(test)]
mod examples {
    use super::match_provider;
    use crate::paths::AppPaths;
    use crate::services::plugin_service::PluginService;
    use serde_json::Value;
    use std::path::Path;

    #[tokio::test]
    async fn provider_example_install_guide_snippets_and_run_wallet() {
        use crate::services::provider_runtime::{
            ProviderEvent, ProviderOutput, ProviderRuntime, StepResult,
        };
        use serde_json::json;

        let _guard = crate::services::plugin_middleware::test_lock();
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(dir.path().join("data"));
        paths.ensure().await.unwrap();
        let guide = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/plugins/provider-api.md"),
        )
        .unwrap()
        .replace("\r\n", "\n");
        let blocks = |lang: &str| {
            guide
                .split(&format!("```{lang}\n"))
                .skip(1)
                .map(|s| s.split_once("\n```").unwrap().0.to_owned())
                .collect::<Vec<_>>()
        };
        let scripts = blocks("js");
        let mut installed = Vec::new();
        for snippet in blocks("json") {
            let manifest: Value = serde_json::from_str(&snippet).expect("guide JSON");
            if manifest.get("schema_version").is_none() {
                continue;
            }
            let folder = dir.path().join(format!("guide-{}", installed.len()));
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("plugin.json"), snippet).unwrap();
            let scripted = manifest["contributes"].get("provider_script").is_some();
            if scripted {
                std::fs::write(folder.join("provider.js"), &scripts[0]).unwrap();
            }
            let summary = PluginService::install_folder(&paths, folder.to_str().unwrap())
                .await
                .unwrap();
            assert!(!summary.enabled);
            PluginService::set_enabled(&paths, &summary.id, true)
                .await
                .unwrap();
            installed.push(scripted);
            if !scripted {
                continue;
            }
            let catalog = PluginService::provider_catalog(&paths).await.unwrap();
            let owner = catalog
                .providers
                .iter()
                .find(|p| p.pack_id.as_deref() == Some(&summary.id))
                .unwrap();
            let feature = &owner.features[0];
            let runtime = ProviderRuntime::new(&scripts[0], feature.handler.as_deref().unwrap());
            let StepResult::Request { template_id, .. } = runtime
                .step(&ProviderEvent::Start {
                    settings: json!({}),
                })
                .unwrap()
            else {
                panic!("expected a request")
            };
            let request = feature
                .requests
                .iter()
                .find(|r| r.id == template_id)
                .unwrap();
            assert_eq!(request.response_fields, ["balance"]);
            let StepResult::Done { value } = runtime
                .step(&ProviderEvent::Response {
                    template_id,
                    data: json!({"balance":0}),
                    settings: json!({}),
                })
                .unwrap()
            else {
                panic!("expected a real zero")
            };
            assert_eq!(
                value,
                json!({"remaining":0,"unit":"USD","account_level":true})
            );
            ProviderOutput::parse(&feature.kind, value, &feature.drivers[0], &request.origin)
                .unwrap();
        }
        assert!(installed.contains(&false) && installed.contains(&true));
    }

    #[tokio::test]
    async fn provider_example_install_public_folders_and_renamed_package() {
        let _guard = crate::services::plugin_middleware::test_lock();
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(dir.path().join("data"));
        paths.ensure().await.unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/providers");
        for id in ["relay-demo", "deepseek", "aliyun-model-studio"] {
            let installed = PluginService::install_folder(&paths, root.join(id).to_str().unwrap())
                .await
                .unwrap();
            assert_eq!(installed.id, id);
            assert!(!installed.enabled);
            PluginService::set_enabled(&paths, id, true).await.unwrap();
        }
        let catalog = PluginService::provider_catalog(&paths).await.unwrap();
        for (url, owner) in [
            ("https://relay.example.test/v1", "relay-demo:main"),
            ("https://api.deepseek.com", "deepseek:main"),
            (
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                "aliyun-model-studio:main",
            ),
            (
                "https://abc.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
                "aliyun-model-studio:main",
            ),
        ] {
            assert_eq!(
                match_provider(&catalog, url, None).selected.as_deref(),
                Some(owner)
            );
        }
        let presets = PluginService::list_enabled_presets(&paths).unwrap();
        assert!(presets.iter().any(|p| p.plugin_id == "aliyun-model-studio"
            && p.preset.model_mappings.iter().any(|m| m.to == "qwen-plus")));
        let renamed = dir.path().join("other");
        std::fs::create_dir(&renamed).unwrap();
        let mut manifest: Value =
            serde_json::from_slice(&std::fs::read(root.join("deepseek/plugin.json")).unwrap())
                .unwrap();
        manifest["id"] = serde_json::json!(format!("local-{}", uuid::Uuid::new_v4()));
        std::fs::write(renamed.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::copy(
            root.join("deepseek/provider.js"),
            renamed.join("provider.js"),
        )
        .unwrap();
        let new = PluginService::install_folder(&paths, renamed.to_str().unwrap())
            .await
            .unwrap();
        assert_ne!(new.id, "deepseek");
        PluginService::set_enabled(&paths, &new.id, true)
            .await
            .unwrap();
        let catalog = PluginService::provider_catalog(&paths).await.unwrap();
        assert_eq!(
            match_provider(&catalog, "https://api.deepseek.com", None).status,
            "ambiguous"
        );
        PluginService::set_enabled(&paths, "deepseek", false)
            .await
            .unwrap();
        let catalog = PluginService::provider_catalog(&paths).await.unwrap();
        let owner = format!("{}:main", new.id);
        assert_eq!(
            match_provider(&catalog, "https://api.deepseek.com", None).selected,
            Some(owner.clone())
        );
        let p = catalog.providers.iter().find(|p| p.id == owner).unwrap();
        assert!(p
            .features
            .iter()
            .any(|f| f.drivers.contains(&format!("{owner}:wallet"))));
    }
}
