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
        "gemini" | "google" => Some(target("gemini_cli", "Gemini CLI", "gemini")),
        "grok" | "xai" => Some(target("grok", "Grok", "grok")),
        _ => None,
    }
}

fn interface_format(config_json: &str) -> String {
    serde_json::from_str::<Value>(config_json)
        .ok()
        .and_then(|value| {
            value
                .get("interface_format")
                .or_else(|| value.get("interfaceFormat"))
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
        })
        .unwrap_or_default()
}

pub fn targets_for(
    kind: &str,
    provider: &str,
    config_json: &str,
) -> Vec<DirectModeTarget> {
    if kind == "official" {
        return official_client(provider).into_iter().collect();
    }
    let format = interface_format(config_json);
    let mut rows = match format.as_str() {
        "openai-responses" => vec![target("codex", "Codex CLI", "codex")],
        "anthropic" => vec![target("claude_code", "Claude Code", "claude")],
        "gemini" => vec![target("gemini_cli", "Gemini CLI", "gemini")],
        "openai" => vec![
            target("codex", "Codex CLI", "codex"),
            target("grok", "Grok", "grok"),
            target("opencode", "OpenCode", "opencode"),
            target("openclaw", "OpenClaw", "openclaw"),
            target("hermes", "Hermes Agent", "hermes"),
        ],
        _ => Vec::new(),
    };
    rows.dedup_by(|left, right| left.client_key == right.client_key);
    rows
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
        assert_eq!(openai.len(), 5);
        let keys: Vec<&str> = openai.iter().map(|item| item.client_key.as_str()).collect();
        assert_eq!(keys, vec!["codex", "grok", "opencode", "openclaw", "hermes"]);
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
    fn direct_status_never_exposes_credentials() {
        let item = target("codex", "Codex CLI", "codex");
        let serialized = serde_json::to_string(&item).unwrap();
        assert!(!serialized.contains("token"));
        assert!(!serialized.contains("auth"));
    }
}
