//! A grant is host state, never a field in an editable/copyable account document.
use super::super::{
    balance_driver::{resolve_balance, BalanceSelection},
    plugin_actions::LIFECYCLE,
    plugin_service::trusted_package,
    provider_registry,
    provider_runtime::failure,
};
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::error::AppError;
use crate::models::account_provider::{is_pack_provider, ProviderFeature, RequestTemplate};
use crate::models::route_credential::RouteCredential;
use crate::paths::AppPaths;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::BTreeSet;
use std::sync::Arc;

fn unavailable() -> AppError {
    failure(
        "provider.unavailable",
        "账号或供应商功能已停用、未选择或不可用。",
    )
}
fn stale() -> AppError {
    failure("provider.stale", "账号、授权或插件已变化，请重新确认。")
}
fn denied() -> AppError {
    failure(
        "provider.grant_required",
        "请先为当前账号确认该功能的网络权限。",
    )
}
fn storage(_: sqlx::Error) -> AppError {
    failure("provider.grant_storage", "无法读取或保存此账号的授权。")
}

/// Every origin, including a separate panel, is part of the explicit review.
/// A hostname match and global enablement alone confer no network access.
#[derive(Serialize)]
pub(crate) struct FeatureConsent {
    pub granted: bool,
    pub last: Option<super::TaskDiagnostic>,
    pub revision: String,
    pub origins: Vec<String>,
    pub requests: Vec<RequestTemplate>,
    pub feature_id: String,
    pub kind: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Grant {
    revision: String,
    // A revoke followed by a re-grant must not revive an in-flight task.
    generation: uuid::Uuid,
}

struct Binding {
    pack_id: String,
    provider_id: String,
    driver_id: String,
    feature: ProviderFeature,
    script: Arc<str>,
    settings: Value,
    api_key: Option<String>,
    revision: String,
}

impl Binding {
    // Caller holds the lifecycle read guard. Use the same validated bytes for
    // descriptor resolution and execution, not a second catalog snapshot.
    async fn load(
        paths: &AppPaths,
        row: &RouteCredential,
        feature_id: &str,
    ) -> Result<Self, AppError> {
        if row.kind != "api"
            || row.archived_at.is_some()
            || !matches!(row.status.as_str(), "ok" | "warning" | "error")
            || !is_pack_provider(&row.provider)
        {
            return Err(unavailable());
        }
        let (pack_id, _) = row.provider.split_once(':').ok_or_else(unavailable)?;
        let (manifest, package) = trusted_package(paths, pack_id)
            .await
            .map_err(|_| unavailable())?;
        let catalog = provider_registry::catalog(vec![(manifest, true)], vec![]);
        let feature = catalog
            .providers
            .iter()
            .find(|p| p.id == row.provider && p.available)
            .and_then(|p| {
                p.features
                    .iter()
                    .find(|f| f.id == feature_id && f.handler.is_some())
            })
            .ok_or_else(unavailable)?;
        let cfg: Value = serde_json::from_str(&row.config_json).map_err(|_| unavailable())?;
        let driver_id = format!("{}:{feature_id}", row.provider);
        let selection = if feature.kind == "balance" {
            if !matches!(resolve_balance(&cfg, &row.provider, &catalog),
                Ok(BalanceSelection::Plugin{driver_id: ref selected, ..}) if selected == &driver_id)
            {
                return Err(unavailable());
            }
            &cfg["relay_balance"]
        } else {
            let option = &cfg["provider_options"]["features"][feature_id];
            if cfg["provider_options"]["version"] != 1 || option["enabled"] != true {
                return Err(unavailable());
            }
            option
        };
        let settings =
            super::super::balance_driver::public_settings(feature, selection.get("settings"))?;
        let base = cfg["base_url"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(unavailable)?;
        if cfg["proxy_url"]
            .as_str()
            .is_some_and(|p| !p.trim().is_empty())
        {
            // No silent bypass of a required per-account proxy.
            return Err(failure(
                "provider.proxy_unsupported",
                "专属功能需要可验证的直连，不能使用账号代理。",
            ));
        }
        let api_key = if feature.requests.iter().any(|r| r.auth == "api_key") {
            let secrets: Value =
                serde_json::from_str(&row.secret_payload_json).map_err(|_| unavailable())?;
            Some(
                secrets["api_key"]
                    .as_str()
                    .filter(|s| {
                        !s.is_empty() && s.len() <= 8192 && s.bytes().all(|b| b.is_ascii_graphic())
                    })
                    .ok_or_else(unavailable)?
                    .to_owned(),
            )
        } else {
            None
        };
        // Bind only the relevant account inputs. Unrelated notes, counters and
        // balance snapshots do not cause a new permission prompt.
        let bytes = serde_json::to_vec(&(
            &row.id,
            &row.created_at,
            &row.platform,
            &driver_id,
            base,
            selection,
            &package.revision,
            &api_key,
        ))
        .map_err(|_| unavailable())?;
        Ok(Self {
            pack_id: pack_id.to_owned(),
            provider_id: row.provider.clone(),
            driver_id,
            feature: feature.clone(),
            settings,
            script: package.script.ok_or_else(unavailable)?.into(),
            api_key,
            revision: format!("{:x}", Sha256::digest(bytes)),
        })
    }
}

pub(crate) async fn feature_consent(
    paths: &AppPaths,
    pool: &SqlitePool,
    account: &str,
    feature: &str,
) -> Result<FeatureConsent, AppError> {
    let _lifecycle = LIFECYCLE.read().await;
    let mut tx = pool.begin().await.map_err(storage)?;
    let row = RouteCredentialRepository::get_tx(&mut tx, account)
        .await
        .map_err(|_| unavailable())?;
    let binding = Binding::load(paths, &row, feature).await?;
    let grant = match read_grant(&mut tx, &row, feature).await {
        Ok(g) if g.revision == binding.revision => Some(g),
        Err(e) if e.code() != "provider.grant_required" => return Err(e),
        _ => None,
    };
    let last = if let Some(g) = &grant {
        sqlx::query_scalar::<_,String>("SELECT value_json FROM plugin_scoped_state WHERE account_id=? AND plugin_id=? AND state_key='last'")
            .bind(account).bind(format!("provider-task:{}",binding.driver_id)).fetch_optional(&mut *tx).await.map_err(storage)?
            .and_then(|s|serde_json::from_str::<TaskRecord>(&s).ok()).filter(|r| r.grant==*g).map(|r|r.diagnostic)
    } else {
        None
    };
    tx.commit().await.map_err(storage)?;
    let requests = binding.feature.requests;
    let origins = requests
        .iter()
        .map(|r| r.origin.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(FeatureConsent {
        granted: grant.is_some(),
        last,
        revision: binding.revision,
        origins,
        requests,
        feature_id: binding.driver_id,
        kind: binding.feature.kind,
    })
}

fn namespace(provider: &str, feature: &str) -> String {
    format!("provider-grant:{provider}:{feature}")
}

pub(crate) async fn set_grant(
    paths: &AppPaths,
    pool: &SqlitePool,
    account: &str,
    feature: &str,
    reviewed: Option<&str>,
) -> Result<(), AppError> {
    let _lifecycle = LIFECYCLE.read().await;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(storage)?;
    let row = RouteCredentialRepository::get_tx(&mut tx, account)
        .await
        .map_err(|_| unavailable())?;
    if !is_pack_provider(&row.provider) || feature.is_empty() || feature.contains(':') {
        return Err(unavailable());
    }
    let key = namespace(&row.provider, feature);
    if let Some(revision) = reviewed {
        let binding = Binding::load(paths, &row, feature).await?;
        if revision != binding.revision {
            return Err(stale());
        }
        let grant = Grant {
            revision: binding.revision,
            generation: uuid::Uuid::new_v4(),
        };
        sqlx::query(
            "INSERT INTO plugin_scoped_state(account_id,plugin_id,state_key,value_json)
             VALUES(?,?,'consent',?) ON CONFLICT(account_id,plugin_id,state_key)
             DO UPDATE SET value_json=excluded.value_json",
        )
        .bind(account)
        .bind(key)
        .bind(serde_json::to_string(&grant)?)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    } else {
        // Revocation must work even when a package can no longer be loaded.
        sqlx::query("DELETE FROM plugin_scoped_state WHERE account_id=? AND plugin_id=? AND state_key='consent'")
            .bind(account).bind(key).execute(&mut *tx).await.map_err(storage)?;
    }
    tx.commit().await.map_err(storage)
}

async fn read_grant(
    tx: &mut Transaction<'_, Sqlite>,
    row: &RouteCredential,
    feature: &str,
) -> Result<Grant, AppError> {
    let raw = sqlx::query_scalar::<_, String>(
        "SELECT value_json FROM plugin_scoped_state
        WHERE account_id=? AND plugin_id=? AND state_key='consent'",
    )
    .bind(&row.id)
    .bind(namespace(&row.provider, feature))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    raw.and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(denied)
}

// Only the sanitized diagnostic and the small, typed action result are durable.
// A duplicate ID from an old grant is stale, never a fresh POST or a cached success.
#[derive(Serialize, Deserialize)]
struct TaskRecord {
    grant: Grant,
    diagnostic: super::TaskDiagnostic,
    action: Option<Value>,
}

/// Only the host can construct a scope. Do not derive Debug/Serialize: it owns
/// the auth material and the JS source, neither of which is a diagnostic.
pub(crate) struct TaskScope {
    paths: AppPaths,
    pool: SqlitePool,
    pub(super) account: String,
    pub(super) request_id: String,
    grant: Grant,
    disable_epoch: Option<uuid::Uuid>,
    grant_namespace: String,
    pub(super) sent: std::sync::atomic::AtomicBool,
    binding: Binding,
}

impl TaskScope {
    pub(crate) async fn load(
        paths: &AppPaths,
        pool: &SqlitePool,
        account: &str,
        feature: &str,
        request_id: &str,
    ) -> Result<Self, AppError> {
        if request_id.is_empty()
            || request_id.len() > 128
            || request_id
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(failure("provider.request_invalid", "调用标识无效。"));
        }
        let lifecycle = LIFECYCLE.read().await;
        let mut tx = pool.begin().await.map_err(storage)?;
        let row = RouteCredentialRepository::get_tx(&mut tx, account)
            .await
            .map_err(|_| unavailable())?;
        let grant = read_grant(&mut tx, &row, feature).await?;
        tx.commit().await.map_err(storage)?;
        let binding = Binding::load(paths, &row, feature).await?;
        if binding.revision != grant.revision {
            return Err(denied());
        }
        Ok(Self {
            paths: paths.clone(),
            pool: pool.clone(),
            account: account.to_owned(),
            request_id: request_id.to_owned(),
            grant,
            disable_epoch: lifecycle
                .get(&crate::services::plugin_service::packs_dir(paths).join(&binding.pack_id))
                .copied(),
            sent: Default::default(),
            grant_namespace: namespace(&binding.provider_id, &binding.feature.id),
            binding,
        })
    }

    pub(super) async fn check(&self) -> Result<(), AppError> {
        let lifecycle = LIFECYCLE.read().await;
        self.check_under_lifecycle(&lifecycle).await
    }

    pub(crate) async fn check_under_lifecycle(
        &self,
        lifecycle: &std::collections::BTreeMap<std::path::PathBuf, uuid::Uuid>,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        let row = RouteCredentialRepository::get_tx(&mut tx, &self.account)
            .await
            .map_err(|_| stale())?;
        let grant = read_grant(&mut tx, &row, &self.binding.feature.id)
            .await
            .map_err(|_| stale())?;
        tx.commit().await.map_err(storage)?;
        let binding = Binding::load(&self.paths, &row, &self.binding.feature.id)
            .await
            .map_err(|_| stale())?;
        if grant != self.grant
            || lifecycle
                .get(
                    &crate::services::plugin_service::packs_dir(&self.paths).join(&binding.pack_id),
                )
                .copied()
                != self.disable_epoch
            || binding.revision != self.binding.revision
        {
            return Err(stale());
        }
        Ok(())
    }

    pub(crate) async fn commit_reading_if_current(
        &self,
        original: &RouteCredential,
        snapshot: Value,
    ) -> Result<RouteCredential, AppError> {
        let lifecycle = LIFECYCLE.read().await;
        self.check_under_lifecycle(&lifecycle).await?;
        let expected_grant = (
            self.grant_namespace.clone(),
            serde_json::to_string(&self.grant).map_err(|_| stale())?,
        );
        RouteCredentialRepository::commit_balance_snapshot_with_grant(
            &self.pool,
            original,
            snapshot,
            expected_grant,
            |row, cfg| {
                let Ok(before) = serde_json::from_str::<Value>(&original.config_json) else {
                    return false;
                };
                let key = |r: &RouteCredential| {
                    serde_json::from_str::<Value>(&r.secret_payload_json)
                        .ok()
                        .map(|s| s["api_key"].clone())
                };
                row.created_at == original.created_at
                    && row.platform == original.platform
                    && matches!(row.status.as_str(), "ok" | "warning" | "error")
                    && key(row) == key(original)
                    && ["relay_balance", "base_url", "proxy_url"]
                        .iter()
                        .all(|k| cfg[*k] == before[*k])
            },
        )
        .await
    }

    async fn task_tx(
        &self,
        lifecycle: &std::collections::BTreeMap<std::path::PathBuf, uuid::Uuid>,
    ) -> Result<Transaction<'_, Sqlite>, AppError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        let row = RouteCredentialRepository::get_tx(&mut tx, &self.account)
            .await
            .map_err(|_| stale())?;
        if read_grant(&mut tx, &row, &self.feature().id)
            .await
            .map_err(|_| stale())?
            != self.grant
            || lifecycle
                .get(&crate::services::plugin_service::packs_dir(&self.paths).join(self.pack()))
                .copied()
                != self.disable_epoch
            || Binding::load(&self.paths, &row, &self.feature().id)
                .await
                .map_err(|_| stale())?
                .revision
                != self.binding.revision
        {
            return Err(stale());
        }
        Ok(tx)
    }

    fn task_namespace(&self) -> String {
        format!("provider-task:{}", self.driver())
    }

    async fn store(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        result: &super::ProviderTaskResult,
    ) -> Result<(), AppError> {
        let action = self.feature().kind == "action";
        let record = TaskRecord {
            grant: self.grant.clone(),
            diagnostic: super::TaskDiagnostic {
                checked_at: chrono::Utc::now().to_rfc3339(),
                status: result.status.clone(),
                error_code: result.error_code.clone(),
            },
            action: if action { result.result.clone() } else { None },
        };
        let encoded = serde_json::to_string(&record).map_err(|_| stale())?;
        let mut keys = vec!["last".to_owned()];
        if action {
            keys.push(format!("action:{}", self.request_id));
        }
        for key in keys {
            sqlx::query("INSERT INTO plugin_scoped_state(account_id,plugin_id,state_key,value_json) VALUES(?,?,?,?)
              ON CONFLICT(account_id,plugin_id,state_key) DO UPDATE SET value_json=excluded.value_json")
                .bind(&self.account).bind(self.task_namespace()).bind(key).bind(&encoded).execute(&mut **tx).await.map_err(storage)?;
        }
        Ok(())
    }

    /// The receipt and conservative crash outcome must commit together *before* I/O.
    pub(super) async fn claim_action(&self) -> Result<Option<super::ProviderTaskResult>, AppError> {
        let lifecycle = LIFECYCLE.read().await;
        let mut tx = self.task_tx(&lifecycle).await?;
        let claimed=sqlx::query("INSERT INTO plugin_effect_receipts(account_id,plugin_id,event_id,created_at) VALUES(?,?,?,?)
            ON CONFLICT(account_id,plugin_id,event_id) DO NOTHING")
            .bind(&self.account).bind(self.task_namespace()).bind(&self.request_id).bind(chrono::Utc::now().to_rfc3339())
            .execute(&mut *tx).await.map_err(storage)?.rows_affected();
        if claimed == 0 {
            let saved=sqlx::query_scalar::<_,String>("SELECT value_json FROM plugin_scoped_state WHERE account_id=? AND plugin_id=? AND state_key=?")
                .bind(&self.account).bind(self.task_namespace()).bind(format!("action:{}",self.request_id)).fetch_optional(&mut *tx).await.map_err(storage)?;
            let record = saved
                .and_then(|s| serde_json::from_str::<TaskRecord>(&s).ok())
                .filter(|r| r.grant == self.grant)
                .ok_or_else(stale)?;
            tx.commit().await.map_err(storage)?;
            return Ok(Some(super::ProviderTaskResult {
                request_id: self.request_id.clone(),
                status: record.diagnostic.status,
                error_code: record.diagnostic.error_code,
                result: record.action,
            }));
        }
        self.store(
            &mut tx,
            &super::ProviderTaskResult {
                request_id: self.request_id.clone(),
                status: "unknown".into(),
                error_code: Some("provider.pending".into()),
                result: None,
            },
        )
        .await?;
        tx.commit().await.map_err(storage)?;
        Ok(None)
    }

    pub(super) async fn finish(&self, result: &super::ProviderTaskResult) -> Result<(), AppError> {
        let lifecycle = LIFECYCLE.read().await;
        let mut tx = self.task_tx(&lifecycle).await?;
        self.store(&mut tx, result).await?;
        tx.commit().await.map_err(storage)
    }

    pub(super) fn pack(&self) -> &str {
        &self.binding.pack_id
    }
    pub(super) fn driver(&self) -> &str {
        &self.binding.driver_id
    }
    pub(super) fn feature(&self) -> &ProviderFeature {
        &self.binding.feature
    }
    pub(super) fn settings(&self) -> Value {
        self.binding.settings.clone()
    }
    pub(super) fn script(&self) -> Arc<str> {
        self.binding.script.clone()
    }
    pub(super) fn api_key(&self) -> Option<&str> {
        self.binding.api_key.as_deref()
    }
}
