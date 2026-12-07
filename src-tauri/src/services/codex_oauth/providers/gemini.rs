use super::super::{
    oauth_error,
    process::{LoginInfo, LoginProcess},
    CodexOAuthMethod,
};
use crate::{
    error::AppError,
    services::gemini_oauth::{GEMINI_CLIENT_ID, GEMINI_CLIENT_SECRET, GEMINI_TOKEN_ENDPOINT},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;

fn failed() -> AppError {
    oauth_error(
        "oauth.authorization_failed",
        "Gemini 授权失败，请检查网络或重新授权。",
    )
}
pub(super) fn gemini_authorization(port: u16, state: &str, verifier: &str) -> Url {
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").expect("constant URL");
    url.query_pairs_mut().extend_pairs([
        ("client_id", GEMINI_CLIENT_ID), ("redirect_uri", &format!("http://127.0.0.1:{port}/oauth2callback")),
        ("response_type", "code"), ("scope", "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile"),
        ("state", state), ("code_challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))),
        ("code_challenge_method", "S256"), ("access_type", "offline"), ("prompt", "consent select_account"),
    ]);
    url
}
pub(super) fn parse_callback(
    request: &str,
    expected_state: &str,
) -> Result<Option<String>, AppError> {
    let invalid = || {
        oauth_error(
            "oauth.invalid_callback",
            "OAuth 回调无效、已过期或已被拒绝，请重新授权。",
        )
    };
    let parts: Vec<_> = request.split_whitespace().collect();
    if parts.len() != 3
        || parts[0] != "GET"
        || !matches!(parts[2], "HTTP/1.1" | "HTTP/1.0")
        || !parts[1].starts_with('/')
        || parts[1].starts_with("//")
    {
        return Err(invalid());
    }
    let url = Url::parse(&format!("http://127.0.0.1{}", parts[1])).map_err(|_| invalid())?;
    if url.path() != "/oauth2callback" {
        return Ok(None);
    }
    let pairs: Vec<_> = url.query_pairs().into_owned().collect();
    let states: Vec<_> = pairs.iter().filter(|(k, _)| k == "state").collect();
    let codes: Vec<_> = pairs.iter().filter(|(k, _)| k == "code").collect();
    if states.len() != 1
        || states[0].1 != expected_state
        || codes.len() != 1
        || codes[0].1.trim().is_empty()
        || pairs.iter().any(|(k, _)| k == "error")
    {
        return Err(invalid());
    }
    Ok(Some(codes[0].1.clone()))
}
fn parse_callback_request(
    request: &str,
    state: &str,
    port: u16,
) -> Result<Option<String>, AppError> {
    let invalid = || {
        oauth_error(
            "oauth.invalid_callback",
            "OAuth callback was rejected; please authorize again",
        )
    };
    if !request.ends_with("\r\n\r\n") {
        return Err(invalid());
    }
    let mut lines = request.split("\r\n");
    let line = lines.next().ok_or_else(invalid)?;
    let hosts: Vec<_> = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case("host"))
        .collect();
    if hosts.len() != 1 || hosts[0].1.trim() != format!("127.0.0.1:{port}") {
        return Err(invalid());
    }
    parse_callback(line, state)
}
pub(super) struct GeminiLogin {
    listener: Option<TcpListener>,
    state: String,
    verifier: String,
    port: u16,
    credential: Option<Value>,
    client: reqwest::Client,
    #[cfg(test)]
    test_endpoints: Option<(String, String)>,
}
impl GeminiLogin {
    pub(super) fn new() -> Result<Self, AppError> {
        let client =
            crate::services::http_client::build_outbound_http_client(Some(Duration::from_secs(30)))
                .map_err(|_| failed())?;
        Ok(Self {
            listener: None,
            state: format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ),
            verifier: format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ),
            port: 0,
            credential: None,
            client,
            #[cfg(test)]
            test_endpoints: None,
        })
    }
}
#[async_trait::async_trait]
impl LoginProcess for GeminiLogin {
    async fn start_login(&mut self, method: CodexOAuthMethod) -> Result<LoginInfo, AppError> {
        if method != CodexOAuthMethod::Browser {
            return Err(oauth_error(
                "oauth.unsupported_method",
                "Gemini 仅支持浏览器授权",
            ));
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| failed())?;
        self.port = listener.local_addr().map_err(|_| failed())?.port();
        self.listener = Some(listener);
        Ok(LoginInfo {
            login_id: uuid::Uuid::new_v4().to_string(),
            authorization_url: gemini_authorization(self.port, &self.state, &self.verifier)
                .to_string(),
            user_code: None,
            client_id: Some(GEMINI_CLIENT_ID.into()),
        })
    }
    async fn wait_for_login(&mut self) -> Result<(), AppError> {
        let listener = self.listener.as_ref().ok_or_else(failed)?;
        let code = loop {
            let (mut socket, peer) = listener.accept().await.map_err(|_| failed())?;
            if !peer.ip().is_loopback() {
                continue;
            }
            let read = async {
                let mut bytes = Vec::new();
                let mut byte = [0u8; 1];
                while bytes.len() < 8192 {
                    if socket.read(&mut byte).await.map_err(|_| failed())? == 0 {
                        break;
                    }
                    bytes.push(byte[0]);
                    if bytes.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                if !bytes.ends_with(b"\r\n\r\n") {
                    return Err(failed());
                }
                let line = std::str::from_utf8(&bytes).map_err(|_| failed())?;
                parse_callback_request(line, &self.state, self.port)
            };
            let parsed = match tokio::time::timeout(Duration::from_secs(3), read).await {
                Ok(r) => r,
                Err(_) => continue,
            };
            let (status, message) = match &parsed {
                Ok(Some(_)) => (
                    "200 OK",
                    "Authorization received. Return to AI Switch to review and save.",
                ),
                Ok(None) => ("404 Not Found", "Not found"),
                Err(_) => (
                    "400 Bad Request",
                    "Authorization failed. Return to AI Switch and try again.",
                ),
            };
            let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}", message.len());
            let _ = tokio::time::timeout(
                Duration::from_secs(1),
                socket.write_all(response.as_bytes()),
            )
            .await;
            if let Some(code) = parsed? {
                break code;
            }
        };
        self.listener = None;
        let endpoint = GEMINI_TOKEN_ENDPOINT;
        #[cfg(test)]
        let endpoint = self
            .test_endpoints
            .as_ref()
            .map(|endpoints| endpoints.0.as_str())
            .unwrap_or(endpoint);
        let response = self
            .client
            .post(endpoint)
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", GEMINI_CLIENT_ID),
                ("client_secret", GEMINI_CLIENT_SECRET),
                (
                    "redirect_uri",
                    &format!("http://127.0.0.1:{}/oauth2callback", self.port),
                ),
                ("code_verifier", &self.verifier),
                ("code", &code),
            ])
            .send()
            .await
            .map_err(|_| failed())?;
        let mut value = read_json(response).await?;
        if value["access_token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .is_none()
            || value["refresh_token"]
                .as_str()
                .filter(|v| !v.is_empty())
                .is_none()
        {
            return Err(failed());
        }
        let expires_in = value["expires_in"]
            .as_i64()
            .filter(|v| *v > 0 && *v <= 31_536_000)
            .ok_or_else(failed)?;
        value["expiry_date"] = json!(chrono::Utc::now().timestamp_millis() + expires_in * 1000);
        value["expired"] = json!(chrono::DateTime::from_timestamp_millis(
            value["expiry_date"].as_i64().unwrap()
        )
        .ok_or_else(failed)?
        .to_rfc3339());
        value["type"] = json!("gemini");
        value["client_id"] = json!(GEMINI_CLIENT_ID);
        // Userinfo is optional enrichment; a failure must not discard minted credentials.
        let userinfo_endpoint = "https://www.googleapis.com/oauth2/v2/userinfo";
        #[cfg(test)]
        let userinfo_endpoint = self
            .test_endpoints
            .as_ref()
            .map(|endpoints| endpoints.1.as_str())
            .unwrap_or(userinfo_endpoint);
        if let Ok(response) = self
            .client
            .get(userinfo_endpoint)
            .bearer_auth(value["access_token"].as_str().unwrap())
            .send()
            .await
        {
            if let Ok(user) = read_json(response).await {
                if let Some(email) = user["email"].as_str() {
                    value["email"] = json!(email);
                }
            }
        }
        self.credential = Some(value);
        Ok(())
    }
    async fn read_auth_json(&self) -> Result<String, AppError> {
        self.credential
            .as_ref()
            .map(Value::to_string)
            .ok_or_else(failed)
    }
    async fn cleanup(mut self: Box<Self>, _cancel_login: bool) -> Result<(), AppError> {
        self.listener = None;
        self.credential = None;
        self.verifier.clear();
        self.state.clear();
        Ok(())
    }
}
async fn read_json(mut response: reqwest::Response) -> Result<Value, AppError> {
    if !response.status().is_success() {
        return Err(failed());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| failed())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_releases_ephemeral_callback_listener_without_credentials() {
        let mut login = GeminiLogin::new().unwrap();
        let info = login.start_login(CodexOAuthMethod::Browser).await.unwrap();
        let port = Url::parse(&info.authorization_url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "redirect_uri")
            .map(|(_, v)| Url::parse(&v).unwrap().port().unwrap())
            .unwrap();
        assert!(login.read_auth_json().await.is_err());
        Box::new(login).cleanup(true).await.unwrap();
        assert!(TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .is_ok());
    }
}

#[cfg(test)]
mod callback_flow_tests {
    use super::*;
    #[test]
    fn callback_rejects_invalid_state_and_wrong_origin() {
        let good = "GET /oauth2callback?state=s&code=c HTTP/1.1\r\nHost: 127.0.0.1:12345\r\n\r\n";
        assert_eq!(
            parse_callback_request(good, "s", 12345).unwrap(),
            Some("c".into())
        );
        for request in [
            good.replace("state=s", "state=bad"),
            good.replace("127.0.0.1:12345", "evil.test"),
            good.replace("Host:", "Host: evil.test\r\nHost:"),
            good.replace("/oauth2callback?", "https://evil.test/oauth2callback?"),
        ] {
            let error = parse_callback_request(&request, "s", 12345).unwrap_err();
            assert!(!error.to_string().contains("evil.test"));
        }
    }
    #[tokio::test]
    async fn mock_callback_exchanges_pkce_code_and_stages_without_real_vendor() {
        use axum::{
            extract::Form,
            routing::{get, post},
            Json, Router,
        };
        use std::collections::HashMap;
        let app = Router::new().route("/token",post(|Form(form):Form<HashMap<String,String>>| async move {
            assert_eq!(form["grant_type"],"authorization_code");
            assert_eq!(form["client_id"],GEMINI_CLIENT_ID);
            assert_eq!(form["code"],"fixture-code");
            assert_eq!(form["code_verifier"].len(),64);
            assert!(form["redirect_uri"].starts_with("http://127.0.0.1:"));
            Json(json!({"access_token":"fixture-access","refresh_token":"fixture-refresh","expires_in":3600}))
        })).route("/user",get(||async{Json(json!({"email":"mock@example.test"}))}));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut login = GeminiLogin::new().unwrap();
        login.client = reqwest::Client::builder().no_proxy().build().unwrap();
        login.test_endpoints = Some((
            format!("http://{addr}/token"),
            format!("http://{addr}/user"),
        ));
        login.start_login(CodexOAuthMethod::Browser).await.unwrap();
        let port = login.port;
        let state = login.state.clone();
        let task = tokio::spawn(async move {
            login.wait_for_login().await.unwrap();
            login
        });
        let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        socket.write_all(format!("GET /oauth2callback?state={state}&code=fixture-code HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
        let login = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap();
        let draft: Value = serde_json::from_str(&login.read_auth_json().await.unwrap()).unwrap();
        assert_eq!(draft["type"], "gemini");
        assert_eq!(draft["email"], "mock@example.test");
        assert_eq!(draft["refresh_token"], "fixture-refresh");
        Box::new(login).cleanup(false).await.unwrap();
        assert!(TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .is_ok());
        server.abort();
    }
}
