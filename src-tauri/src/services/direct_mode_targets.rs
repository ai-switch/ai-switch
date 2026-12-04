//! Credential-aware direct-mode target discovery. The backend is authoritative:
//! a caller-supplied client/platform pair is revalidated against the freshly
//! computed targets before any write.

use crate::models::direct_mode::DirectModeTarget;
use serde_json::Value;

fn target(client_key: &str, client_name: &str, platform: &str) -> DirectModeTarget {
    DirectModeTarget {
        client_key: client_key.to_string(),
        client_name: client_name.to_string(),
        platform: platform.to_string(),
        restart_required: true,
    }
}

fn official_client(provider: &str) -> Option<DirectModeTarget> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" | "codex" => Some(target("codex", "Codex CLI", "codex")),
        "claude" | "anthropic" => Some(target("claude_code", "Claude Code", "claude")),
        _ => None,
    }
}

fn interface_format(config_json: &str) -> String {
    serde_json::from_str::<Value>(config_json)
        .ok()
        .and_then(|value| {
            value
                .get("interface_format")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

pub fn targets_for(kind: &str, provider: &str, config_json: &str) -> Vec<DirectModeTarget> {
    if kind == "official" {
        return official_client(provider).into_iter().collect();
    }
    // Only advertise profiles supported by the standalone native writer.
    // Other protocol/client combinations still use the gateway.
    if kind != "api" {
        return Vec::new();
    }
    let format = interface_format(config_json);
    match format.as_str() {
        "openai-responses" => vec![target("codex", "Codex CLI", "codex")],
        "anthropic" => vec![target("claude_code", "Claude Code", "claude")],
        _ => Vec::new(),
    }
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
        assert_eq!(responses.len(), 1);
        let openai = targets_for("api", "any", r#"{"interface_format":"openai"}"#);
        assert!(openai.is_empty());
        assert!(targets_for("api", "any", r#"{"interface_format":"gemini"}"#).is_empty());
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
                "model_mappings": [{"from": "alias", "to": "native-model"}]
            })
            .to_string();
            for target in targets_for(kind, provider, &config) {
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
