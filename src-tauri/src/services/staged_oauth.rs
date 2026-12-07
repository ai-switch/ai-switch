//! Compatibility DTOs for subscription OAuth; all work belongs to the real runtime.
pub use super::codex_oauth::OAuthVendor as StagedVendor;
use super::codex_oauth::{
    CodexOAuthMethod, CodexOAuthPhase, CodexOAuthRuntime, CodexOAuthStatus, StartCodexOAuthInput,
};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartStagedOAuthInput {
    pub vendor: StagedVendor,
    pub method: String,
    #[serde(default)]
    pub batch_name: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct StagedOAuthStatus {
    pub session_id: String,
    pub vendor: StagedVendor,
    pub method: CodexOAuthMethod,
    pub phase: CodexOAuthPhase,
    pub authorization_url: Option<String>,
    pub user_code: Option<String>,
    pub expires_at: String,
    pub credential_json: Option<Value>,
    pub error: Option<String>,
}
impl From<CodexOAuthStatus> for StagedOAuthStatus {
    fn from(value: CodexOAuthStatus) -> Self {
        Self {
            session_id: value.session_id,
            vendor: value.vendor,
            method: value.method,
            phase: value.status,
            authorization_url: value.authorization_url,
            user_code: value.user_code,
            expires_at: value.expires_at,
            credential_json: value.credential,
            error: value.error.map(|error| error.message),
        }
    }
}
#[derive(Default)]
pub struct StagedOAuthRuntime {
    runtime: CodexOAuthRuntime,
}
pub fn staged_oauth_runtime() -> &'static StagedOAuthRuntime {
    static RUNTIME: std::sync::OnceLock<StagedOAuthRuntime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| StagedOAuthRuntime {
        runtime: super::codex_oauth::shared_runtime().clone(),
    })
}
impl StagedOAuthRuntime {
    pub async fn start(
        &self,
        pool: SqlitePool,
        input: StartStagedOAuthInput,
    ) -> Result<StagedOAuthStatus, AppError> {
        super::codex_oauth::providers::validate_launch_request(input.vendor, &input.method)
            .map_err(|_| {
                super::codex_oauth::oauth_error(
                    "oauth.unsupported_method",
                    "Unsupported OAuth provider or method",
                )
            })?;
        self.runtime
            .start(
                pool,
                StartCodexOAuthInput {
                    vendor: input.vendor,
                    method: if input.method == "device_code" {
                        CodexOAuthMethod::DeviceCode
                    } else {
                        CodexOAuthMethod::Browser
                    },
                    batch_name: input.batch_name.unwrap_or_default(),
                    prepare_only: true,
                },
            )
            .await
            .map(Into::into)
    }
    pub async fn status(&self, id: &str) -> Result<StagedOAuthStatus, AppError> {
        self.runtime.status(id).await.map(Into::into)
    }
    pub async fn cancel(&self, id: &str) -> Result<StagedOAuthStatus, AppError> {
        self.runtime.cancel(id).await.map(Into::into)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn subscription_oauth_starts_real_loopback_and_cancel_waits_without_importing() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let runtime = StagedOAuthRuntime::default();
        let started = runtime
            .start(
                pool.clone(),
                StartStagedOAuthInput {
                    vendor: StagedVendor::Gemini,
                    method: "browser".into(),
                    batch_name: None,
                },
            )
            .await
            .unwrap();
        let waiting = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let status = runtime.status(&started.session_id).await.unwrap();
                if status.phase == CodexOAuthPhase::Waiting {
                    break status;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let url = url::Url::parse(waiting.authorization_url.as_deref().unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        let redirect = url
            .query_pairs()
            .find(|(key, _)| key == "redirect_uri")
            .unwrap()
            .1
            .into_owned();
        let port = url::Url::parse(&redirect).unwrap().port().unwrap();
        assert!(runtime
            .start(
                pool.clone(),
                StartStagedOAuthInput {
                    vendor: StagedVendor::Gemini,
                    method: "browser".into(),
                    batch_name: None
                }
            )
            .await
            .is_err());
        assert_eq!(
            runtime.cancel(&started.session_id).await.unwrap().phase,
            CodexOAuthPhase::Cancelled
        );
        assert!(
            tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
                .await
                .is_ok()
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM route_credentials")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
}
