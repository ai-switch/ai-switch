use crate::error::AppError;
use crate::models::platform::PlatformId;
use crate::saas::repository::{self, db_error, invalid};
use crate::services::route_model_capability::{
    advertised_model_ids_with_baseline, catalog_members, model_state_key,
    supports_requested_capability, supports_requested_model_with_mode_with_baseline,
    CatalogMemberInput, ModelMatchMode,
};
use crate::services::route_pool_baseline_models::resolve_stored_models;
use crate::services::route_pool_model_mode::PoolModelMode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::BTreeSet;

/// SaaS 能服务的平台：3 个文本平台 + 视频。
///
/// 这是 SaaS 侧平台白名单的单一来源（Rust 侧）。历史教训：它原来只是
/// `["codex","claude","gemini"]`，而各处 SQL 又各写一遍同样的字面量，
/// 于是视频渠道被**每一处各自**挡掉，直到集成测试才发现整条链路不可达
/// （见计划文档「遗留 0」）。
///
/// SaaS 能服务的平台 = 全部**池身份**。
///
/// 视频 / 音频不在这里：它们不是平台，而是账号的模态分类。所以 SaaS 侧也不需要
/// 为每个模态各建一组 —— 一个 `codex` 组就能同时卖文本、生图、视频与 TTS，
/// 各自的单价挂在 `saas_group_models` 的对应列上。
fn supported_platforms() -> Vec<&'static str> {
    PlatformId::ALL
        .iter()
        .map(|platform| platform.as_str())
        .collect()
}

async fn codex_baseline_models(
    connection: &mut SqliteConnection,
    platform: &str,
) -> Result<Option<Vec<String>>, AppError> {
    if !platform.eq_ignore_ascii_case("codex") {
        return Ok(None);
    }
    let raw: Option<String> =
        sqlx::query_scalar("SELECT models_json FROM route_pool_baseline_models WHERE platform = ?")
            .bind(platform)
            .fetch_optional(&mut *connection)
            .await
            .map_err(db_error)?;
    Ok(Some(resolve_stored_models(platform, raw.as_deref())))
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupModel {
    pub model: String,
    #[serde(default)]
    pub upstream_model: String,
    pub input_price_micros: i64,
    pub cache_price_micros: i64,
    pub output_price_micros: i64,
    #[serde(default)]
    pub image_price_micros: i64,
    #[serde(default)]
    pub video_price_micros: i64,
    /// 按秒计价（与 `video_price_micros` **相加**，见迁移 0008）
    #[serde(default)]
    pub video_price_per_second_micros: i64,
    /// 音频（TTS）按**千字符**计价（见迁移 0009）。
    ///
    /// 单位是千字符而不是单字符：$0.5/1M 字符 = 0.5 micros/字符，按字符存会
    /// 落到整数列存不下的区间。
    #[serde(default)]
    pub audio_price_micros_per_1k_chars: i64,
    /// STT / 翻译的**按次**平价（音频遗留 1）。与 TTS 的按千字符是两个独立列。
    #[serde(default)]
    pub audio_transcribe_price_micros: i64,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default = "active_sync_state")]
    pub sync_state: String,
    #[serde(default)]
    pub managed_by_pool: bool,
    #[serde(default)]
    pub last_seen_at: Option<i64>,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupInput {
    id: String,
    multiplier_micros: i64,
    max_output_tokens: i64,
    timeout_seconds: i64,
    max_concurrency: i64,
    #[serde(default = "enabled_by_default")]
    allow_subscription: bool,
    #[serde(default = "enabled_by_default")]
    allow_balance: bool,
    models: Vec<GroupModel>,
}

fn enabled_by_default() -> bool {
    true
}

fn active_sync_state() -> String {
    "active".to_string()
}

#[derive(Debug, Clone, FromRow)]
struct CoreGroup {
    id: String,
    name: String,
    platform: String,
    /// 组的智能体归属（G-P8 P4a）：组的 platform 已统一为 `codex`，
    /// 「这是面向哪个智能体生态的销售分组」由该列承载。
    agent: String,
    is_internal: bool,
    is_active: bool,
}

#[derive(Debug, Clone, FromRow)]
struct GroupSettings {
    multiplier_micros: i64,
    max_output_tokens: i64,
    timeout_seconds: i64,
    max_concurrency: i64,
    allow_subscription: bool,
    allow_balance: bool,
    version: i64,
}

#[derive(Debug, Clone, FromRow)]
struct ExistingModelState {
    model: String,
    sync_state: String,
    managed_by_pool: bool,
    last_seen_at: Option<i64>,
}

#[derive(FromRow)]
struct Account {
    id: String,
    platform: String,
    kind: String,
    display_name: String,
    config_json: String,
}

#[derive(Debug, Clone, FromRow)]
struct SyncMetadata {
    source_fingerprint: String,
    last_success_at: Option<i64>,
    last_error: Option<String>,
}

async fn sync_metadata(
    connection: &mut SqliteConnection,
    group_id: &str,
) -> Result<Option<SyncMetadata>, AppError> {
    sqlx::query_as(
        "SELECT source_fingerprint,last_success_at,last_error
         FROM saas_group_model_sync WHERE group_id=?",
    )
    .bind(group_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db_error)
}

/// 载入一个 SaaS 可管理的核心组。
///
/// **这是 SaaS 侧的第二个总闸，而且是关键的一个**：`groups.save`（唯一的
/// `saas_group_models` 写入路径）、`permitted_accounts_*`（决定预留能拿到哪些账号）、
/// `group_json` / `catalog`（后台能不能看到这个组）全都经过它。
/// 视频渠道必须在内，否则 `reserve_video` 一定拿不到账号（返回 `saas.empty_pool`）。
async fn core_group(
    connection: &mut SqliteConnection,
    group_id: &str,
) -> Result<Option<CoreGroup>, AppError> {
    sqlx::query_as(
        "SELECT id,name,platform,agent,is_internal,is_active
         FROM route_pool_groups
         WHERE id=? AND deleted_at IS NULL
           AND (platform IN ('codex','claude','gemini','video','audio'))",
    )
    .bind(group_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db_error)
}

async fn settings(
    connection: &mut SqliteConnection,
    group_id: &str,
) -> Result<Option<GroupSettings>, AppError> {
    sqlx::query_as(
        "SELECT multiplier_micros,max_output_tokens,timeout_seconds,max_concurrency,allow_subscription,allow_balance,version
         FROM saas_group_settings WHERE group_id=?",
    )
    .bind(group_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db_error)
}

async fn models(
    connection: &mut SqliteConnection,
    group_id: &str,
) -> Result<Vec<GroupModel>, AppError> {
    sqlx::query_as(
        "SELECT model,upstream_model,input_price_micros,cache_price_micros,output_price_micros,
                image_price_micros,video_price_micros,video_price_per_second_micros,audio_price_micros_per_1k_chars,
                audio_transcribe_price_micros,enabled,sync_state,managed_by_pool,last_seen_at,updated_at
         FROM saas_group_models WHERE group_id=? ORDER BY model",
    )
    .bind(group_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(db_error)
}

async fn eligible_accounts(
    connection: &mut SqliteConnection,
    group: &CoreGroup,
) -> Result<Vec<Account>, AppError> {
    sqlx::query_as(
        // 统一账号池（G-P8 P4a）：账号恒在唯一池，组内资格只看成员关系。
        "SELECT rc.id,rc.platform,rc.kind,rc.display_name,rc.config_json
         FROM route_credentials rc
         JOIN route_pool_members pm ON pm.route_credential_id=rc.id AND pm.platform=rc.platform
         WHERE pm.group_id=? AND rc.status='ok'
         ORDER BY rc.id",
    )
    .bind(&group.id)
    .fetch_all(&mut *connection)
    .await
    .map_err(db_error)
}

pub async fn permitted_accounts(
    pool: &SqlitePool,
    group_id: &str,
) -> Result<Vec<String>, AppError> {
    let mut connection = pool.acquire().await.map_err(db_error)?;
    permitted_accounts_connection(&mut *connection, group_id, None).await
}

pub async fn permitted_accounts_for_image_model(
    pool: &SqlitePool,
    group_id: &str,
    model: &str,
) -> Result<Vec<String>, AppError> {
    let mut connection = pool.acquire().await.map_err(db_error)?;
    permitted_accounts_for_capability_connection(&mut connection, group_id, model, "image.generate")
        .await
}

pub async fn permitted_accounts_for_model(
    pool: &SqlitePool,
    group_id: &str,
    model: &str,
) -> Result<Vec<String>, AppError> {
    let mut connection = pool.acquire().await.map_err(db_error)?;
    permitted_accounts_connection(&mut *connection, group_id, Some(model)).await
}

pub(crate) async fn permitted_accounts_connection(
    connection: &mut SqliteConnection,
    group_id: &str,
    model: Option<&str>,
) -> Result<Vec<String>, AppError> {
    let Some(group) = core_group(connection, group_id).await? else {
        return Ok(Vec::new());
    };
    if group.is_internal {
        return Ok(Vec::new());
    }
    let upstream_model = if let Some(model) = model {
        let allowed: Option<String> = sqlx::query_scalar(
            "SELECT upstream_model FROM saas_group_models
             WHERE group_id=? AND model=? AND sync_state='active' AND enabled=1",
        )
        .bind(group_id)
        .bind(model)
        .fetch_optional(&mut *connection)
        .await
        .map_err(db_error)?;
        if allowed.is_none() {
            return Ok(Vec::new());
        }
        allowed
    } else {
        None
    };

    let accounts = eligible_accounts(&mut *connection, &group).await?;
    let members = catalog_members(
        &accounts
            .iter()
            .map(|account| CatalogMemberInput {
                id: &account.id,
                display_name: &account.display_name,
                kind: &account.kind,
                provider: &account.platform,
                config_json: &account.config_json,
            })
            .collect::<Vec<_>>(),
    );
    let baseline_models = codex_baseline_models(connection, &group.platform).await?;
    let mut permitted = Vec::new();
    for (account, member) in accounts.iter().zip(members) {
        if let Some(model) = upstream_model.as_deref() {
            if !supports_requested_model_with_mode_with_baseline(
                &group.platform,
                &member.capability,
                Some(model),
                ModelMatchMode::ClientFacing,
                baseline_models.as_deref(),
            ) {
                continue;
            }
            let upstream =
                model_state_key(&group.platform, &member.capability, &account.kind, model);
            let state: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT status,cooldown_until FROM route_credential_models
                 WHERE route_credential_id=? AND model_key=?",
            )
            .bind(&account.id)
            .bind(upstream)
            .fetch_optional(&mut *connection)
            .await
            .map_err(db_error)?;
            if let Some((status, cooldown)) = state {
                if status == "paused"
                    || (status == "error"
                        && cooldown
                            .as_deref()
                            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                            .map(|value| value.timestamp() > repository::now())
                            .unwrap_or(true))
                {
                    continue;
                }
            }
        }
        permitted.push(account.id.clone());
    }
    Ok(permitted)
}

/// 与 [`permitted_accounts_for_model`] 相同，但额外要求命中的映射声明了 `capability`。
///
/// 存在的理由：`/v1/models` 的列表判定必须与提交时一致。视频提交走的是
/// `permitted_accounts_for_capability_connection(..., "video.generate")`，
/// 列表若只用 `permitted_accounts_for_model`（不校验能力），就会列出
/// 「看得见、提交必失败」的模型。
pub async fn permitted_accounts_for_capability(
    pool: &SqlitePool,
    group_id: &str,
    model: &str,
    capability: &str,
) -> Result<Vec<String>, AppError> {
    let mut connection = pool.acquire().await.map_err(db_error)?;
    permitted_accounts_for_capability_connection(&mut *connection, group_id, model, capability).await
}

pub(crate) async fn permitted_accounts_for_capability_connection(
    connection: &mut SqliteConnection,
    group_id: &str,
    model: &str,
    capability: &str,
) -> Result<Vec<String>, AppError> {
    let Some(group) = core_group(connection, group_id).await? else {
        return Ok(Vec::new());
    };
    if group.is_internal {
        return Ok(Vec::new());
    }
    let upstream_model: Option<String> = sqlx::query_scalar(
        "SELECT upstream_model FROM saas_group_models
         WHERE group_id=? AND model=? AND sync_state='active' AND enabled=1",
    )
    .bind(group_id)
    .bind(model)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db_error)?;
    let Some(upstream_model) = upstream_model else {
        return Ok(Vec::new());
    };
    let accounts = eligible_accounts(&mut *connection, &group).await?;
    let members = catalog_members(
        &accounts
            .iter()
            .map(|account| CatalogMemberInput {
                id: &account.id,
                display_name: &account.display_name,
                kind: &account.kind,
                provider: &account.platform,
                config_json: &account.config_json,
            })
            .collect::<Vec<_>>(),
    );
    Ok(accounts
        .iter()
        .zip(members)
        .filter(|(_, member)| {
            supports_requested_capability(
                &group.platform,
                &member.capability,
                Some(&upstream_model),
                capability,
            )
        })
        .map(|(account, _)| account.id.clone())
        .collect())
}

async fn group_json(connection: &mut SqliteConnection, group_id: &str) -> Result<Value, AppError> {
    let group = core_group(&mut *connection, group_id)
        .await?
        .ok_or_else(|| invalid("saas.group_not_found", "Core group is unavailable"))?;
    let group_settings = settings(&mut *connection, group_id).await?;
    let sync = sync_metadata(&mut *connection, group_id).await?;
    let group_models = models(&mut *connection, group_id).await?;
    let account_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM route_pool_members pm
         JOIN route_credentials rc ON rc.id=pm.route_credential_id
         WHERE pm.group_id=? AND rc.archived_at IS NULL",
    )
    .bind(group_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(db_error)?;
    let available_count = permitted_accounts_connection(&mut *connection, group_id, None)
        .await?
        .len() as i64;
    let configured = group_settings.is_some() && !group_models.is_empty();
    let mut model_values = Vec::new();
    for model in &group_models {
        let count = permitted_accounts_connection(&mut *connection, group_id, Some(&model.model))
            .await?
            .len();
        let mut value = serde_json::to_value(model)
            .map_err(|_| invalid("saas.serialization", "Could not read model configuration"))?;
        value["availableAccountCount"] = json!(count);
        model_values.push(value);
    }

    let defaults = GroupSettings {
        multiplier_micros: 1_000_000,
        max_output_tokens: 4096,
        timeout_seconds: 120,
        max_concurrency: 4,
        allow_subscription: true,
        allow_balance: true,
        version: 0,
    };
    let values = group_settings.unwrap_or(defaults);
    let (source_fingerprint, last_sync_at, last_sync_error) = sync
        .map(|value| {
            (
                Some(value.source_fingerprint),
                value.last_success_at.map(repository::timestamp),
                value.last_error,
            )
        })
        .unwrap_or((None, None, None));
    Ok(json!({
        "id": group.id,
        "name": group.name,
        "platform": group.platform,
        "isInternal": group.is_internal,
        "isActive": group.is_active,
        "accountCount": account_count,
        "availableAccountCount": available_count,
        "configured": configured,
        "multiplierMicros": values.multiplier_micros,
        "maxOutputTokens": values.max_output_tokens,
        "timeoutSeconds": values.timeout_seconds,
        "maxConcurrency": values.max_concurrency,
        "allowSubscription": values.allow_subscription,
        "allowBalance": values.allow_balance,
        "version": values.version,
        "sourceFingerprint": source_fingerprint,
        "lastSyncAt": last_sync_at,
        "lastSyncError": last_sync_error,
        "models": model_values,
    }))
}

pub async fn list(pool: &SqlitePool, payload: Value, user_only: bool) -> Result<Value, AppError> {
    let (limit, offset) = repository::page(&payload)?;
    let platform = payload.get("platform").and_then(Value::as_str);
    if let Some(platform) = platform {
        if !supported_platforms().contains(&platform) {
            return Err(invalid("saas.validation", "Unsupported platform"));
        }
    }

    let mut connection = pool.acquire().await.map_err(db_error)?;
    let rows: Vec<CoreGroup> = if let Some(platform) = platform {
        sqlx::query_as(
            "SELECT id,name,platform,agent,is_internal,is_active
             FROM route_pool_groups
             WHERE platform=? AND deleted_at IS NULL
             ORDER BY sort_order,created_at,id",
        )
        .bind(platform)
        .fetch_all(&mut *connection)
        .await
        .map_err(db_error)?
    } else {
        sqlx::query_as(
            "SELECT id,name,platform,agent,is_internal,is_active
             FROM route_pool_groups
             WHERE (platform IN ('codex','claude','gemini','video','audio'))
               AND deleted_at IS NULL
             ORDER BY platform,sort_order,created_at,id",
        )
        .fetch_all(&mut *connection)
        .await
        .map_err(db_error)?
    };

    let mut items = Vec::new();
    for row in rows {
        crate::saas::domain::model_sync::reconcile_group_connection(&mut *connection, &row.id)
            .await?;
        let mut value = group_json(&mut *connection, &row.id).await?;
        if user_only {
            if let Some(models) = value.get_mut("models").and_then(Value::as_array_mut) {
                models.retain(|model| {
                    model.get("syncState").and_then(Value::as_str) == Some("active")
                        && model.get("enabled").and_then(Value::as_bool) == Some(true)
                });
            }
        }
        if value["isInternal"].as_bool() == Some(false)
            && value["configured"].as_bool() == Some(true)
        {
            items.push(value);
        }
    }
    let total = items.len() as i64;
    let page_items = items
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .collect::<Vec<_>>();
    Ok(json!({"items":page_items,"total":total}))
}

pub async fn available(pool: &SqlitePool, payload: Value) -> Result<Value, AppError> {
    let (limit, offset) = repository::page(&payload)?;
    let mut connection = pool.acquire().await.map_err(db_error)?;
    let rows: Vec<CoreGroup> = sqlx::query_as(
        "SELECT groups.id,groups.name,groups.platform,groups.agent,groups.is_internal,groups.is_active
         FROM route_pool_groups groups
         WHERE (groups.platform IN ('codex','claude','gemini','video','audio'))
           AND groups.deleted_at IS NULL
           AND groups.is_internal=0
           AND NOT EXISTS (SELECT 1 FROM saas_group_models models WHERE models.group_id=groups.id)
         ORDER BY groups.platform,groups.sort_order,groups.created_at,groups.id",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(db_error)?;
    let total = rows.len() as i64;
    let mut items = Vec::new();
    for row in rows.into_iter().skip(offset as usize).take(limit as usize) {
        items.push(group_json(&mut *connection, &row.id).await?);
    }
    Ok(json!({"items":items,"total":total}))
}

pub async fn catalog(pool: &SqlitePool, payload: Value) -> Result<Value, AppError> {
    let group_id = repository::text(&payload, "groupId")?;
    let mut connection = pool.acquire().await.map_err(db_error)?;
    crate::saas::domain::model_sync::reconcile_group_connection(&mut *connection, group_id).await?;
    let group = core_group(&mut *connection, group_id)
        .await?
        .ok_or_else(|| invalid("saas.group_not_found", "Core group is unavailable"))?;
    let accounts = eligible_accounts(&mut *connection, &group).await?;
    let members = catalog_members(
        &accounts
            .iter()
            .map(|account| CatalogMemberInput {
                id: &account.id,
                display_name: &account.display_name,
                kind: &account.kind,
                provider: &account.platform,
                config_json: &account.config_json,
            })
            .collect::<Vec<_>>(),
    );
    let baseline_models = codex_baseline_models(&mut *connection, &group.platform).await?;
    let models = advertised_model_ids_with_baseline(
        &group.platform,
        &members,
        PoolModelMode::Aggregate,
        baseline_models.as_deref(),
    );
    Ok(json!({
        "platforms": supported_platforms(),
        "platform": group.platform,
        "groupId": group.id,
        "name": group.name,
        "models": models,
        "availableAccountCount": accounts.len(),
        "accounts": accounts.iter().map(|account| json!({
            "id": account.id,
            "platform": account.platform,
        })).collect::<Vec<_>>(),
    }))
}

/// Remove one historical price row from a Claude group.
///
/// Only `stale` rows may be deleted: an `active` or `pending_pricing` row is
/// still part of the live catalog, and deleting it would silently drop a model
/// users may already be billed against. The compute pool is never touched —
/// this clears the SaaS price record only.
pub async fn delete_model(pool: &SqlitePool, payload: Value) -> Result<Value, AppError> {
    let group_id = repository::text(&payload, "groupId")?;
    let model = repository::text(&payload, "model")?;
    let mut transaction = repository::begin(pool).await?;
    let group = core_group(&mut *transaction, group_id)
        .await?
        .ok_or_else(|| invalid("saas.group_not_found", "Core group is unavailable"))?;
    if group.agent != "claude" {
        return Err(invalid(
            "saas.validation",
            "Only Claude groups manage models from the pool",
        ));
    }
    let state: Option<String> =
        sqlx::query_scalar("SELECT sync_state FROM saas_group_models WHERE group_id=? AND model=?")
            .bind(group_id)
            .bind(model)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(db_error)?;
    match state.as_deref() {
        None => return Err(invalid("saas.validation", "Model row was not found")),
        Some("stale") => {}
        Some(_) => {
            return Err(invalid(
                "saas.validation",
                "Only stale models may be deleted; disable or keep it instead",
            ))
        }
    }
    sqlx::query("DELETE FROM saas_group_models WHERE group_id=? AND model=?")
        .bind(group_id)
        .bind(model)
        .execute(&mut *transaction)
        .await
        .map_err(db_error)?;
    repository::audit(
        &mut *transaction,
        "groups.model.delete",
        Some(group_id),
        json!({"model": model}),
    )
    .await?;
    let result = group_json(&mut *transaction, group_id).await?;
    transaction.commit().await.map_err(db_error)?;
    Ok(result)
}

pub async fn save(pool: &SqlitePool, payload: Value) -> Result<Value, AppError> {
    let mut input: GroupInput = serde_json::from_value(payload)
        .map_err(|_| invalid("saas.validation", "Invalid group extension"))?;
    if input.id.trim().is_empty() {
        return Err(invalid("saas.validation", "id is required"));
    }
    let mut seen = BTreeSet::new();
    for model in &mut input.models {
        model.model = model.model.trim().to_string();
        model.upstream_model = model.upstream_model.trim().to_string();
        if model.upstream_model.is_empty() {
            model.upstream_model = model.model.clone();
        }
        if model.model.is_empty()
            || model.model.len() > 256
            || model.upstream_model.len() > 256
            || model.model.chars().any(char::is_control)
            || model.upstream_model.chars().any(char::is_control)
            || !seen.insert(model.model.clone())
            || [
                model.input_price_micros,
                model.cache_price_micros,
                model.output_price_micros,
                model.image_price_micros,
                model.video_price_micros,
                model.video_price_per_second_micros,
                model.audio_price_micros_per_1k_chars,
                model.audio_transcribe_price_micros,
            ]
            .iter()
            .any(|price| !(0..=repository::MAX_MONEY).contains(price))
        {
            return Err(invalid("saas.validation", "Invalid model configuration"));
        }
    }
    if input.models.len() > 1000
        || !(1..=1_000_000_000).contains(&input.multiplier_micros)
        || !(1..=1_000_000).contains(&input.max_output_tokens)
        || !(1..=600).contains(&input.timeout_seconds)
        || !(1..=1_000).contains(&input.max_concurrency)
    {
        return Err(invalid("saas.validation", "Invalid group extension"));
    }

    let identifier = input.id.trim().to_string();
    let mut transaction = repository::begin(pool).await?;
    let group = core_group(&mut *transaction, &identifier)
        .await?
        .ok_or_else(|| invalid("saas.group_not_found", "Core group is unavailable"))?;
    if group.agent == "claude"
        && input
            .models
            .iter()
            .any(|model| model.model != model.upstream_model)
    {
        return Err(invalid(
            "saas.validation",
            "Claude SaaS public model must equal its upstream model",
        ));
    }
    let version = settings(&mut *transaction, &identifier)
        .await?
        .map(|values| values.version + 1)
        .unwrap_or(1);
    let existing_models: Vec<ExistingModelState> = sqlx::query_as(
        "SELECT model,sync_state,managed_by_pool,last_seen_at
         FROM saas_group_models WHERE group_id=?",
    )
    .bind(&identifier)
    .fetch_all(&mut *transaction)
    .await
    .map_err(db_error)?;
    let now = repository::now();
    sqlx::query(
        "INSERT INTO saas_group_settings
           (group_id,multiplier_micros,max_output_tokens,timeout_seconds,max_concurrency,allow_subscription,allow_balance,version,created_at,updated_at)
         VALUES(?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(group_id) DO UPDATE SET
           multiplier_micros=excluded.multiplier_micros,
           max_output_tokens=excluded.max_output_tokens,
           timeout_seconds=excluded.timeout_seconds,
           max_concurrency=excluded.max_concurrency,
           allow_subscription=excluded.allow_subscription,
           allow_balance=excluded.allow_balance,
           version=excluded.version,
           updated_at=excluded.updated_at",
    )
    .bind(&identifier)
    .bind(input.multiplier_micros)
    .bind(input.max_output_tokens)
    .bind(input.timeout_seconds)
    .bind(input.max_concurrency)
    .bind(input.allow_subscription)
    .bind(input.allow_balance)
    .bind(version)
    .bind(now)
    .bind(now)
    .execute(&mut *transaction)
    .await
    .map_err(db_error)?;
    sqlx::query("DELETE FROM saas_group_models WHERE group_id=?")
        .bind(&identifier)
        .execute(&mut *transaction)
        .await
        .map_err(db_error)?;
    for model in input.models {
        let previous = existing_models.iter().find(|row| row.model == model.model);
        // A pending model becomes active only when the administrator explicitly
        // enables it; that is how an auto-discovered model is priced and opened
        // for billing. A stale model stays stale regardless of the payload: the
        // pool no longer advertises it, so enabling it would serve nothing.
        let sync_state = match previous.map(|row| row.sync_state.as_str()) {
            Some("pending_pricing") if model.enabled => "active",
            Some(state) => state,
            None => match model.sync_state.as_str() {
                "pending_pricing" | "stale" => model.sync_state.as_str(),
                _ => "active",
            },
        };
        let managed_by_pool = previous
            .map(|row| row.managed_by_pool)
            .unwrap_or(model.managed_by_pool);
        let last_seen_at = previous
            .and_then(|row| row.last_seen_at)
            .or(model.last_seen_at);
        let enabled = model.enabled && sync_state == "active";
        sqlx::query(
            "INSERT INTO saas_group_models
               (group_id,model,upstream_model,input_price_micros,cache_price_micros,
                output_price_micros,image_price_micros,video_price_micros,video_price_per_second_micros,
                audio_price_micros_per_1k_chars,audio_transcribe_price_micros,version,enabled,sync_state,
                managed_by_pool,last_seen_at,updated_at)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(&identifier)
        .bind(model.model)
        .bind(model.upstream_model)
        .bind(model.input_price_micros)
        .bind(model.cache_price_micros)
        .bind(model.output_price_micros)
        .bind(model.image_price_micros)
        .bind(model.video_price_micros)
        .bind(model.video_price_per_second_micros)
        .bind(model.audio_price_micros_per_1k_chars)
        .bind(model.audio_transcribe_price_micros)
        .bind(version)
        .bind(enabled)
        .bind(sync_state)
        .bind(managed_by_pool)
        .bind(last_seen_at)
        .bind(now)
        .execute(&mut *transaction)
        .await
        .map_err(db_error)?;
    }
    repository::audit(
        &mut *transaction,
        "groups.save",
        Some(&identifier),
        json!({"version":version,"platform":group.platform}),
    )
    .await?;
    let result = group_json(&mut *transaction, &identifier).await?;
    transaction.commit().await.map_err(db_error)?;
    Ok(result)
}
