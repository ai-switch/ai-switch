use super::*;
use crate::database::{create_memory_pool, run_migrations};
use crate::error::AppError;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use process::{LoginInfo, LoginProcess};
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Default)]
struct Controls {
    complete: Notify,
    cleaned: AtomicBool,
    cancelled: AtomicBool,
    failed: AtomicBool,
    cleanup_failed: AtomicBool,
    hold_cleanup: AtomicBool,
    cleanup_started: AtomicBool,
    release_cleanup: Notify,
}
struct FakeProcess(Arc<Controls>);
#[async_trait::async_trait]
impl LoginProcess for FakeProcess {
    async fn start_login(&mut self, _method: CodexOAuthMethod) -> Result<LoginInfo, AppError> {
        Ok(LoginInfo {
            login_id: "fixture-login".to_string(),
            authorization_url: "https://auth.openai.com/oauth/authorize".to_string(),
            user_code: None,
            client_id: Some("fixture-client".to_string()),
        })
    }
    async fn wait_for_login(&mut self) -> Result<(), AppError> {
        self.0.complete.notified().await;
        if self.0.failed.load(Ordering::SeqCst) {
            Err(oauth_error(
                "codex_oauth.login_failed",
                "Authorization failed",
            ))
        } else {
            Ok(())
        }
    }
    async fn read_auth_json(&self) -> Result<String, AppError> {
        let token = format!(
            "e30.{}.fixture",
            URL_SAFE_NO_PAD
                .encode(json!({"email":"oauth@example.test","aud":"fixture-client"}).to_string())
        );
        Ok(json!({"auth_mode":"chatgpt", "tokens": {"id_token":token,"access_token":"fixture-access-secret","refresh_token":"fixture-refresh-secret","account_id":"fixture-account"}}).to_string())
    }
    async fn cleanup(self: Box<Self>, cancel_login: bool) -> Result<(), AppError> {
        self.0.cleanup_started.store(true, Ordering::SeqCst);
        if self.0.hold_cleanup.load(Ordering::SeqCst) {
            self.0.release_cleanup.notified().await;
        }
        self.0.cancelled.store(cancel_login, Ordering::SeqCst);
        self.0.cleaned.store(true, Ordering::SeqCst);
        if self.0.cleanup_failed.load(Ordering::SeqCst) {
            return Err(oauth_error(
                "codex_oauth.cleanup_failed",
                "Could not clean up temporary credentials",
            ));
        }
        Ok(())
    }
}
fn input(name: &str) -> StartCodexOAuthInput {
    StartCodexOAuthInput {
        method: CodexOAuthMethod::Browser,
        batch_name: name.to_string(),
        vendor: OAuthVendor::Codex,
        prepare_only: false,
    }
}
async fn pool() -> sqlx::SqlitePool {
    let pool = create_memory_pool().await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}
async fn begin(
    runtime: &CodexOAuthRuntime,
    pool: &sqlx::SqlitePool,
    controls: Arc<Controls>,
    lifetime: Duration,
) -> CodexOAuthStatus {
    runtime
        .start_with_factory(
            pool.clone(),
            input("OAuth batch"),
            || Ok(Box::new(FakeProcess(controls))),
            lifetime,
        )
        .await
        .unwrap()
}
async fn terminal(runtime: &CodexOAuthRuntime, id: &str) -> CodexOAuthStatus {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let status = runtime.status(id).await.unwrap();
            if status.status.is_terminal() {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn validates_batch_before_starting_any_process() {
    let runtime = CodexOAuthRuntime::default();
    let count = AtomicUsize::new(0);
    let error = runtime
        .start_with_factory(
            pool().await,
            input("  "),
            || {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(FakeProcess(Arc::default())))
            },
            Duration::from_secs(60),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.batch_name_required");
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn permits_only_one_session_and_cancel_waits_for_cleanup_without_importing() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    let started = begin(&runtime, &pool, controls.clone(), Duration::from_secs(60)).await;
    let error = runtime
        .start_with_factory(
            pool.clone(),
            input("second"),
            || panic!("must reject before spawn"),
            Duration::from_secs(60),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "codex_oauth.busy");
    let cancelled = runtime.cancel(&started.session_id).await.unwrap();
    assert_eq!(cancelled.status, CodexOAuthPhase::Cancelled);
    assert!(controls.cleaned.load(Ordering::SeqCst));
    assert!(controls.cancelled.load(Ordering::SeqCst));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM batches")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        runtime.cancel(&started.session_id).await.unwrap().status,
        CodexOAuthPhase::Cancelled
    );
}

#[tokio::test]
async fn expires_without_polling_and_cleans_up_process() {
    let runtime = CodexOAuthRuntime::default();
    let controls = Arc::new(Controls::default());
    let started = begin(
        &runtime,
        &pool().await,
        controls.clone(),
        Duration::from_millis(20),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let status = runtime.status(&started.session_id).await.unwrap();
    assert_eq!(status.status, CodexOAuthPhase::Expired);
    assert!(controls.cleaned.load(Ordering::SeqCst));
    assert!(status.authorization_url.is_none());
}

#[tokio::test]
async fn imports_once_and_repeated_poll_or_late_cancel_cannot_duplicate_or_expose_tokens() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    let started = begin(&runtime, &pool, controls.clone(), Duration::from_secs(60)).await;
    controls.complete.notify_one();
    let status = terminal(&runtime, &started.session_id).await;
    assert_eq!(status.status, CodexOAuthPhase::Succeeded);
    assert!(controls.cleaned.load(Ordering::SeqCst));
    assert!(!controls.cancelled.load(Ordering::SeqCst));
    assert_eq!(
        status.account.as_ref().unwrap().email.as_deref(),
        Some("oauth@example.test")
    );
    assert!(!serde_json::to_string(&status).unwrap().contains("secret"));
    let cancelled = runtime.cancel(&started.session_id).await.unwrap();
    assert_eq!(cancelled.status, CodexOAuthPhase::Succeeded);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn failed_login_and_application_shutdown_both_release_the_session() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    controls.failed.store(true, Ordering::SeqCst);
    let started = begin(&runtime, &pool, controls.clone(), Duration::from_secs(60)).await;
    controls.complete.notify_one();
    assert_eq!(
        terminal(&runtime, &started.session_id).await.status,
        CodexOAuthPhase::Failed
    );
    assert!(controls.cleaned.load(Ordering::SeqCst));
    let next = Arc::new(Controls::default());
    let started = begin(&runtime, &pool, next.clone(), Duration::from_secs(60)).await;
    runtime.shutdown().await;
    assert_eq!(
        runtime.status(&started.session_id).await.unwrap().status,
        CodexOAuthPhase::Cancelled
    );
    assert!(next.cleaned.load(Ordering::SeqCst));
}

#[tokio::test]
async fn cleanup_failure_is_visible_and_never_commits_an_account_or_empty_batch() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    controls.cleanup_failed.store(true, Ordering::SeqCst);
    let started = begin(&runtime, &pool, controls.clone(), Duration::from_secs(60)).await;
    controls.complete.notify_one();
    let status = terminal(&runtime, &started.session_id).await;
    assert_eq!(status.status, CodexOAuthPhase::Failed);
    assert_eq!(status.error.unwrap().code, "codex_oauth.cleanup_failed");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM batches")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn cancellation_during_cleanup_prevents_the_not_yet_started_transaction() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    controls.hold_cleanup.store(true, Ordering::SeqCst);
    let started = begin(&runtime, &pool, controls.clone(), Duration::from_secs(60)).await;
    controls.complete.notify_one();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !controls.cleanup_started.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let release = controls.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        release.release_cleanup.notify_one();
    });
    let status = runtime.cancel(&started.session_id).await.unwrap();
    assert_eq!(status.status, CodexOAuthPhase::Cancelled);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn prepared_oauth_returns_credentials_without_saving_even_without_batch_name() {
    let runtime = CodexOAuthRuntime::default();
    let pool = pool().await;
    let controls = Arc::new(Controls::default());
    let staged = serde_json::from_value(json!({
        "method":"browser", "batch_name":"", "prepare_only":true, "vendor":"codex"
    }))
    .unwrap();
    let status = runtime
        .start_with_factory(
            pool.clone(),
            staged,
            || Ok(Box::new(FakeProcess(controls.clone()))),
            Duration::from_secs(60),
        )
        .await
        .expect("prepare does not need a batch name");
    controls.complete.notify_one();
    let done = terminal(&runtime, &status.session_id).await;
    assert_eq!(done.status, CodexOAuthPhase::Succeeded);
    assert!(done.account.is_none());
    let value = serde_json::to_value(done).unwrap();
    assert_eq!(value["credential"]["type"], "codex");
    assert_eq!(value["credential"]["access_token"], "fixture-access-secret");
    for table in ["route_credentials", "batches"] {
        let count: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "preparation must not persist {table}");
    }
    assert!(controls.cleaned.load(Ordering::SeqCst));
}

struct PreparedProviderProcess {
    provider: &'static str,
    cleaned: Arc<AtomicBool>,
}
#[async_trait::async_trait]
impl LoginProcess for PreparedProviderProcess {
    async fn start_login(&mut self, _method: CodexOAuthMethod) -> Result<LoginInfo, AppError> {
        Ok(LoginInfo {
            login_id: "prepared-fixture".into(),
            authorization_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            user_code: None,
            client_id: None,
        })
    }
    async fn wait_for_login(&mut self) -> Result<(), AppError> {
        Ok(())
    }
    async fn read_auth_json(&self) -> Result<String, AppError> {
        Ok(json!({"type":self.provider,"access_token":"fixture-access","refresh_token":"fixture-refresh","email":"fixture@example.test"}).to_string())
    }
    async fn cleanup(self: Box<Self>, _cancel: bool) -> Result<(), AppError> {
        self.cleaned.store(true, Ordering::SeqCst);
        Ok(())
    }
}
#[tokio::test]
async fn prepares_all_vendor_credentials_once_without_creating_any_batch_or_account() {
    let pool = pool().await;
    for (vendor, provider) in [
        (OAuthVendor::Claude, "claude"),
        (OAuthVendor::Gemini, "gemini"),
        (OAuthVendor::Grok, "grok"),
    ] {
        let runtime = CodexOAuthRuntime::default();
        let cleaned = Arc::new(AtomicBool::new(false));
        let started = runtime
            .start_with_factory(
                pool.clone(),
                StartCodexOAuthInput {
                    vendor,
                    method: CodexOAuthMethod::Browser,
                    batch_name: String::new(),
                    prepare_only: true,
                },
                || {
                    Ok(Box::new(PreparedProviderProcess {
                        provider,
                        cleaned: cleaned.clone(),
                    }))
                },
                Duration::from_secs(10),
            )
            .await
            .unwrap();
        let done = terminal(&runtime, &started.session_id).await;
        assert_eq!(done.status, CodexOAuthPhase::Succeeded);
        assert_eq!(done.credential.as_ref().unwrap()["type"], provider);
        assert!(done.account.is_none());
        assert!(cleaned.load(Ordering::SeqCst));
        let polled = runtime.status(&started.session_id).await.unwrap();
        assert_eq!(polled.credential, done.credential);
        let cancelled = runtime.cancel(&started.session_id).await.unwrap();
        assert_eq!(cancelled.credential, done.credential);
    }
    for table in ["route_credentials", "batches"] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {table}"))
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
}

#[test]
fn credential_draft_is_redacted_from_debug_diagnostics() {
    let status = CodexOAuthStatus {
        session_id: "fixture".into(),
        vendor: OAuthVendor::Gemini,
        method: CodexOAuthMethod::Browser,
        status: CodexOAuthPhase::Succeeded,
        authorization_url: None,
        user_code: None,
        expires_at: String::new(),
        account: None,
        credential: Some(json!({"access_token":"private-secret-fixture"})),
        error: None,
    };
    assert!(!format!("{status:?}").contains("private-secret-fixture"));
}
