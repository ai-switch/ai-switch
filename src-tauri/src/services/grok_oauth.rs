//! First-party Grok OAuth refresh; provider dispatch must not use the pool's legacy name.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::time::Duration;
// Public installed-app metadata and discovery from xai-org/grok-build (2026-11-30).
pub(crate) const GROK_CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
pub(crate) const GROK_TOKEN_ENDPOINT: &str = "https://auth.x.ai/oauth2/token";
pub(crate) struct GrokCredentialUpdate {
    pub secret: Value,
    pub config: Value,
}
impl std::fmt::Debug for GrokCredentialUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GrokCredentialUpdate([redacted])")
    }
}
fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
fn field(secret: &Value, config: &Value, key: &str) -> Option<String> {
    text(secret, key)
        .or_else(|| text(config, key))
        .or_else(|| config.get("raw").and_then(|r| text(r, key)))
}
fn expiry(config: &Value, secret: &Value) -> Option<i64> {
    field(secret, config, "expired")
        .or_else(|| field(secret, config, "expires_at"))
        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|d| d.timestamp_millis())
        .or_else(|| {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
            let token = field(secret, config, "access_token")?;
            let bytes = URL_SAFE_NO_PAD
                .decode(token.split('.').nth(1)?.trim_end_matches('='))
                .ok()?;
            let claims: Value = serde_json::from_slice(&bytes).ok()?;
            claims["exp"].as_i64()?.checked_mul(1000)
        })
}
pub(crate) async fn refresh_grok_credential(
    client: &reqwest::Client,
    secret: &Value,
    config: &Value,
) -> Result<Option<GrokCredentialUpdate>, String> {
    // Ignore imported token_endpoint/issuer, including arbitrary custom IdP URLs.
    refresh_grok_at(
        client,
        secret,
        config,
        GROK_TOKEN_ENDPOINT,
        Utc::now().timestamp_millis(),
    )
    .await
}
async fn refresh_grok_at(
    client: &reqwest::Client,
    secret: &Value,
    config: &Value,
    endpoint: &str,
    now_ms: i64,
) -> Result<Option<GrokCredentialUpdate>, String> {
    if field(secret, config, "access_token").is_some()
        && config.get("expired").and_then(Value::as_bool) != Some(true)
        && !expiry(config, secret).is_some_and(|time| time <= now_ms.saturating_add(60_000))
    {
        return Ok(None);
    }
    let refresh = field(secret, config, "refresh_token")
        .ok_or_else(|| "Grok 凭证已过期且缺少 refresh_token，请重新授权".to_string())?;
    let client_id = field(secret, config, "client_id").unwrap_or_else(|| GROK_CLIENT_ID.into());
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh),
        ("client_id", client_id.clone()),
    ];
    for key in ["principal_type", "principal_id"] {
        if let Some(v) = field(secret, config, key) {
            form.push((key, v));
        }
    }
    let mut response = client
        .post(endpoint)
        .timeout(Duration::from_secs(20))
        .form(&form)
        .send()
        .await
        .map_err(|_| "Grok 凭证刷新请求失败，请检查网络或重新授权".to_string())?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Grok 凭证刷新响应读取失败".to_string())?
    {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("Grok 凭证刷新响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        // Keep only a known OAuth category, never a provider's description/body.
        // A transient HTTP failure must not revoke an otherwise usable credential.
        let revoked = matches!(status.as_u16(), 400 | 401)
            && serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|body| body.get("error").and_then(Value::as_str).map(str::to_owned))
                .as_deref()
                == Some("invalid_grant");
        return Err(if revoked {
            "Grok 凭证刷新失败（invalid_grant），请重新授权".into()
        } else {
            format!("Grok 凭证刷新失败（HTTP {}），请稍后重试", status.as_u16())
        });
    }
    let result: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Grok 凭证刷新响应格式无效".to_string())?;
    let access = text(&result, "access_token")
        .ok_or_else(|| "Grok 凭证刷新未返回有效 access_token".to_string())?;
    let seconds = result["expires_in"]
        .as_i64()
        .filter(|s| *s > 0 && *s <= 31_536_000)
        .ok_or_else(|| "Grok 凭证刷新未返回有效过期时间".to_string())?;
    let expires_at = now_ms
        .checked_add(seconds * 1000)
        .and_then(DateTime::from_timestamp_millis)
        .ok_or_else(|| "Grok 凭证过期时间无效".to_string())?
        .to_rfc3339();
    let (mut next_secret, mut next_config) = (secret.clone(), config.clone());
    if !next_secret.is_object() || !next_config.is_object() {
        return Err("Grok 凭证结构无效".into());
    }
    next_secret["access_token"] = json!(access);
    if let Some(rotated) = text(&result, "refresh_token") {
        next_secret["refresh_token"] = json!(rotated);
    }
    next_config["expired"] = json!(expires_at);
    next_config["client_id"] = json!(client_id);
    next_config["token_endpoint"] = json!(GROK_TOKEN_ENDPOINT);
    next_config["last_refresh"] = json!(Utc::now().to_rfc3339());
    if let Some(raw) = next_config.get_mut("raw").and_then(Value::as_object_mut) {
        raw.insert("access_token".into(), next_secret["access_token"].clone());
        raw.insert("expired".into(), json!(expires_at));
        raw.insert("expires_at".into(), json!(expires_at));
        if let Some(rotated) = next_secret.get("refresh_token") {
            raw.insert("refresh_token".into(), rotated.clone());
        }
    }
    Ok(Some(GrokCredentialUpdate {
        secret: next_secret,
        config: next_config,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn grok_refresh_uses_official_client_and_keeps_rotated_tokens() {
        use axum::{extract::Form, routing::post, Json, Router};
        use std::collections::HashMap;
        let app = Router::new().route("/token", post(|Form(body): Form<HashMap<String,String>>| async move {
            assert_eq!(body["grant_type"], "refresh_token"); assert_eq!(body["refresh_token"], "old-refresh");
            assert_eq!(body["client_id"], GROK_CLIENT_ID); assert_eq!(body["principal_type"], "Team");
            assert_eq!(body["principal_id"], "team-fixture"); assert!(!body.contains_key("client_secret"));
            Json(json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":3600}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result=refresh_grok_at(&reqwest::Client::builder().no_proxy().build().unwrap(), &json!({"refresh_token":"old-refresh"}),
            &json!({"raw":{"principal_type":"Team","principal_id":"team-fixture"},"note":"preserved"}), &format!("http://{address}/token"), 2000).await.unwrap().unwrap();
        server.abort();
        assert_eq!(result.secret["refresh_token"], "new-refresh");
        assert_eq!(result.secret["access_token"], "new-access");
        assert_eq!(result.config["token_endpoint"], GROK_TOKEN_ENDPOINT);
        assert_eq!(result.config["note"], "preserved");
        assert_eq!(result.config["expired"], "1970-01-01T01:00:02+00:00");
    }
    #[tokio::test]
    async fn valid_grok_access_does_not_refresh_or_use_imported_token_urls() {
        assert!(refresh_grok_at(
            &reqwest::Client::new(),
            &json!({"access_token":"valid"}),
            &json!({"expired":"2027-01-01T00:00:00Z","token_endpoint":"https://evil.test"}),
            "http://127.0.0.1:0/must-not-call",
            2000
        )
        .await
        .unwrap()
        .is_none());
    }
    #[tokio::test]
    async fn grok_refresh_errors_never_include_tokens_or_server_body() {
        use axum::{routing::post, Router};
        let app = Router::new().route(
            "/token",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    "private-server-response",
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result = refresh_grok_at(
            &reqwest::Client::builder().no_proxy().build().unwrap(),
            &json!({"refresh_token":"private-refresh"}),
            &json!({}),
            &format!("http://{address}/token"),
            2000,
        )
        .await
        .unwrap_err();
        server.abort();
        assert!(result.contains("400"));
        assert!(!result.contains("private"));
    }
}

#[cfg(test)]
mod invalid_grant_tests {
    use super::*;
    #[tokio::test]
    async fn revoked_refresh_is_classifiable_without_exposing_body() {
        use axum::{routing::post, Router};
        let app = Router::new().route(
            "/token",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    r#"{"error":"invalid_grant","error_description":"private-refresh-secret"}"#,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let error = refresh_grok_at(
            &client,
            &json!({"refresh_token":"private-refresh-secret"}),
            &json!({}),
            &format!("http://{addr}/token"),
            2000,
        )
        .await
        .unwrap_err();
        server.abort();
        assert!(error.contains("invalid_grant"));
        assert!(!error.contains("private-refresh-secret"));
    }
}
