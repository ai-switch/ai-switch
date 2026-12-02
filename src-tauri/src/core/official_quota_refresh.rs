//! Provider-aware quota refresh contract. Transport is injected so the
//! snapshot application can be verified without a real login; a provider that
//! cannot be reached reports Unknown rather than manufacturing zeroes.

use crate::services::official_quota::{
    apply_official_quota_snapshot, provider_for, OfficialQuotaSnapshot, QuotaProvider,
};

pub trait QuotaFetcher {
    fn fetch(&self, provider: QuotaProvider) -> Result<Option<OfficialQuotaSnapshot>, String>;
}

/// Refresh the credential config from an upstream snapshot. The provider is
/// derived from the stored credential, never from a client-supplied label.
pub fn refresh_official_quota<F: QuotaFetcher>(
    fetcher: &F,
    credential: &crate::models::route_credential::RouteCredential,
) -> Result<Option<String>, String> {
    let provider = provider_for(&credential.provider);
    if provider == QuotaProvider::Unknown {
        return Ok(None);
    }
    match fetcher.fetch(provider)? {
        Some(snapshot) => apply_official_quota_snapshot(&credential.config_json, &snapshot).map(Some),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FixtureFetcher;
    impl QuotaFetcher for FixtureFetcher {
        fn fetch(&self, provider: QuotaProvider) -> Result<Option<OfficialQuotaSnapshot>, String> {
            if provider == QuotaProvider::Claude {
                Ok(Some(OfficialQuotaSnapshot {
                    primary_remain: Some(42),
                    reset_primary: Some("2026-12-02T00:00:00Z".into()),
                    ..Default::default()
                }))
            } else {
                Ok(None)
            }
        }
    }

    fn credential(provider: &str) -> crate::models::route_credential::RouteCredential {
        serde_json::from_value(json!({
            "id": "cred", "platform": "claude", "kind": "official",
            "provider": provider, "display_name": "Fixture", "email": null,
            "status": "active", "sort_order": 0, "route_priority": 0,
            "max_concurrency": 1, "batch_id": null, "batch_name": null,
            "secret_payload_json": "{}", "config_json": "{\"future\":\"keep\"}", "preview_json": "{}",
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
            "subscription_type": null, "primary_remain": null, "weekly_remain": null,
            "reset_primary": null, "reset_weekly": null,
            "transient_failure_count": 0, "next_retry_at": null, "cooldown_until": null,
            "last_failure_kind": null, "last_failure_message": null,
            "last_failure_response_json": null, "active_request_count": 0,
            "request_count": 0, "success_count": 0, "failure_count": 0,
            "success_rate": null, "last_duration_ms": null, "avg_recent_duration_ms": null,
            "quota_remaining": null, "quota_limit": null, "quota_used": null,
            "quota_updated_at": null, "archived_at": null,
        }))
        .unwrap()
    }

    #[test]
    fn quota_refresh_uses_stored_provider_and_preserves_unknown_keys() {
        let refreshed = refresh_official_quota(&FixtureFetcher, &credential("claude"))
            .unwrap()
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&refreshed).unwrap();
        assert_eq!(value["future"], "keep");
        assert_eq!(value["primary_remain"], 42);
        assert_eq!(value["reset_primary"], "2026-12-02T00:00:00Z");
    }

    #[test]
    fn quota_refresh_does_not_invent_data_for_unknown_or_unavailable() {
        assert!(refresh_official_quota(&FixtureFetcher, &credential("mystery")).unwrap().is_none());
        assert!(refresh_official_quota(&FixtureFetcher, &credential("gemini")).unwrap().is_none());
    }
}
