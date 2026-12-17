//! Reviewed provider templates are materialized into a single account. The
//! runtime never resolves defaults from the currently installed manifest.
use crate::error::AppError;
use crate::models::account_provider::{
    FeatureLane, ProviderCatalog, ProviderFeature, RegisteredProvider,
};
use crate::models::pipeline::PipelineConfig;
use crate::models::route_credential::RouteCredential;
use crate::models::route_relay_balance::{
    RelayBalanceConfig, RelayBalanceProvider, RELAY_BALANCE_CONFIG_KEY as BALANCE,
    RELAY_BALANCE_SNAPSHOT_KEY as SNAPSHOT,
};
use crate::services::builtin_plugins::validate as validate_pipeline;
use crate::services::plugin_center::{editable_pipeline, toggle_instance};
use crate::services::provider_registry::match_provider;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureChange {
    pub id: String,
    pub enabled: bool,
    pub driver: Option<String>,
    /// Built-in drivers use the legacy RelayBalanceConfig shape; provider-owned
    /// drivers receive an opaque, account-local object owned by that provider.
    pub settings: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderDraftInput {
    pub provider: String,
    pub selection: String,
    pub template_version: u32,
    pub base_url: String,
    pub credential_id: Option<String>,
    pub changes: Vec<FeatureChange>,
}

#[derive(Debug, Deserialize)]
pub struct ProviderDraft {
    #[serde(flatten)]
    pub input: ProviderDraftInput,
    pub revision: String,
    pub base_revision: String,
    /// Only the single-account editor can have staged the pipeline already.
    #[serde(default)]
    pub pipeline_materialized: bool,
}

#[derive(Serialize)]
pub struct ProviderPreview {
    pub revision: String,
    pub base_revision: String,
    pub template_version: u32,
    pub changes: Vec<Value>,
    pub conflicts: Vec<String>,
}

fn invalid(message: &str) -> AppError {
    AppError::Validation {
        code: "provider.draft_invalid",
        message: message.to_owned(),
        details: None,
        recoverable: true,
    }
}

pub fn stale() -> AppError {
    AppError::Validation {
        code: "provider.preview_stale",
        message: "账号、供应商或选择已变化，请重新预览。".into(),
        details: None,
        recoverable: true,
    }
}

// Bind the review to the exact account, requested changes and server-side
// state. The digest is an optimistic concurrency token, not an authorization.
fn base_revision(
    input: &ProviderDraftInput,
    row: Option<&RouteCredential>,
) -> Result<String, AppError> {
    let base = row.map(|r| (&r.id, &r.provider, &r.config_json, &r.updated_at));
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(input, base))?)
    ))
}

pub fn preview_account(
    catalog: &ProviderCatalog,
    input: &ProviderDraftInput,
    row: Option<&RouteCredential>,
) -> Result<ProviderPreview, AppError> {
    if row.map(|r| &r.id) != input.credential_id.as_ref() || row.is_some_and(|r| r.kind != "api") {
        return Err(invalid("仅能预览当前 API 账号。"));
    }
    let mut config = match row {
        Some(r) => serde_json::from_str(&r.config_json)?,
        None => json!({"base_url":input.base_url.trim()}),
    };
    let mut changes = Vec::new();
    if row.is_none_or(|r| r.provider != input.provider) {
        changes.push(
            json!({"id":"provider","before":row.map(|r| &r.provider),"after":input.provider}),
        );
        clear_binding(&mut config);
    }
    let mut conflicts = vec![];
    match apply_draft(&mut config, input, catalog, false) {
        Ok(diff) => changes.extend(diff),
        Err(err)
            if matches!(
                err.code(),
                "plugin.lane_bypassed" | "plugin.pipeline_invalid"
            ) =>
        {
            conflicts.push(err.to_string());
        }
        Err(err) => return Err(err),
    }
    Ok(ProviderPreview {
        revision: catalog.revision.clone(),
        base_revision: base_revision(input, row)?,
        template_version: input.template_version,
        changes,
        conflicts,
    })
}

pub fn apply_reviewed(
    config: &mut Value,
    provider: &str,
    row: Option<&RouteCredential>,
    draft: &ProviderDraft,
    catalog: &ProviderCatalog,
) -> Result<(), AppError> {
    let input = &draft.input;
    if draft.revision != catalog.revision
        || input.credential_id.as_ref() != row.map(|r| &r.id)
        || row.is_some_and(|r| r.kind != "api")
        || input.provider != provider
        || config["base_url"].as_str().map(str::trim) != Some(input.base_url.trim())
        || draft.base_revision != base_revision(input, row)?
    {
        return Err(stale());
    }
    // Commit only after every requested feature passed validation. A failed
    // late target must not even partially mutate an in-memory editor draft.
    let mut next = config.clone();
    let staged = draft.pipeline_materialized;
    if staged {
        let Some(original) = row else {
            return Err(stale());
        };
        // Recheck the reviewed choices against the original account. The
        // editable pipeline itself may have been changed again after review.
        if !preview_account(catalog, input, Some(original))?
            .conflicts
            .is_empty()
            || next.get("pipeline").is_none()
        {
            return Err(stale());
        }
        validate_pipeline(&editable_pipeline(&next)?)?;
    }
    apply_draft(&mut next, input, catalog, staged)?;
    if next.get("pipeline") != config.get("pipeline") {
        validate_pipeline(&editable_pipeline(&next)?)?;
    }
    *config = next;
    Ok(())
}

/// Batch UX submits a sequence of single-account reviews. Never expand a
/// hostname to a new set of credentials or accept a replacement account blob.
pub async fn apply_to_account(
    pool: &sqlx::SqlitePool,
    catalog: &ProviderCatalog,
    draft: &ProviderDraft,
) -> Result<String, AppError> {
    use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
    // Batch apply only materializes identity and version. Feature changes
    // require the account editor, including its separate secret fields.
    if draft.pipeline_materialized || !draft.input.changes.is_empty() {
        return Err(stale());
    }
    let id = draft.input.credential_id.as_deref().ok_or_else(stale)?;
    let row = RouteCredentialRepository::get(pool, id).await?;
    let mut config: Value = serde_json::from_str(&row.config_json)?;
    let provider = &draft.input.provider;
    if provider != &row.provider {
        clear_binding(&mut config);
    }
    apply_reviewed(&mut config, provider, Some(&row), draft, catalog)?;
    RouteCredentialRepository::save_reviewed_config(pool, &row, provider, &config.to_string())
        .await?;
    Ok(row.id)
}

fn apply_draft(
    config: &mut Value,
    input: &ProviderDraftInput,
    catalog: &ProviderCatalog,
    staged: bool,
) -> Result<Vec<Value>, AppError> {
    let provider = catalog
        .providers
        .iter()
        .find(|p| p.available && p.id == input.provider && p.kind == "api")
        .ok_or_else(stale)?;
    if input.template_version != provider.template_version {
        return Err(stale());
    }
    if input.selection != "manual"
        && !(input.selection == "auto"
            && match_provider(catalog, &input.base_url, None)
                .selected
                .as_deref()
                == Some(&provider.id))
    {
        return Err(invalid("供应商选择与接口域名不一致。"));
    }
    let object = config
        .as_object_mut()
        .ok_or_else(|| invalid("账号配置必须为对象。"))?;
    let mut options = object
        .remove("provider_options")
        .unwrap_or_else(|| json!({"version":1}));
    if options["version"] != 1
        || ["features", "disabled_drafts"]
            .iter()
            .any(|k| options.get(k).is_some_and(|v| !v.is_object()))
    {
        return Err(invalid("当前账号的供应商选项版本不受支持。"));
    }
    options["selection"] = json!(input.selection);
    options["template_version"] = json!(provider.template_version);
    let opts = options.as_object_mut().expect("version checked");
    opts.entry("features").or_insert_with(|| json!({}));
    opts.entry("disabled_drafts").or_insert_with(|| json!({}));
    let mut ids = BTreeSet::new();
    let mut diff = Vec::new();
    let mut pipeline: Option<PipelineConfig> = None;
    for change in &input.changes {
        let feature = provider
            .features
            .iter()
            .find(|f| f.id == change.id)
            .ok_or_else(|| invalid("供应商未声明此功能。"))?;
        if !ids.insert(&change.id) {
            return Err(invalid("重复的功能修改。"));
        }
        match feature.kind.as_str() {
            "balance" => {
                let driver = |cfg: &Value| match super::balance_driver::resolve_balance(
                    cfg,
                    &provider.id,
                    catalog,
                ) {
                    Ok(super::balance_driver::BalanceSelection::Off) => "none".to_owned(),
                    Ok(super::balance_driver::BalanceSelection::Builtin(c)) => {
                        c.provider.as_str().into()
                    }
                    Ok(super::balance_driver::BalanceSelection::Plugin { driver_id, .. }) => {
                        driver_id
                    }
                    _ => "unavailable".into(),
                };
                let previous = config.get(BALANCE).cloned();
                let before = driver(config);
                apply_balance(config, &mut options, feature, change)?;
                if config.get(BALANCE) != previous.as_ref() {
                    diff.push(json!({"id":change.id,"before":before,"after":driver(config)}));
                }
            }
            "pipeline" => {
                if change.driver.is_some() || change.settings.is_some() {
                    return Err(invalid("处理功能不接受余额参数。"));
                }
                if staged {
                    continue;
                }
                if pipeline.is_none() {
                    pipeline = Some(editable_pipeline(config)?);
                }
                let chain = pipeline.as_mut().expect("pipeline initialized");
                let before = apply_pipeline_feature(chain, provider, feature, change.enabled)?;
                let after = if change.enabled { "on" } else { "off" };
                if before != after {
                    diff.push(json!({"id":change.id,"before":before,"after":after}));
                }
            }
            "models" | "usage" | "action" if feature.handler.is_some() => {
                if change.driver.is_some() || change.settings.is_some() {
                    return Err(invalid("该功能只允许单独启用或关闭。"));
                }
                let feature = &options["features"][&change.id];
                if !feature.is_null() && !feature.is_object() {
                    return Err(invalid("当前功能的配置格式不受支持。"));
                }
                let previous = feature["enabled"] == true;
                if previous != change.enabled {
                    options["features"][&change.id]["enabled"] = json!(change.enabled);
                    diff.push(json!({"id":change.id,"before":if previous {"on"} else {"off"},"after":if change.enabled {"on"} else {"off"}}));
                }
            }
            _ => return Err(invalid("不支持的账号功能。")),
        }
    }
    if let Some(pipeline) = pipeline {
        config["pipeline"] = serde_json::to_value(pipeline)?;
        config
            .as_object_mut()
            .expect("checked object")
            .remove("headers");
    }
    config["provider_options"] = options;
    Ok(diff)
}

fn apply_pipeline_feature(
    pipeline: &mut PipelineConfig,
    provider: &RegisteredProvider,
    feature: &ProviderFeature,
    enabled: bool,
) -> Result<&'static str, AppError> {
    let mut active = 0;
    for target in &feature.targets {
        // Only read validated descriptor data here. Preview must not run JS.
        let d = provider
            .middleware
            .as_ref()
            .filter(|d| d.id == target.plugin_id)
            .cloned()
            .or_else(|| crate::services::builtin_plugins::get(&target.plugin_id))
            .ok_or_else(stale)?;
        let lane = match target.lane {
            FeatureLane::Request => &mut pipeline.request,
            FeatureLane::Response => &mut pipeline.response,
            FeatureLane::Recovery => pipeline.recovery.as_mut().ok_or_else(stale)?,
        };
        active += usize::from(lane.chain.iter().any(|p| p.id == d.id && p.enabled));
        toggle_instance(lane, &d, enabled)?;
    }
    Ok(if active == 0 {
        "off"
    } else if active == feature.targets.len() {
        "on"
    } else {
        "mixed"
    })
}

fn apply_balance(
    config: &mut Value,
    options: &mut Value,
    feature: &ProviderFeature,
    change: &FeatureChange,
) -> Result<(), AppError> {
    let saved = &mut options["disabled_drafts"];
    let before = config.get(BALANCE).cloned();
    if !change.enabled {
        if change.settings.is_some() || change.driver.as_deref().is_some_and(|s| s != "none") {
            return Err(invalid("停用查询时无需传入驱动配置。"));
        }
        if let Some(old) = config.as_object_mut().unwrap().remove(BALANCE) {
            saved[&change.id] = old;
        }
    } else {
        let driver = change
            .driver
            .as_ref()
            .filter(|id| feature.drivers.contains(id))
            .ok_or_else(|| invalid("未选择供应商支持的余额驱动。"))?;
        let is_builtin = RelayBalanceProvider::parse(driver).is_some();
        let next = if is_builtin {
            let settings = change
                .settings
                .as_ref()
                .or_else(|| {
                    (config[BALANCE]["provider"] == driver.as_str()).then_some(&config[BALANCE])
                })
                .or_else(|| {
                    (saved[&change.id]["provider"] == driver.as_str()).then_some(&saved[&change.id])
                })
                .cloned()
                .unwrap_or_else(|| json!({"provider": driver}));
            let configured = settings
                .get("provider")
                .and_then(Value::as_str)
                .is_some_and(|value| {
                    RelayBalanceProvider::parse(value).is_some_and(|p| p.as_str() == driver)
                });
            if !configured {
                return Err(invalid("余额驱动与设置不一致。"));
            }
            RelayBalanceConfig::from_config_value(&json!({"relay_balance": settings.clone()}))
                .map_err(|e| invalid(&e))?
                .ok_or_else(|| invalid("余额驱动配置无效。"))?;
            settings
        } else {
            let prior = [&config[BALANCE], &saved[&change.id]]
                .into_iter()
                .find(|v| v["driver_id"] == driver.as_str())
                .and_then(|v| v.get("settings"));
            let settings = super::balance_driver::public_settings(
                feature,
                change.settings.as_ref().or(prior),
            )?;
            json!({"driver_id": driver, "settings": settings})
        };
        config[BALANCE] = next;
        saved.as_object_mut().unwrap().remove(&change.id);
    }
    if config.get(BALANCE) != before.as_ref() {
        config.as_object_mut().unwrap().remove(SNAPSHOT);
    }
    Ok(())
}

fn clear_binding(config: &mut Value) {
    if let Some(obj) = config.as_object_mut() {
        obj.remove("provider_options");
        obj.remove(SNAPSHOT);
        if obj
            .get(BALANCE)
            .is_some_and(|v| v.get("driver_id").is_some())
        {
            obj.remove(BALANCE);
        }
    }
}

/// The ordinary editor may preserve provider metadata, never manufacture
/// grants or replace the server's options by writing raw JSON.
pub fn prepare_update(
    input: &mut crate::models::route_credential::UpdateRouteCredentialInput,
    current: &RouteCredential,
    draft: Option<&ProviderDraft>,
    catalog: &ProviderCatalog,
) -> Result<(), AppError> {
    let provider = input.provider.as_deref().unwrap_or(&current.provider);
    // A replayed review will often carry the old options as well. Report
    // staleness before checking the raw editor's immutable fields.
    if let Some(review) = draft {
        if review.revision != catalog.revision
            || review.base_revision != base_revision(&review.input, Some(current))?
        {
            return Err(stale());
        }
    }
    let previous = serde_json::from_str::<Value>(&current.config_json).unwrap_or(Value::Null);
    let Ok(mut config) = serde_json::from_str::<Value>(&input.config_json) else {
        if draft.is_some() || previous.get("provider_options").is_some() {
            return Err(invalid("账号配置不是有效的 JSON。"));
        }
        return Ok(());
    };
    if config.get("provider_options") != previous.get("provider_options") {
        return Err(invalid("供应商选项只能经预览后修改。"));
    }
    let submitted_snapshot = config.get(SNAPSHOT).cloned();
    // Only a checked query may publish readings. An editor may have opened
    // before a newer reading or may even submit another account's snapshot.
    // Restore the server's copy first; binding and driver changes below clear it.
    if current.kind == "api" {
        if let Some(object) = config.as_object_mut() {
            match previous.get(SNAPSHOT) {
                Some(snapshot) => {
                    object.insert(SNAPSHOT.into(), snapshot.clone());
                }
                None => {
                    object.remove(SNAPSHOT);
                }
            }
        }
    }
    if provider != current.provider {
        clear_binding(&mut config);
    }
    // A review of an unrelated feature must never legitimize raw driver JSON.
    let reviewed_balance = draft.is_some_and(|d| {
        d.input
            .changes
            .iter()
            .any(|c| c.enabled && c.driver.as_deref() == Some(&format!("{provider}:{}", c.id)))
    });
    if let Some(draft) = draft {
        if reviewed_balance {
            // Restore only from the persisted account, never from the submitted blob.
            config[BALANCE] = if provider == current.provider {
                previous[BALANCE].clone()
            } else {
                Value::Null
            };
        }
        apply_reviewed(&mut config, provider, Some(current), draft, catalog)?;
    }
    if current.kind == "api" {
        super::balance_driver::prepare_edit(
            &previous,
            &mut config,
            &current.secret_payload_json,
            &mut input.secret_payload_json,
            provider,
            catalog,
            reviewed_balance,
        )?;
    }
    if config.get("provider_options") != previous.get("provider_options")
        || draft.is_some()
        || current.provider != provider
        || config.get(SNAPSHOT) != submitted_snapshot.as_ref()
    {
        input.config_json = config.to_string();
    }
    Ok(())
}

pub fn copy_config(raw: &str, cross_protocol: bool) -> String {
    let Ok(mut config) = serde_json::from_str::<Value>(raw) else {
        return raw.into();
    };
    let Some(obj) = config.as_object_mut() else {
        return raw.into();
    };
    let mut changed = obj.remove(SNAPSHOT).is_some();
    if let Some(opts) = obj
        .get_mut("provider_options")
        .and_then(Value::as_object_mut)
    {
        for key in ["grants", "tasks", "runtime", "cache", "permissions"] {
            opts.remove(key);
        }
        changed = true;
    }
    if obj
        .get(BALANCE)
        .is_some_and(|v| v.get("driver_id").is_some())
    {
        obj.remove(BALANCE);
        changed = true;
    }
    if cross_protocol && obj.remove("pipeline").is_some() {
        changed = true;
    }
    if changed {
        config.to_string()
    } else {
        raw.into()
    }
}

/// Closed allowlist on *both* sides. Unknown options remain local. No query,
/// script, side effect, endpoint, grant, or runtime state travels with the ID.
pub fn portable_options(raw: &Value) -> Option<Value> {
    if raw.get("version")? != 1 {
        return None;
    }
    let template = raw
        .get("template_version")?
        .as_u64()
        .filter(|n| (1..=u32::MAX as u64).contains(n))?;
    let selection = raw
        .get("selection")?
        .as_str()
        .filter(|s| matches!(*s, "manual" | "auto"))?;
    Some(json!({"version":1,"template_version":template,"selection":selection}))
}

use super::plugin_service::PluginService;
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::paths::AppPaths;
use sqlx::SqlitePool;

pub async fn account_catalog(
    paths: &AppPaths,
    pool: &SqlitePool,
) -> Result<ProviderCatalog, AppError> {
    let mut catalog = PluginService::provider_catalog(paths).await?;
    catalog.stored_ids = RouteCredentialRepository::stored_api_provider_ids(pool).await?;
    Ok(catalog)
}

pub async fn preview(
    paths: &AppPaths,
    pool: &SqlitePool,
    input: &ProviderDraftInput,
) -> Result<ProviderPreview, AppError> {
    let catalog = PluginService::provider_catalog(paths).await?;
    let current = match &input.credential_id {
        Some(id) => Some(RouteCredentialRepository::get(pool, id).await?),
        None => None,
    };
    preview_account(&catalog, input, current.as_ref())
}

pub async fn apply(
    paths: &AppPaths,
    pool: &SqlitePool,
    draft: &ProviderDraft,
) -> Result<String, AppError> {
    let _guard = super::plugin_actions::LIFECYCLE.read().await;
    let catalog = PluginService::catalog_under_lock(paths).await?;
    apply_to_account(pool, &catalog, draft).await
}

#[cfg(test)]
mod integration_tests;
