//! The plugin center is a projection of existing account configurations. Neither
//! this read model nor the marketplace is consulted in the gateway hot path.
use crate::database::repositories::route_credential_repository::database_error;
use crate::database::repositories::route_pool_repository::UNIFIED_POOL_PLATFORM;
use crate::error::AppError;
use crate::models::pipeline::{DirectionConfig, PipelineConfig, PipelineMode, PluginInstance};
use crate::services::builtin_plugins::{self, PluginLane};
pub(crate) use migration::editable_pipeline;
mod migration;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::collections::BTreeSet;

#[derive(Serialize)]
pub struct AccountUsage {
    id: String,
    name: String,
    provider: String,
    revision: String,
    editable: bool,
    enabled: BTreeSet<String>,
    disabled: BTreeSet<String>,
    bypassed: Vec<&'static str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltinToggle {
    id: String,
    plugin_id: String,
    revision: String,
    enabled: bool,
}

fn invalid(code: &'static str, message: &str) -> AppError {
    AppError::Validation {
        code,
        message: message.into(),
        details: None,
        recoverable: true,
    }
}

fn revision(id: &str, provider: &str, updated: &str, raw: &str) -> String {
    let mut digest = Sha256::new();
    for field in [id, provider, updated, raw] {
        digest.update((field.len() as u64).to_be_bytes());
        digest.update(field.as_bytes());
    }
    format!("{:x}", digest.finalize())
}

fn stale() -> AppError {
    invalid(
        "plugin.account_stale",
        "账号配置已变化，请核对最新状态后重试。",
    )
}

fn summarize(id: String, name: String, provider: String, updated: &str, raw: &str) -> AccountUsage {
    let mut item = AccountUsage {
        revision: revision(&id, &provider, updated, raw),
        id,
        name,
        provider,
        editable: false,
        enabled: BTreeSet::new(),
        disabled: BTreeSet::new(),
        bypassed: vec![],
    };
    let Ok(cfg) = serde_json::from_str::<Value>(raw) else {
        return item;
    };
    let Ok(pipeline) = editable_pipeline(&cfg) else {
        return item;
    };
    item.editable = true;
    for (name, lane) in [
        ("request", pipeline.request),
        ("response", pipeline.response),
        (
            "recovery",
            pipeline.recovery.unwrap_or_else(migration::empty_lane),
        ),
    ] {
        if lane.mode == PipelineMode::Passthrough {
            item.bypassed.push(name);
        }
        for plugin in lane.chain {
            if !plugin.enabled || lane.mode == PipelineMode::Passthrough {
                item.disabled.insert(plugin.id);
            } else if lane.mode == PipelineMode::Process {
                item.enabled.insert(plugin.id);
            }
        }
    }
    item
}

pub async fn usage(pool: &SqlitePool) -> Result<Vec<AccountUsage>, AppError> {
    use futures_util::TryStreamExt;
    // Do not query secret_payload_json, or serialize account config to the UI.
    let mut rows = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT id, display_name, provider, updated_at, config_json FROM route_credentials
         WHERE platform = ? AND archived_at IS NULL AND status != 'revoked' ORDER BY display_name, id",
    ).bind(UNIFIED_POOL_PLATFORM).fetch(pool);
    let mut result = Vec::new();
    while let Some((id, name, provider, updated, raw)) = rows
        .try_next()
        .await
        .map_err(|e| database_error("database.plugin_usage", "Could not read plugin usage", e))?
    {
        result.push(summarize(id, name, provider, &updated, &raw));
    }
    Ok(result)
}

/// Disabling an instance preserves its position and parameters.
pub(crate) fn toggle_instance(
    lane: &mut DirectionConfig,
    plugin: &builtin_plugins::BuiltinPluginDescriptor,
    enabled: bool,
) -> Result<(), AppError> {
    if lane.mode == PipelineMode::Passthrough {
        return Err(invalid(
            "plugin.lane_bypassed",
            "该方向已透传，请先在账号高级设置中调整。",
        ));
    }
    if let Some(item) = lane.chain.iter_mut().find(|p| p.id == plugin.id) {
        item.enabled = enabled;
    } else if enabled {
        lane.chain.push(PluginInstance {
            id: plugin.id.clone(),
            enabled,
            config: plugin.defaults.clone(),
        });
    }
    Ok(())
}

pub async fn toggle(pool: &SqlitePool, input: BuiltinToggle) -> Result<AccountUsage, AppError> {
    let plugin = builtin_plugins::list()
        .into_iter()
        .find(|p| p.id == input.plugin_id)
        .ok_or_else(|| invalid("plugin.not_builtin", "只能在此管理内置插件。"))?;
    let (name, provider, updated, raw) = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT display_name, provider, updated_at, config_json FROM route_credentials
         WHERE id = ? AND platform = ? AND archived_at IS NULL AND status != 'revoked'",
    )
    .bind(&input.id)
    .bind(UNIFIED_POOL_PLATFORM)
    .fetch_optional(pool)
    .await
    .map_err(|e| database_error("database.plugin_usage", "Could not read plugin usage", e))?
    .ok_or_else(stale)?;
    if input.revision != revision(&input.id, &provider, &updated, &raw) {
        return Err(stale());
    }
    let mut cfg: Value = serde_json::from_str(&raw).map_err(|_| migration::unsupported())?;
    let mut pipeline = editable_pipeline(&cfg)?;
    let lane = match plugin.lane {
        PluginLane::Request => &mut pipeline.request,
        PluginLane::Response => &mut pipeline.response,
        PluginLane::Recovery => pipeline.recovery.get_or_insert_with(migration::empty_lane),
        PluginLane::Both => return Err(migration::unsupported()),
    };
    toggle_instance(lane, &plugin, input.enabled)?;
    builtin_plugins::validate(&pipeline)?;
    cfg["pipeline"] = serde_json::to_value(pipeline)?;
    cfg.as_object_mut()
        .expect("checked object")
        .remove("headers");
    let next = cfg.to_string();
    let now = chrono::Utc::now().to_rfc3339();
    // Check the reviewed snapshot again at the write boundary. Never replace a concurrent edit.
    let result = sqlx::query(
        "UPDATE route_credentials SET config_json = ?, updated_at = ?
         WHERE id = ? AND platform = ? AND provider = ? AND updated_at = ? AND config_json = ?
           AND archived_at IS NULL AND status != 'revoked'",
    )
    .bind(&next)
    .bind(&now)
    .bind(&input.id)
    .bind(UNIFIED_POOL_PLATFORM)
    .bind(&provider)
    .bind(&updated)
    .bind(&raw)
    .execute(pool)
    .await
    .map_err(|e| {
        database_error(
            "database.plugin_toggle",
            "Could not update plugin settings",
            e,
        )
    })?;
    if result.rows_affected() != 1 {
        return Err(stale());
    }
    Ok(summarize(input.id, name, provider, &now, &next))
}
