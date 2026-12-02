//! Staged multi-provider OAuth state machine. No real authorization is started
//! here: a provider adapter reports completion explicitly, and a cancelled or
//! timed-out session can never publish a late credential.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static RUNTIME: OnceLock<StagedOAuthRuntime> = OnceLock::new();

/// Process-wide staged OAuth state shared by desktop commands and web dispatch.
pub fn staged_oauth_runtime() -> &'static StagedOAuthRuntime {
    RUNTIME.get_or_init(StagedOAuthRuntime::default)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagedVendor {
    Codex,
    Claude,
    Gemini,
    Grok,
}

impl StagedVendor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Grok => "grok",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagedPhase {
    Starting,
    Waiting,
    Succeeded,
    Cancelled,
    Expired,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedOAuthStatus {
    pub session_id: String,
    pub vendor: StagedVendor,
    pub method: String,
    pub phase: StagedPhase,
    /// Present only after a successful authorization, never on error paths.
    pub credential_json: Option<Value>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartStagedOAuthInput {
    pub vendor: StagedVendor,
    pub method: String,
    pub batch_name: Option<String>,
}

#[derive(Default)]
pub struct StagedOAuthRuntime {
    sessions: Mutex<HashMap<String, StagedOAuthStatus>>,
    sequence: Mutex<u64>,
}

impl StagedOAuthRuntime {
    pub fn start(&self, input: StartStagedOAuthInput) -> Result<StagedOAuthStatus, String> {
        if input.batch_name.as_deref().is_some_and(|name| name.trim().is_empty()) {
            return Err("batch name cannot be blank".to_string());
        }
        super::codex_oauth::providers::validate_launch_request(input.vendor, &input.method)?;
        let mut sequence = self.sequence.lock().map_err(|_| "runtime poisoned".to_string())?;
        *sequence += 1;
        // Random ids prevent a token holder from enumerating other sessions.
        let session_id = format!("oauth-{}-{}", *sequence, uuid::Uuid::new_v4().simple());
        let status = StagedOAuthStatus {
            session_id: session_id.clone(),
            vendor: input.vendor,
            method: input.method,
            phase: StagedPhase::Waiting,
            credential_json: None,
            error: None,
        };
        self.sessions
            .lock()
            .map_err(|_| "runtime poisoned".to_string())?
            .insert(session_id, status.clone());
        Ok(status)
    }

    pub fn status(&self, session_id: &str) -> Result<StagedOAuthStatus, String> {
        self.sessions
            .lock()
            .map_err(|_| "runtime poisoned".to_string())?
            .get(session_id)
            .cloned()
            .ok_or_else(|| "session not found".to_string())
    }

    pub fn cancel(&self, session_id: &str) -> Result<StagedOAuthStatus, String> {
        let mut sessions = self.sessions.lock().map_err(|_| "runtime poisoned".to_string())?;
        let status = sessions.get_mut(session_id).ok_or_else(|| "session not found".to_string())?;
        if matches!(status.phase, StagedPhase::Waiting | StagedPhase::Starting) {
            status.phase = StagedPhase::Cancelled;
            status.credential_json = None;
        }
        Ok(status.clone())
    }

    /// Provider adapter callback. A late success after cancel/expiry is ignored.
    pub fn complete(&self, session_id: &str, credential: Value) -> Result<StagedOAuthStatus, String> {
        let mut sessions = self.sessions.lock().map_err(|_| "runtime poisoned".to_string())?;
        let status = sessions.get_mut(session_id).ok_or_else(|| "session not found".to_string())?;
        if !matches!(status.phase, StagedPhase::Waiting | StagedPhase::Starting) {
            return Ok(status.clone());
        }
        status.phase = StagedPhase::Succeeded;
        status.credential_json = Some(credential);
        Ok(status.clone())
    }

    /// Provider denial or missing CLI: errors are generic and never contain a
    /// token, file path or protocol payload.
    pub fn fail(&self, session_id: &str, code: &str) -> Result<StagedOAuthStatus, String> {
        let mut sessions = self.sessions.lock().map_err(|_| "runtime poisoned".to_string())?;
        let status = sessions.get_mut(session_id).ok_or_else(|| "session not found".to_string())?;
        if matches!(status.phase, StagedPhase::Waiting | StagedPhase::Starting) {
            status.phase = StagedPhase::Failed;
            status.credential_json = None;
            status.error = Some(match code {
                "cli_missing" => "oauth cli not available".to_string(),
                "denied" => "oauth authorization denied".to_string(),
                _ => "oauth failed".to_string(),
            });
        }
        Ok(status.clone())
    }

    pub fn expire(&self, session_id: &str) -> Result<StagedOAuthStatus, String> {
        let mut sessions = self.sessions.lock().map_err(|_| "runtime poisoned".to_string())?;
        let status = sessions.get_mut(session_id).ok_or_else(|| "session not found".to_string())?;
        if matches!(status.phase, StagedPhase::Waiting | StagedPhase::Starting) {
            status.phase = StagedPhase::Expired;
            status.error = Some("oauth timeout".to_string());
        }
        Ok(status.clone())
    }

    pub fn shutdown(&self) -> usize {
        let mut sessions = self.sessions.lock().expect("runtime poisoned");
        sessions.retain(|_, status| matches!(status.phase, StagedPhase::Waiting | StagedPhase::Starting));
        sessions.len()
    }

    /// Validate a loopback callback. Unknown state, non-loopback hosts and
    /// missing PKCE verifiers are rejected without exposing the code.
    pub fn validate_callback(redirect_uri: &str, state: &str, expected_state: &str, pkce: Option<&str>) -> Result<(), String> {
        let uri = url::Url::parse(redirect_uri).map_err(|_| "invalid callback url".to_string())?;
        let host = uri.host_str().unwrap_or("");
        if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
            return Err("callback host is not loopback".to_string());
        }
        let callback_state = uri
            .query_pairs()
            .find_map(|(key, value)| (key == "state").then_some(value.into_owned()));
        if state != expected_state || state.is_empty() || callback_state.as_deref() != Some(state) {
            return Err("invalid callback state".to_string());
        }
        if !pkce.is_some_and(|value| !value.is_empty()) {
            return Err("missing PKCE verifier".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn runtime() -> StagedOAuthRuntime {
        StagedOAuthRuntime::default()
    }

    fn input() -> StartStagedOAuthInput {
        StartStagedOAuthInput {
            vendor: StagedVendor::Gemini,
            method: "browser".into(),
            batch_name: Some("batch".into()),
        }
    }

    #[test]
    fn oauth_late_success_after_cancel_is_not_saved() {
        let runtime = runtime();
        let started = runtime.start(input()).unwrap();
        runtime.cancel(&started.session_id).unwrap();
        let late = runtime.complete(&started.session_id, json!({"access_token": "synthetic"})).unwrap();
        assert_eq!(late.phase, StagedPhase::Cancelled);
        assert!(late.credential_json.is_none());
    }

    #[test]
    fn oauth_repeated_poll_appends_once() {
        let runtime = runtime();
        let started = runtime.start(input()).unwrap();
        let first = runtime.status(&started.session_id).unwrap();
        let second = runtime.status(&started.session_id).unwrap();
        assert_eq!(first, second);
        let completed = runtime.complete(&started.session_id, json!({"access_token": "synthetic"})).unwrap();
        assert_eq!(runtime.status(&started.session_id).unwrap(), completed);
        assert_eq!(runtime.status(&started.session_id).unwrap(), completed);
    }

    #[test]
    fn oauth_timeout_and_shutdown_are_recoverable() {
        let runtime = runtime();
        let started = runtime.start(input()).unwrap();
        let expired = runtime.expire(&started.session_id).unwrap();
        assert_eq!(expired.phase, StagedPhase::Expired);
        assert!(expired.error.as_deref().is_some_and(|message| !message.contains("synthetic")));
        assert_eq!(runtime.shutdown(), 0);
        assert!(runtime.start(input()).is_ok());
    }

    #[test]
    fn oauth_cli_missing_and_denial_are_safe() {
        let runtime = runtime();
        for code in ["cli_missing", "denied"] {
            let started = runtime.start(input()).unwrap();
            let failed = runtime.fail(&started.session_id, code).unwrap();
            assert_eq!(failed.phase, StagedPhase::Failed);
            assert!(failed.credential_json.is_none());
            assert!(!failed.error.as_deref().unwrap().contains("synthetic"));
            assert_eq!(
                runtime.complete(&started.session_id, json!({"access_token": "synthetic"})).unwrap().phase,
                StagedPhase::Failed,
            );
        }
    }

    #[test]
    fn oauth_callback_requires_loopback_state_and_pkce() {
        assert!(StagedOAuthRuntime::validate_callback(
            "http://127.0.0.1:12345/callback?state=s&code=c", "s", "s", Some("verifier"),
        ).is_ok());
        assert!(StagedOAuthRuntime::validate_callback(
            "https://evil.test/callback?state=s&code=c", "s", "s", Some("verifier"),
        ).is_err());
        assert!(StagedOAuthRuntime::validate_callback(
            "http://127.0.0.1/callback?state=wrong&code=c", "s", "s", Some("verifier"),
        ).is_err());
        assert!(StagedOAuthRuntime::validate_callback(
            "http://127.0.0.1/callback?state=s&code=c", "s", "s", None,
        ).is_err());
    }
}
