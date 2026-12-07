//! Refresh Google installed-app credentials by provider, never by pool identity.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::time::Duration;

// Public installed-application metadata shipped by the official Gemini CLI:
// google-gemini/gemini-cli/packages/core/src/code_assist/oauth2.ts.
pub(crate) const GEMINI_CLIENT_ID: &str =
    "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com";
pub(crate) const GEMINI_CLIENT_SECRET: &str = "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";
pub(crate) const GEMINI_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

pub(crate) struct GeminiCredentialUpdate {
    pub secret: Value,
    pub config: Value,
}

impl std::fmt::Debug for GeminiCredentialUpdate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("GeminiCredentialUpdate { [REDACTED] }")
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}
fn millis(value: &Value, key: &str) -> Option<i64> {
    let raw = value.get(key)?;
    raw.as_i64().or_else(|| raw.as_str()?.parse().ok())
}
fn field(secret: &Value, config: &Value, key: &str) -> Option<String> {
    text(secret, key)
        .or_else(|| text(config, key))
        .or_else(|| config.get("raw").and_then(|raw| text(raw, key)))
}

pub(crate) async fn refresh_gemini_credential(
    client: &reqwest::Client,
    secret: &Value,
    config: &Value,
) -> Result<Option<GeminiCredentialUpdate>, String> {
    refresh_gemini_at(
        client,
        secret,
        config,
        GEMINI_TOKEN_ENDPOINT,
        Utc::now().timestamp_millis(),
    )
    .await
}

async fn refresh_gemini_at(
    client: &reqwest::Client,
    secret: &Value,
    config: &Value,
    token_endpoint: &str,
    now_ms: i64,
) -> Result<Option<GeminiCredentialUpdate>, String> {
    let expiry = millis(config, "expiry_date")
        .or_else(|| millis(secret, "expiry_date"))
        .or_else(|| config.get("raw").and_then(|raw| millis(raw, "expiry_date")))
        .or_else(|| {
            text(config, "expired")
                .and_then(|time| DateTime::parse_from_rfc3339(&time).ok())
                .map(|time| time.timestamp_millis())
        });
    let needs_refresh = field(secret, config, "access_token").is_none()
        || config.get("expired").and_then(Value::as_bool) == Some(true)
        || expiry.is_some_and(|expiry| expiry <= now_ms.saturating_add(60_000));
    if !needs_refresh {
        return Ok(None);
    }
    let refresh_token = field(secret, config, "refresh_token")
        .ok_or_else(|| "Gemini 凭证已过期且缺少 refresh_token，请重新授权".to_string())?;
    let client_id = field(secret, config, "client_id").unwrap_or_else(|| GEMINI_CLIENT_ID.into());
    let client_secret = field(secret, config, "client_secret")
        .or_else(|| (client_id == GEMINI_CLIENT_ID).then(|| GEMINI_CLIENT_SECRET.into()));
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token),
        ("client_id", client_id.clone()),
    ];
    if let Some(client_secret) = client_secret {
        form.push(("client_secret", client_secret));
    }
    // Production callers always use Google's token endpoint, never an imported arbitrary URL.
    let mut response = client
        .post(token_endpoint)
        .timeout(Duration::from_secs(20))
        .form(&form)
        .send()
        .await
        .map_err(|_| "Gemini 凭证刷新请求失败，请检查网络或重新授权".to_string())?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Gemini 凭证刷新响应读取失败".to_string())?
    {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("Gemini 凭证刷新响应过大".into());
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
            "Gemini 凭证刷新失败（invalid_grant），请重新授权".into()
        } else {
            format!(
                "Gemini 凭证刷新失败（HTTP {}），请稍后重试",
                status.as_u16()
            )
        });
    }
    let result: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Gemini 凭证刷新响应格式无效".to_string())?;
    let access_token = text(&result, "access_token")
        .ok_or_else(|| "Gemini 凭证刷新未返回有效 access_token".to_string())?;
    let expires_in = millis(&result, "expires_in")
        .filter(|seconds| *seconds > 0)
        .ok_or_else(|| "Gemini 凭证刷新未返回有效过期时间".to_string())?;
    let expires_at_ms = expires_in
        .checked_mul(1000)
        .and_then(|delta| now_ms.checked_add(delta))
        .ok_or_else(|| "Gemini 凭证刷新过期时间无效".to_string())?;
    let expires_at = DateTime::from_timestamp_millis(expires_at_ms)
        .ok_or_else(|| "Gemini 凭证刷新过期时间无效".to_string())?;
    let mut next_secret = secret.clone();
    let mut next_config = config.clone();
    if !next_secret.is_object() || !next_config.is_object() {
        return Err("Gemini 凭证结构无效".into());
    }
    next_secret["access_token"] = json!(access_token);
    if let Some(rotated) = text(&result, "refresh_token") {
        next_secret["refresh_token"] = json!(rotated);
    }
    next_config["expired"] = json!(expires_at.to_rfc3339());
    next_config["expiry_date"] = json!(expires_at_ms);
    next_config["expires_in"] = json!(expires_in);
    next_config["client_id"] = json!(client_id);
    next_config["token_endpoint"] = json!(GEMINI_TOKEN_ENDPOINT);
    if let Some(raw) = next_config.get_mut("raw").and_then(Value::as_object_mut) {
        raw.insert("expiry_date".into(), json!(expires_at_ms));
        raw.insert("access_token".into(), next_secret["access_token"].clone());
        if let Some(refresh) = next_secret.get("refresh_token") {
            raw.insert("refresh_token".into(), refresh.clone());
        }
    }
    Ok(Some(GeminiCredentialUpdate {
        secret: next_secret,
        config: next_config,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn refreshes_expired_cli_credentials_and_rotated_tokens() {
        use axum::{extract::Form, routing::post, Json, Router};
        use std::collections::HashMap;
        let app = Router::new().route("/token", post(|Form(body): Form<HashMap<String,String>>| async move {
            assert_eq!(body["grant_type"], "refresh_token");
            assert_eq!(body["refresh_token"], "fixture-old-refresh");
            assert_eq!(body["client_id"], GEMINI_CLIENT_ID);
            assert_eq!(body["client_secret"], GEMINI_CLIENT_SECRET);
            Json(json!({"access_token":"fixture-new-access","refresh_token":"fixture-new-refresh","expires_in":3600}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let update = refresh_gemini_at(&reqwest::Client::builder().no_proxy().build().unwrap(),
            &json!({"access_token":"fixture-old-access","refresh_token":"fixture-old-refresh"}),
            &json!({"other":"preserved", "raw":{"expiry_date":1000,"access_token":"fixture-old-access","refresh_token":"fixture-old-refresh"}}),
            &format!("http://{address}/token"), 2000).await.unwrap().unwrap();
        server.abort();
        assert_eq!(update.secret["access_token"], "fixture-new-access");
        assert_eq!(update.secret["refresh_token"], "fixture-new-refresh");
        assert_eq!(update.config["raw"]["expiry_date"], 3602000);
        assert_eq!(update.config["raw"]["refresh_token"], "fixture-new-refresh");
        assert_eq!(update.config["other"], "preserved");
        assert_eq!(update.config["token_endpoint"], GEMINI_TOKEN_ENDPOINT);
        assert!(update.config["expired"].as_str().is_some());
    }
    #[tokio::test]
    async fn valid_cli_expiry_does_not_make_refresh_network_requests() {
        assert!(refresh_gemini_at(
            &reqwest::Client::new(),
            &json!({"access_token":"valid"}),
            &json!({"raw":{"expiry_date":3600000}}),
            "http://127.0.0.1:0/must-not-call",
            2000
        )
        .await
        .unwrap()
        .is_none());
    }
    #[tokio::test]
    async fn expired_access_only_credentials_return_actionable_safe_error() {
        let error = refresh_gemini_at(
            &reqwest::Client::new(),
            &json!({"access_token":"do-not-expose"}),
            &json!({"raw":{"expiry_date":1000}}),
            "http://127.0.0.1:0/must-not-call",
            2000,
        )
        .await
        .unwrap_err();
        assert!(error.contains("重新授权"));
        assert!(!error.contains("do-not-expose"));
    }
    #[tokio::test]
    async fn token_errors_do_not_expose_response_secrets() {
        use axum::{routing::post, Router};
        let app = Router::new().route(
            "/token",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    "fixture-private-server-token",
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let error = refresh_gemini_at(
            &reqwest::Client::builder().no_proxy().build().unwrap(),
            &json!({"refresh_token":"fixture-refresh"}),
            &json!({}),
            &format!("http://{address}/token"),
            2000,
        )
        .await
        .unwrap_err();
        server.abort();
        assert!(error.contains("400"));
        assert!(!error.contains("fixture-private-server-token"));
        assert!(!error.contains("fixture-refresh"));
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
        let error = refresh_gemini_at(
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
