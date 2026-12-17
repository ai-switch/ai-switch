//! Native client targets are determined from the saved credential's protocol.
//! Discovery and the final pre-write check must use the same set.
use crate::adapters::route_config::TargetAdapterRegistry;
use crate::models::direct_mode::DirectModeTarget;
use crate::models::platform::PlatformId;
use serde_json::Value;

fn credential_interface_format(config_json: &str) -> String {
    serde_json::from_str::<Value>(config_json)
        .ok()
        .and_then(|config| {
            config
                .get("interface_format")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn api_direct_platform_order(interface_format: &str) -> &'static [PlatformId] {
    match interface_format {
        "openai-responses" => &[PlatformId::Codex],
        "anthropic" => &[PlatformId::Claude],
        "gemini" => &[PlatformId::Gemini],
        "openai" => &[
            PlatformId::Grok,
            PlatformId::OpenCode,
            PlatformId::OpenClaw,
            PlatformId::Hermes,
        ],
        _ => &[],
    }
}

fn official_direct_client(provider: &str) -> Option<(&'static str, PlatformId)> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" => Some(("codex", PlatformId::Codex)),
        "claude" => Some(("claude_code", PlatformId::Claude)),
        "gemini" => Some(("gemini_cli", PlatformId::Gemini)),
        "grok" => Some(("grok", PlatformId::Grok)),
        _ => None,
    }
}

pub fn targets_for(kind: &str, provider: &str, config_json: &str) -> Vec<DirectModeTarget> {
    let registry = TargetAdapterRegistry::new();
    let official = match kind {
        "official" => match official_direct_client(provider) {
            Some(target) => Some(target),
            None => return Vec::new(),
        },
        "api" => None,
        _ => return Vec::new(),
    };
    let dialect = credential_interface_format(config_json);
    let mut targets = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Try the established defaults first, then clients whose wire protocol
    // differs from their pool (e.g. Chat clients in the Codex pool).
    for platform in api_direct_platform_order(&dialect).iter().chain(&PlatformId::ALL) {
        for adapter in registry.adapters() {
            if adapter.platform() != *platform || !adapter.visible_in_setup() {
                continue;
            }
            let compatible = match official {
                Some(pair) => adapter.native() && pair == (adapter.client_key(), *platform),
                None => !dialect.is_empty() && adapter.direct_api_interface_format() == dialect,
            };
            if compatible && seen.insert(adapter.client_key()) {
                targets.push(DirectModeTarget {
                    client_key: adapter.client_key().to_string(),
                    client_name: adapter.client_display_name().to_string(),
                    platform: platform.as_str().to_string(),
                    restart_required: adapter.restart_required(),
                });
            }
        }
    }
    targets
}

pub fn validate_target(
    targets: &[DirectModeTarget],
    client_key: &str,
    platform: &str,
) -> Result<(), String> {
    if targets
        .iter()
        .any(|item| item.client_key == client_key && item.platform == platform)
    {
        Ok(())
    } else {
        Err("direct_mode.target_invalid".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(client_key: &str, client_name: &str, platform: &str) -> DirectModeTarget {
        DirectModeTarget {
            client_key: client_key.to_string(),
            client_name: client_name.to_string(),
            platform: platform.to_string(),
            restart_required: false,
        }
    }

    #[test]
    fn direct_targets_follow_credential_kind() {
        assert_eq!(
            targets_for("official", "openai", "{}"),
            vec![target("codex", "Codex CLI", "codex")],
        );
        assert_eq!(
            targets_for("official", "claude", "{}"),
            vec![target("claude_code", "Claude Code", "claude")],
        );
        assert!(targets_for("official", "mystery", "{}").is_empty());
    }

    #[test]
    fn direct_targets_follow_api_dialect() {
        let responses = targets_for("api", "any", r#"{"interface_format":"openai-responses"}"#);
        assert_eq!(responses[0].client_key, "codex");
        let openai = targets_for("api", "any", r#"{"interface_format":"openai"}"#);
        assert!(openai.iter().any(|target| target.client_key == "opencode"));
        assert_eq!(targets_for("api", "any", r#"{"interface_format":"gemini"}"#)[0].client_key, "gemini_cli");
        assert!(targets_for("api", "any", "{}").is_empty());
    }

    #[test]
    fn direct_revalidates_selected_pair_before_write() {
        let targets = targets_for("official", "claude", "{}");
        assert!(validate_target(&targets, "claude_code", "claude").is_ok());
        assert!(validate_target(&targets, "codex", "codex").is_err());
        assert!(validate_target(&targets, "claude_code", "codex").is_err());
    }

    #[test]
    fn every_discovered_target_has_a_supported_native_profile() {
        use crate::services::direct_mode_auth::render;
        let secret = serde_json::json!({
            "api_key": "test-key", "access_token": "at", "refresh_token": "rt",
            "id_token": "id", "account_id": "account",
            "scopes": ["user:inference", "user:profile"]
        })
        .to_string();
        for (kind, provider, dialect) in [
            ("api", "any", "openai"),
            ("api", "any", "openai-responses"),
            ("api", "any", "anthropic"),
            ("api", "any", "OPENAI-RESPONSES"),
            ("unsupported", "any", "openai-responses"),
            ("api", "any", "gemini"),
            ("official", "openai", ""),
            ("official", "claude", ""),
            ("official", "gemini", ""),
            ("official", "grok", ""),
        ] {
            let config = serde_json::json!({
                "base_url": "https://upstream.example/v1", "interface_format": dialect,
                "expired": "2099-01-01T00:00:00Z",
                "client_id": "fixture",
                "model_mappings": [{"from": "alias", "to": "native-model"}]
            })
            .to_string();
            for target in targets_for(kind, provider, &config) {
                if kind == "api" && !matches!(target.client_key.as_str(), "codex" | "claude_code") {
                    let adapter = TargetAdapterRegistry::new()
                        .by_client_and_platform(&target.client_key, PlatformId::parse(&target.platform).unwrap())
                        .expect("discovered target must have an adapter");
                    assert_eq!(adapter.direct_api_interface_format(), dialect);
                    assert!(adapter.visible_in_setup());
                    continue;
                }
                let profile = render(&target.client_key, kind, &secret, &config, None, None);
                assert!(
                    profile.is_ok(),
                    "advertised {kind}/{provider}/{dialect} target {} cannot be rendered: {:?}",
                    target.client_key,
                    profile.err()
                );
            }
        }
    }

    #[test]
    fn direct_status_never_exposes_credentials() {
        let item = target("codex", "Codex CLI", "codex");
        let serialized = serde_json::to_string(&item).unwrap();
        assert!(!serialized.contains("token"));
        assert!(!serialized.contains("auth"));
    }
}
