//! Provider login adapters. Never run shell shims or touch an existing CLI login.
mod cli;
mod gemini;
use super::{oauth_error, process::LoginProcess, OAuthVendor};
use crate::error::AppError;
use cli::CliLogin;
use gemini::{gemini_authorization, parse_callback};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use url::Url;

pub(super) fn login_process(vendor: OAuthVendor) -> Result<Box<dyn LoginProcess>, AppError> {
    match vendor {
        OAuthVendor::Gemini => Ok(Box::new(gemini::GeminiLogin::new()?)),
        OAuthVendor::Claude | OAuthVendor::Grok => {
            let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
                .map(|p| {
                    std::env::split_paths(&p)
                        .filter(|p| p.is_absolute())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(base) = directories::BaseDirs::new() {
                dirs.push(base.home_dir().join(".local/bin"));
                dirs.push(base.home_dir().join(".npm-global/bin"));
            }
            #[cfg(windows)]
            if let Some(appdata) = std::env::var_os("APPDATA") {
                dirs.push(PathBuf::from(appdata).join("npm"));
            }
            #[cfg(not(windows))]
            dirs.extend([
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/local/bin"),
            ]);
            let found = if vendor == OAuthVendor::Claude {
                find_claude(&dirs)
            } else {
                find_native(&dirs, "grok")
            };
            let executable = found.ok_or_else(|| {
                oauth_error(
                    "oauth.cli_not_found",
                    if vendor == OAuthVendor::Claude {
                        "未找到官方 Claude CLI。请安装或更新 Claude Code 后重启 AI Switch。"
                    } else {
                        "未找到官方 Grok CLI。请安装或更新 xai-org/grok-build 后重启 AI Switch。"
                    },
                )
            })?;
            Ok(Box::new(CliLogin::new(vendor, executable)?))
        }
        OAuthVendor::Codex => Err(oauth_error(
            "oauth.invalid_vendor",
            "Codex 使用专用授权进程",
        )),
    }
}
fn executable(path: &Path) -> bool {
    #[cfg(windows)]
    {
        path.is_file()
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
}
fn find_native(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter()
        .filter(|p| p.is_absolute())
        .map(|dir| {
            dir.join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_owned()
            })
        })
        .find(|p| executable(p))
}
fn find_claude(dirs: &[PathBuf]) -> Option<PathBuf> {
    if let Some(path) = find_native(dirs, "claude") {
        return Some(path);
    }
    for dir in dirs.iter().filter(|p| p.is_absolute()) {
        let package = dir.join("node_modules/@anthropic-ai/claude-code");
        #[cfg(windows)]
        {
            let native = package.join("bin/claude.exe");
            if native.is_file() {
                return Some(native);
            }
        }
        let script = package.join("cli.js");
        if script.is_file() {
            return Some(script);
        }
    }
    None
}
fn node_for_script(script: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    for parent in script.ancestors().skip(1).take(5) {
        let path = parent.join(name);
        if executable(&path) {
            return Some(path);
        }
    }
    let dirs: Vec<_> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    find_native(&dirs, "node")
}

fn plain_output(text: &str) -> String {
    let mut output = String::new();
    let mut escape = 0;
    for c in text.chars() {
        match escape {
            1 => {
                escape = if c == '[' {
                    2
                } else if c == ']' {
                    3
                } else {
                    0
                };
            }
            2 => {
                if ('@'..='~').contains(&c) {
                    escape = 0;
                }
            }
            3 => {
                if c == '\x07' {
                    escape = 0;
                } else if c == '\x1b' {
                    escape = 4;
                }
            }
            4 => {
                escape = if c == '\\' { 0 } else { 3 };
            }
            _ => {
                if c == '\x1b' {
                    escape = 1;
                } else if !c.is_control() || c.is_whitespace() {
                    output.push(c);
                }
            }
        }
    }
    output
}
fn authorization_url(text: &str, grok: bool) -> Option<String> {
    plain_output(text).split_whitespace().find_map(|part| {
        let part = part.trim_matches(|c: char| matches!(c, '\'' | '"' | '<' | '>' | '(' | ')'));
        let url = Url::parse(part).ok()?;
        let host_ok = if grok {
            url.host_str() == Some("auth.x.ai")
        } else {
            matches!(
                url.host_str(),
                Some("claude.ai" | "console.anthropic.com" | "platform.claude.com")
            )
        };
        let path_ok = if grok {
            url.path() == "/oauth2/authorize"
        } else {
            url.path() == "/oauth/authorize"
        };
        (url.scheme() == "https"
            && host_ok
            && path_ok
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.to_string())
    })
}
fn claude_authorization_url(text: &str) -> Option<String> {
    authorization_url(text, false)
}
fn grok_authorization_url(text: &str) -> Option<String> {
    authorization_url(text, true)
}
fn claude_token(text: &str) -> Option<String> {
    plain_output(text)
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .find(|t| t.starts_with("sk-ant-oat01-") && t.len() >= 40 && t.len() <= 4096)
        .map(str::to_owned)
}
// Source: xai-org/grok-build xai-grok-login AuthStore/GrokAuth. Only first-party OAuth.
pub(crate) fn grok_credential(text: &str) -> Result<Value, AppError> {
    let invalid = || {
        oauth_error(
            "oauth.invalid_credentials",
            "Grok 登录未返回有效的官方 OAuth 凭证",
        )
    };
    let root: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let store = root.as_object().ok_or_else(invalid)?;
    let candidates: Vec<_> = store
        .iter()
        .filter(|(scope, value)| {
            scope.starts_with("https://auth.x.ai::")
                && matches!(
                    value["auth_mode"].as_str(),
                    Some("oauth2" | "oidc" | "oidc_login")
                )
        })
        .collect();
    if candidates.len() != 1 {
        return Err(invalid());
    }
    let (scope, value) = candidates[0];
    let access = value["key"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(invalid)?;
    Ok(
        json!({"type":"grok", "access_token":access, "refresh_token":value["refresh_token"], "email":value["email"],
        "account_id":value["user_id"], "expired":value["expires_at"],
        "client_id":value["oidc_client_id"].as_str().unwrap_or_else(|| scope.split_once("::").map(|(_,id)| id).unwrap_or("")),
        "token_endpoint":"https://auth.x.ai/oauth2/token", "subscription_type":value["subscription_tier"], "principal_type":value["principal_type"], "principal_id":value["principal_id"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gemini_authorization_uses_loopback_pkce_and_offline_consent() {
        let url = gemini_authorization(
            12345,
            "state-fixture",
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        );
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        assert_eq!(
            query["redirect_uri"],
            "http://127.0.0.1:12345/oauth2callback"
        );
        assert_eq!(
            query["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["access_type"], "offline");
        assert_eq!(query["prompt"], "consent select_account");
        assert_eq!(query["state"], "state-fixture");
    }
    #[test]
    fn callback_requires_correct_path_state_and_single_code() {
        assert_eq!(
            parse_callback("GET /oauth2callback?state=s&code=c HTTP/1.1", "s").unwrap(),
            Some("c".into())
        );
        assert!(parse_callback("GET /oauth2callback?state=wrong&code=c HTTP/1.1", "s").is_err());
        assert!(parse_callback("GET /oauth2callback?state=s&code=a&code=b HTTP/1.1", "s").is_err());
        assert!(parse_callback(
            "GET /oauth2callback?state=s&error=access_denied HTTP/1.1",
            "s"
        )
        .is_err());
        assert_eq!(
            parse_callback("GET /favicon.ico HTTP/1.1", "s").unwrap(),
            None
        );
    }
    #[test]
    fn claude_output_only_exposes_allowlisted_authorization_urls() {
        assert!(claude_authorization_url("https://evil.example/oauth/authorize").is_none());
        assert!(
            claude_authorization_url("https://claude.ai.evil.example/oauth/authorize").is_none()
        );
        assert!(claude_authorization_url("https://user@claude.ai/oauth/authorize").is_none());
        assert_eq!(
            claude_authorization_url("Login: https://claude.ai/oauth/authorize?state=s\n"),
            Some("https://claude.ai/oauth/authorize?state=s".into())
        );
    }
    #[test]
    fn claude_token_is_extracted_without_returning_other_output() {
        let token = "sk-ant-oat01-fixture_abcdefghijklmnopqrstuvwxyz123456";
        assert_eq!(
            claude_token(&format!("\x1b[32m{token}\x1b[0m\nUse this token")),
            Some(token.into())
        );
        assert!(claude_token("No token was produced").is_none());
    }
    #[test]
    fn finds_native_claude_without_running_shell_shims() {
        let dir = tempfile::tempdir().unwrap();
        let path = if cfg!(windows) {
            dir.path()
                .join("node_modules/@anthropic-ai/claude-code/bin/claude.exe")
        } else {
            dir.path().join("claude")
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(find_claude(&[dir.path().to_path_buf()]), Some(path));
    }
    #[cfg(unix)]
    #[test]
    fn does_not_resolve_non_executable_claude_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        std::fs::write(&path, "fixture").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(find_claude(&[dir.path().to_path_buf()]), None);
    }
}

#[cfg(test)]
mod grok_tests {
    use super::*;
    #[test]
    fn grok_urls_are_official_and_not_open_redirects() {
        assert_eq!(
            grok_authorization_url("Open: https://auth.x.ai/oauth2/authorize?state=s"),
            Some("https://auth.x.ai/oauth2/authorize?state=s".into())
        );
        for url in [
            "https://auth.x.ai.evil.test/authorize",
            "https://user@auth.x.ai/authorize",
            "http://auth.x.ai/authorize",
            "https://auth.x.ai:444/authorize",
            "https://auth.x.ai/logout",
        ] {
            assert!(grok_authorization_url(url).is_none(), "{url}");
        }
    }
    #[test]
    fn normalizes_actual_grok_auth_store_not_api_keys_or_other_identity_providers() {
        let raw = serde_json::json!({"https://auth.x.ai::b1a00492-073a-47ea-816f-4c329264a828": {
            "key":"access-fixture", "auth_mode":"oauth2", "refresh_token":"refresh-fixture", "user_id":"u1", "email":"g@example.test", "expires_at":"2027-01-01T00:00:00Z"
        }});
        let value = grok_credential(&raw.to_string()).unwrap();
        assert_eq!(value["type"], "grok");
        assert_eq!(value["access_token"], "access-fixture");
        assert_eq!(value["refresh_token"], "refresh-fixture");
        assert_eq!(value["email"], "g@example.test");
        assert!(
            grok_credential(r#"{"xai::api_key":{"key":"api-key","auth_mode":"api_key"}}"#).is_err()
        );
        assert!(grok_credential(
            r#"{"https://other.test::id":{"key":"wrong","auth_mode":"oauth2"}}"#
        )
        .is_err());
    }
    #[test]
    fn callback_rejects_ambiguous_state_and_malformed_request_without_echoing_secrets() {
        for req in [
            "GET /oauth2callback?state=s&state=s&code=secret HTTP/1.1",
            "POST /oauth2callback?state=s&code=secret HTTP/1.1",
            "GET https://evil.test/oauth2callback?state=s&code=secret HTTP/1.1",
        ] {
            let err = parse_callback(req, "s").unwrap_err();
            assert!(!err.to_string().contains("secret"));
        }
    }
}

#[cfg(test)]
mod node_cli_tests {
    use super::*;
    #[test]
    fn finds_official_claude_node_entrypoint_when_only_npm_shims_exist() {
        let temp = tempfile::tempdir().unwrap();
        let entry = temp
            .path()
            .join("node_modules/@anthropic-ai/claude-code/cli.js");
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(&entry, "fixture").unwrap();
        assert_eq!(find_claude(&[temp.path().to_path_buf()]), Some(entry));
    }
}

pub fn validate_launch_request(vendor: OAuthVendor, method: &str) -> Result<(), String> {
    match (vendor, method) {
        (OAuthVendor::Codex, "browser" | "device_code")
        | (OAuthVendor::Claude | OAuthVendor::Gemini | OAuthVendor::Grok, "browser") => Ok(()),
        _ => Err("Unsupported OAuth provider or method".into()),
    }
}
#[cfg(test)]
mod real_adapter_contract_tests {
    use super::*;
    use crate::services::staged_oauth::StagedVendor;
    #[test]
    fn official_browser_methods_are_executable_not_staged_terminal_plans() {
        for vendor in [
            StagedVendor::Claude,
            StagedVendor::Gemini,
            StagedVendor::Grok,
        ] {
            assert!(
                validate_launch_request(vendor, "browser").is_ok(),
                "{} browser must be executable",
                vendor.as_str()
            );
            assert!(validate_launch_request(vendor, "terminal").is_err());
            assert!(validate_launch_request(vendor, "device_code").is_err());
        }
    }
}
