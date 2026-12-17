//! Only the host binds account identities and plugin namespaces. A binding spans
//! one upstream attempt (including the period while a response is streaming).
use super::LIFECYCLE;
use crate::models::pipeline::{resolve_pipeline, PluginInstance};
use crate::services::builtin_plugins::BuiltinPluginDescriptor;
use crate::services::{plugin_host, plugin_middleware, plugin_service};
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};
use tokio::sync::Mutex;

enum RuntimeBinding {
    Package(Arc<plugin_service::Package>),
    Builtin {
        descriptor: BuiltinPluginDescriptor,
        script: &'static str,
    },
}

struct Binding {
    instance: PluginInstance,
    runtime: RuntimeBinding,
}

pub(crate) struct AccountHooks {
    account: String,
    platform: String,
    bindings: Vec<Binding>,
}

// Serialize snapshot → invoke → commit across the entire chain, including
// duplicate delivery. Fixed stripes avoid retaining one lock per account.
fn composition_lock(account: &str) -> &'static Mutex<()> {
    static LOCKS: LazyLock<[Mutex<()>; 64]> =
        LazyLock::new(|| std::array::from_fn(|_| Mutex::new(())));
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    account.hash(&mut hash);
    &LOCKS[hash.finish() as usize % LOCKS.len()]
}

impl RuntimeBinding {
    fn descriptor(&self) -> &BuiltinPluginDescriptor {
        match self {
            Self::Package(package) => &package.descriptor,
            Self::Builtin { descriptor, .. } => descriptor,
        }
    }
}

impl AccountHooks {
    pub(crate) fn bind(account: &str, platform: &str, config: &str) -> Option<Self> {
        let pipeline = resolve_pipeline(config).ok()??;
        if pipeline.version != 2 {
            return None;
        }
        let mut seen = HashSet::new();
        let bindings: Vec<_> = plugin_middleware::enabled(&pipeline)
            .into_iter()
            .filter(|p| seen.insert(&p.id))
            .filter_map(|p| {
                let runtime = if p.id.starts_with("pack:") {
                    RuntimeBinding::Package(plugin_service::loaded(&p.id)?)
                } else {
                    RuntimeBinding::Builtin {
                        descriptor: crate::services::plugin_middleware::descriptor(&p.id)?,
                        script: crate::services::builtin_plugins::embedded_script(&p.id)?,
                    }
                };
                let descriptor = runtime.descriptor();
                if !descriptor
                    .hooks
                    .as_ref()?
                    .iter()
                    .any(|h| matches!(h.as_str(), "onFailure" | "onComplete"))
                {
                    return None;
                }
                Some(Binding {
                    instance: p.clone(),
                    runtime,
                })
            })
            .collect();
        (!bindings.is_empty()).then(|| Self {
            account: account.to_owned(),
            platform: platform.to_owned(),
            bindings,
        })
    }

    pub(crate) fn platform(&self) -> &str {
        &self.platform
    }

    pub(crate) fn account(&self) -> &str {
        &self.account
    }

    /// Each plugin sees the last committed snapshot. An invalid or unavailable
    /// plugin cannot veto a later one or turn the upstream result into an error.
    pub(crate) async fn dispatch(
        &self,
        pool: &SqlitePool,
        request: uuid::Uuid,
        event: &Value,
    ) -> bool {
        let hook = if event["success"] == true {
            "onComplete"
        } else {
            "onFailure"
        };
        let event_id = format!("{request}:{}:{hook}", event["attempt"]);
        let _composition = composition_lock(&self.account).lock().await;
        let mut owners = HashMap::new();
        let mut changed = false;
        for binding in &self.bindings {
            let id = binding.instance.id.as_str();
            if !binding
                .runtime
                .descriptor()
                .hooks
                .as_ref()
                .is_some_and(|hooks| hooks.iter().any(|h| h == hook))
            {
                continue;
            }
            match binding
                .run(pool, &self.account, &event_id, hook, event)
                .await
            {
                Ok(Some(commit)) => {
                    changed |= commit.changed;
                    for (field, value) in commit.fields {
                        if let Some((previous, old)) = owners.insert(field, (id, value.clone())) {
                            if old != value {
                                plugin_host::record_account_override(id, hook, previous, field);
                            }
                        }
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    plugin_host::record_host_diagnostic(id, "account_event", "transaction failed")
                }
            }
        }
        changed
    }
}

#[derive(Default)]
struct Commit {
    changed: bool,
    fields: HashMap<&'static str, Value>,
}

impl Binding {
    // Recheck the first effective instance, not merely another occurrence in
    // the opposite lane. A disabled, replaced or reconfigured instance is stale.
    fn current(&self, config: &str) -> bool {
        let Ok(Some(pipeline)) = resolve_pipeline(config) else {
            return false;
        };
        pipeline.version == 2
            && plugin_middleware::enabled(&pipeline)
                .into_iter()
                .find(|p| p.id == self.instance.id)
                == Some(&self.instance)
    }

    fn loaded(&self) -> bool {
        match &self.runtime {
            RuntimeBinding::Package(package) => plugin_service::loaded(&self.instance.id)
                .is_some_and(|now| Arc::ptr_eq(&now, package)),
            RuntimeBinding::Builtin { descriptor, script } => {
                crate::services::plugin_middleware::descriptor(&self.instance.id).as_ref()
                    == Some(descriptor)
                    && crate::services::builtin_plugins::embedded_script(&self.instance.id)
                        == Some(*script)
            }
        }
    }

    async fn run(
        &self,
        pool: &SqlitePool,
        account: &str,
        event_id: &str,
        hook: &'static str,
        event: &Value,
    ) -> Result<Option<Commit>, sqlx::Error> {
        let id = &self.instance.id;
        let descriptor = self.runtime.descriptor();
        let caps = descriptor.capabilities.as_deref().unwrap_or_default();
        let Some(row) = sqlx::query(
            "SELECT config_json,status,transient_failure_count,cooldown_until,last_failure_message
             FROM route_credentials WHERE id=? AND archived_at IS NULL",
        )
        .bind(account)
        .fetch_optional(pool)
        .await?
        else {
            return Ok(None);
        };
        if !self.current(row.get("config_json")) || !self.loaded() {
            return Ok(None);
        }
        let mut context = json!({"event_id":event_id,"plugin_id":id,"phase":hook});
        if caps.iter().any(|c| c == "account.read") {
            context["account"] = json!({
                "id": account, "status": row.get::<String,_>("status"),
                "failure_count": row.get::<i64,_>("transient_failure_count"),
                "cooldown_until": row.get::<Option<String>,_>("cooldown_until"),
                "last_failure_message": row.get::<Option<String>,_>("last_failure_message"),
            });
        }
        if caps.iter().any(|c| c == "state.read") {
            let mut state = serde_json::Map::new();
            for (key, value) in sqlx::query_as::<_, (String,String)>(
                "SELECT state_key,value_json FROM plugin_scoped_state WHERE account_id=? AND plugin_id=?")
                .bind(account).bind(id).fetch_all(pool).await? {
                state.insert(key, serde_json::from_str(&value).unwrap_or(Value::Null));
            }
            context["state"] = Value::Object(state);
        }
        let config = Value::Object(self.instance.config.clone());
        let body = match &self.runtime {
            RuntimeBinding::Package(package) => package
                .invoke(hook, event, &context, &config)
                .map(|result| result.body),
            RuntimeBinding::Builtin { .. } => {
                let config = plugin_middleware::merged_config(id, &config);
                let outcome = plugin_host::invoke(id, hook, event, &context, &config);
                Some(outcome.value)
            }
        };
        let Some(body) = body else { return Ok(None) };
        if body == *event {
            return Ok(None);
        }
        let Some(actions) = plugin_host::checked_actions(id, caps, hook, "account_event", &body)
        else {
            return Ok(None);
        };
        if actions.iter().all(|a| a["type"] == "log") {
            return Ok(None);
        }

        // No JavaScript runs inside the transaction. A global disable or a
        // reinstall invalidates the captured Arc, even if the ID was reused.
        let _lifecycle = LIFECYCLE.read().await;
        if !self.loaded() {
            return Ok(None);
        }
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let Some((config, status)) = sqlx::query_as::<_, (String, String)>(
            "SELECT config_json,status FROM route_credentials WHERE id=? AND archived_at IS NULL",
        )
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?
        else {
            return Ok(None);
        };
        if !self.current(&config) {
            return Ok(None);
        }
        let now = chrono::Utc::now();
        let inserted = sqlx::query(
            "INSERT OR IGNORE INTO plugin_effect_receipts(account_id,plugin_id,event_id,created_at) VALUES(?,?,?,?)")
            .bind(account).bind(id).bind(event_id).bind(now.to_rfc3339()).execute(&mut *tx).await?;
        if inserted.rows_affected() == 0 {
            return Ok(None);
        }
        let writable = !matches!(status.as_str(), "paused" | "revoked");
        let mut commit = Commit::default();
        for action in actions {
            match action["type"].as_str() {
                Some("account.update") if writable => {
                    let status = action["status"].as_str();
                    let cooldown = action["cooldown_seconds"]
                        .as_u64()
                        .map(|s| (now + chrono::Duration::seconds(s as i64)).to_rfc3339());
                    let result = sqlx::query(
                        "UPDATE route_credentials SET status=COALESCE(?1,status),
                         cooldown_until=COALESCE(?2,cooldown_until),next_retry_at=COALESCE(?2,next_retry_at),updated_at=?3
                         WHERE id=?4 AND ((?1 IS NOT NULL AND status IS NOT ?1) OR
                         (?2 IS NOT NULL AND (cooldown_until IS NOT ?2 OR next_retry_at IS NOT ?2)))")
                        .bind(status).bind(&cooldown).bind(now.to_rfc3339()).bind(account).execute(&mut *tx).await?;
                    let updated = result.rows_affected() > 0;
                    commit.changed |= updated;
                    if updated {
                        for field in ["status", "cooldown_seconds"] {
                            if !action[field].is_null() {
                                commit.fields.insert(field, action[field].clone());
                            }
                        }
                    }
                }
                Some("account.success") if writable => {
                    let result = sqlx::query(
                        "UPDATE route_credentials SET transient_failure_count=0,semantic_failure_streak_count=0,
                         semantic_failure_streak_fingerprint=NULL,cooldown_until=NULL,next_retry_at=NULL,status='ok',updated_at=?
                         WHERE id=? AND (status!='ok' OR transient_failure_count!=0 OR semantic_failure_streak_count!=0 OR
                         semantic_failure_streak_fingerprint IS NOT NULL OR cooldown_until IS NOT NULL OR next_retry_at IS NOT NULL)")
                        .bind(now.to_rfc3339()).bind(account).execute(&mut *tx).await?;
                    let updated = result.rows_affected() > 0;
                    commit.changed |= updated;
                    if updated {
                        commit.fields.insert("status", json!("ok"));
                        commit.fields.insert("cooldown_seconds", Value::Null);
                    }
                }
                Some("state.set" | "state.increment") => {
                    let increment = action["type"] == "state.increment";
                    let value = if increment {
                        &action["amount"]
                    } else {
                        &action["value"]
                    };
                    sqlx::query(
                        "INSERT INTO plugin_scoped_state(account_id,plugin_id,state_key,value_json) VALUES(?,?,?,?)
                         ON CONFLICT(account_id,plugin_id,state_key) DO UPDATE SET value_json=CASE WHEN ?
                         THEN CAST(CAST(value_json AS INTEGER)+CAST(excluded.value_json AS INTEGER) AS TEXT)
                         ELSE excluded.value_json END")
                        .bind(account).bind(id).bind(action["key"].as_str()).bind(value.to_string()).bind(increment)
                        .execute(&mut *tx).await?;
                }
                _ => {}
            }
        }
        // Provider task receipts are durable idempotency records, not part of
        // the rolling per-account middleware history.
        sqlx::query(
            "DELETE FROM plugin_effect_receipts WHERE rowid IN (
             SELECT rowid FROM plugin_effect_receipts WHERE account_id=? AND plugin_id NOT LIKE 'provider-task:%'
             ORDER BY rowid DESC LIMIT -1 OFFSET 4096)")
            .bind(account).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(commit))
    }
}
