use crate::database::repositories::route_credential_model_repository::RouteCredentialModelRepository;
use crate::error::AppError;
use crate::models::route_credential::{
    RecoveryCandidate, ReorderRouteCredentialInput, RouteCredential, RouteCredentialFailurePolicy,
    RouteCredentialFilterOption, RouteCredentialPage, RouteCredentialPageRequest,
    RouteCredentialPoolScope, RouteProxyAccountBalance, RouteProxyAccountSummary, UpdateRouteCredentialInput,
    DEFAULT_ROUTE_CREDENTIAL_ERROR_STATUS_ENABLED, DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY,
    DEFAULT_ROUTE_CREDENTIAL_PRIORITY,
};
use crate::models::route_credential_model::FailureScope;
use crate::models::route_credential_transfer::RouteCredentialSelectionContext;
use crate::models::route_relay_balance::read_balance_snapshot;
use chrono::Utc;
use serde_json::Value;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryState {
    pub failure_count: i64,
    pub next_retry_at: Option<String>,
    pub cooldown_until: Option<String>,
}

/// Where an account came from when it was imported out of another desktop client.
///
/// `client` names the tool (`cc-switch`), `source_id` is that tool's own record
/// id. The pair is unique, which is what makes a repeated import overwrite the
/// same row instead of adding a near-copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalSourceRef<'a> {
    pub client: &'a str,
    pub source_id: &'a str,
}

/// Minimal projection of an already-imported account, enough to tell the user
/// which local row a re-import would overwrite and to check it is a row this
/// platform's API tab is allowed to touch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSourceMatch {
    pub id: String,
    pub platform: String,
    pub kind: String,
    pub display_name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct RouteProxyAccountSummaryRow {
    id: String,
    platform: String,
    display_name: String,
    route_priority: i64,
    kind: String,
    status: String,
    max_concurrency: i64,
    active_request_count: i64,
    config_json: String,
}

fn relay_balance_from_config(config_json: &str) -> Option<RouteProxyAccountBalance> {
    let config: Value = serde_json::from_str(config_json).ok()?;
    let reading = read_balance_snapshot(&config)?;
    let remaining = reading.remaining();
    let unlimited = reading.unlimited();
    let unit = match reading.unit().trim() { "" => "USD", u => u }.to_owned();
    if !unlimited && remaining.is_none_or(|value| !value.is_finite()) {
        return None;
    }
    Some(RouteProxyAccountBalance { remaining, unit, unlimited, account_level: reading.account_level() })
}

pub struct RouteCredentialRepository;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct QuotaColumns {
    subscription_type: Option<String>,
    primary_remain: Option<i64>,
    weekly_remain: Option<i64>,
    reset_primary: Option<String>,
    reset_weekly: Option<String>,
    // Legacy single-window columns kept in sync for older readers.
    quota_remaining: Option<i64>,
    quota_limit: Option<i64>,
    quota_used: Option<i64>,
    quota_updated_at: Option<String>,
}

const PAGE_SELECT: &str = "SELECT
    rc.id, rc.platform, rc.kind, rc.provider, rc.display_name, rc.email, rc.status, rc.sort_order,
    rc.route_priority, rc.max_concurrency,
    rc.batch_id, b.name AS batch_name, rc.secret_payload_json, rc.config_json, rc.preview_json,
    rc.subscription_type, rc.primary_remain, rc.weekly_remain, rc.reset_primary, rc.reset_weekly,
    rc.transient_failure_count, rc.next_retry_at, rc.cooldown_until, rc.last_failure_kind,
    rc.last_failure_message,
    rc.last_failure_response_json,
    COUNT(ue.id) AS request_count,
    COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS success_count,
    COUNT(ue.id) - COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS failure_count,
    CASE WHEN COUNT(ue.id) = 0 THEN NULL
         ELSE CAST(COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS REAL) * 100.0 / COUNT(ue.id)
    END AS success_rate,
    -- Same latency columns as `list_by_platform`; see the comment there for why they
    -- are subqueries. A reorder answers with a page, so leaving them out here would
    -- blank the latency tags out until the next refetch.
    (SELECT duration_ms
       FROM usage_events
      WHERE route_credential_id = rc.id
        AND source_label IN ('route_proxy', 'route_pool_model_test')
        AND metric_type = 'request'
        AND duration_ms IS NOT NULL
      ORDER BY created_at DESC
      LIMIT 1
    ) AS last_duration_ms,
    (SELECT AVG(CAST(duration_ms AS REAL))
       FROM (SELECT duration_ms
               FROM usage_events
              WHERE route_credential_id = rc.id
                AND source_label IN ('route_proxy', 'route_pool_model_test')
                AND metric_type = 'request'
                AND success = 1
                AND duration_ms IS NOT NULL
              ORDER BY created_at DESC
              LIMIT 10)
    ) AS avg_recent_duration_ms,
    (SELECT CASE WHEN SUM(duration_ms) > 0
                 THEN CAST(SUM(output_tokens) AS REAL) * 1000000.0 / SUM(duration_ms)
                 ELSE NULL END
       FROM (SELECT output_tokens, duration_ms
               FROM usage_events
              WHERE route_credential_id = rc.id
                AND source_label IN ('route_proxy', 'route_pool_model_test')
                AND metric_type = 'request'
                AND success = 1
                AND duration_ms IS NOT NULL
                AND output_tokens IS NOT NULL
              ORDER BY created_at DESC
              LIMIT 10)
    ) AS recent_tps_milli,
    rc.quota_remaining, rc.quota_limit, rc.quota_used, rc.quota_updated_at, rc.archived_at,
    rc.created_at, rc.updated_at
 FROM route_credentials rc
 LEFT JOIN batches b ON b.id = rc.batch_id
 LEFT JOIN usage_events ue
   ON ue.route_credential_id = rc.id
  AND ue.source_label IN ('route_proxy', 'route_pool_model_test')
  AND ue.metric_type = 'request'";

const SINGLE_SELECT: &str = "SELECT
    rc.id, rc.platform, rc.kind, rc.provider, rc.display_name, rc.email, rc.status, rc.sort_order,
    rc.route_priority, rc.max_concurrency,
    rc.batch_id, b.name AS batch_name, rc.secret_payload_json, rc.config_json, rc.preview_json,
    rc.subscription_type, rc.primary_remain, rc.weekly_remain, rc.reset_primary, rc.reset_weekly,
    rc.transient_failure_count, rc.next_retry_at, rc.cooldown_until, rc.last_failure_kind,
    rc.last_failure_message, rc.last_failure_response_json,
    (SELECT CASE WHEN SUM(duration_ms) > 0
                 THEN CAST(SUM(output_tokens) AS REAL) * 1000000.0 / SUM(duration_ms)
                 ELSE NULL END
       FROM (SELECT output_tokens, duration_ms
               FROM usage_events
              WHERE route_credential_id = rc.id
                AND source_label IN ('route_proxy', 'route_pool_model_test')
                AND metric_type = 'request'
                AND success = 1
                AND duration_ms IS NOT NULL
                AND output_tokens IS NOT NULL
              ORDER BY created_at DESC
              LIMIT 10)
    ) AS recent_tps_milli,
    rc.quota_remaining, rc.quota_limit, rc.quota_used, rc.quota_updated_at, rc.archived_at,
    rc.created_at, rc.updated_at
 FROM route_credentials rc
 LEFT JOIN batches b ON b.id = rc.batch_id
 WHERE rc.id = ?";

fn push_filter_predicate(builder: &mut QueryBuilder<Sqlite>, filters: &[String]) {
    let filters: Vec<&String> = filters
        .iter()
        .filter(|filter| !filter.trim().is_empty())
        .collect();
    if filters.is_empty() {
        return;
    }
    builder.push(" AND (");
    for (index, filter) in filters.iter().enumerate() {
        if index > 0 {
            builder.push(" OR ");
        }
        if filter.as_str() == "__single__" {
            builder.push("rc.batch_id IS NULL");
        } else {
            builder.push("rc.batch_id = ").push_bind(filter.to_string());
        }
    }
    builder.push(")");
}

/// 只保留「声明了该能力」的账号（`config_json.model_mappings[*].capabilities` 含它）。
///
/// codex 页的模态分段器靠它把生图账号从池里筛出来。写的是 SQL 而不是前端过滤，
/// 因为分页（`total` / `page_count` / 翻页边界）全在 SQL 里算 —— 前端过滤会让
/// 总数与页数失真，翻页也会漏。
///
/// 认不出的 `config_json` 不算错：`json_extract` 拿不到 `model_mappings` 就返回
/// NULL，`json_each(NULL)` 是空集，于是那个账号只是**不被选中**，而不是让整个查询
/// 报错。这与 `imageCapableModels`（前端同义函数）的「脏配置跳过」一致。
fn push_capability_predicate(builder: &mut QueryBuilder<Sqlite>, capability: Option<&str>) {
    let Some(capability) = capability.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };
    builder.push(
        " AND rc.kind = 'api' AND EXISTS (SELECT 1 FROM json_each(json_extract(rc.config_json, '$.model_mappings')) mapping \
             WHERE EXISTS (SELECT 1 FROM json_each(json_extract(mapping.value, '$.capabilities')) declared \
               WHERE lower(declared.value) = ",
    );
    builder.push_bind(capability.to_ascii_lowercase());
    builder.push("))");
}

/// Search public account identity and supplier metadata, never credential secrets.
fn push_keyword_predicate(builder: &mut QueryBuilder<Sqlite>, keyword: Option<&str>) {
    let Some(keyword) = keyword.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };
    let needle = keyword.to_lowercase();
    builder.push(" AND (instr(lower(COALESCE(rc.display_name, '')), ");
    builder.push_bind(needle.clone());
    builder.push(" ) > 0 OR instr(lower(COALESCE(rc.email, '')), ");
    builder.push_bind(needle.clone());
    builder.push(" ) > 0 OR instr(lower(COALESCE(rc.provider, '')), ");
    builder.push_bind(needle.clone());
    builder.push(" ) > 0 OR EXISTS (SELECT 1 FROM batches search_batch WHERE search_batch.id = rc.batch_id AND instr(lower(search_batch.name), ");
    builder.push_bind(needle);
    builder.push(" ) > 0))");
}

fn push_source_predicate(builder: &mut QueryBuilder<Sqlite>, kind: Option<&str>, provider: Option<&str>) {
    if let Some(kind) = kind.map(str::trim).filter(|value| !value.is_empty()) {
        builder.push(" AND rc.kind = ").push_bind(kind.to_ascii_lowercase());
    }
    if let Some(provider) = provider.map(str::trim).filter(|value| !value.is_empty()) {
        builder.push(" AND rc.provider = ").push_bind(provider.to_ascii_lowercase());
    }
}

fn push_pool_scope_predicate(
    builder: &mut QueryBuilder<Sqlite>,
    scope: RouteCredentialPoolScope,
    group_id: Option<&str>,
    group_ids: &[String],
) {
    builder.push(" AND ");
    if !group_ids.is_empty() {
        // 只读多组合并视图：成员属于任一分组即命中。一条 EXISTS 同时喂给
        // 计数、条目与翻页边界，分页语义与单组查询一致。
        builder.push(
            "EXISTS (SELECT 1 FROM route_pool_members rpm WHERE rpm.route_credential_id = rc.id AND rpm.group_id IN (",
        );
        let mut separated = builder.separated(", ");
        for id in group_ids {
            separated.push_bind(id.clone());
        }
        separated.push_unseparated("))");
        return;
    }
    if let Some(group_id) = group_id {
        builder.push("EXISTS (SELECT 1 FROM route_pool_members rpm WHERE rpm.route_credential_id = rc.id AND rpm.group_id = ");
        builder.push_bind(group_id.to_string());
        builder.push(")");
        return;
    }
    match scope {
        RouteCredentialPoolScope::Archived => {
            builder.push("rc.archived_at IS NOT NULL");
        }
        RouteCredentialPoolScope::InPool | RouteCredentialPoolScope::OutOfPool => {
            builder.push("rc.archived_at IS NULL AND ");
            if matches!(scope, RouteCredentialPoolScope::OutOfPool) {
                builder.push("NOT ");
            }
            builder.push(
                "EXISTS (
                    SELECT 1 FROM route_pool_members rpm
                    WHERE rpm.platform = rc.platform
                      AND rpm.route_credential_id = rc.id
                      AND rpm.group_id IN (SELECT id FROM route_pool_groups WHERE is_active=1 AND deleted_at IS NULL)
                )",
            );
        }
    }
}

pub(crate) fn database_error(code: &'static str, message: &str, error: impl ToString) -> AppError {
    AppError::Database {
        code,
        message: message.to_string(),
        details: Some(error.to_string()),
        recoverable: true,
    }
}

fn reorder_validation_error(message: &str) -> AppError {
    AppError::Validation {
        code: "validation.route_credential_reorder",
        message: message.to_string(),
        details: None,
        recoverable: true,
    }
}

async fn boundary_id(
    pool: &SqlitePool,
    request: &RouteCredentialPageRequest,
    offset: i64,
) -> Result<Option<String>, AppError> {
    let mut query =
        QueryBuilder::<Sqlite>::new("SELECT rc.id FROM route_credentials rc WHERE rc.platform = ");
    query.push_bind(&request.platform);
    push_pool_scope_predicate(&mut query, request.pool_scope, request.group_id.as_deref(), request.group_ids.as_deref().unwrap_or(&[]));
    push_filter_predicate(&mut query, &request.filters);
    push_keyword_predicate(&mut query, request.keyword.as_deref());
    push_capability_predicate(&mut query, request.capability.as_deref());
    push_source_predicate(&mut query, request.kind.as_deref(), request.provider.as_deref());
    query
        .push(" ORDER BY rc.sort_order ASC, rc.created_at DESC LIMIT 1 OFFSET ")
        .push_bind(offset);
    query
        .build_query_scalar::<String>()
        .fetch_optional(pool)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_boundary",
                "Could not load page boundary",
                err,
            )
        })
}

async fn load_filter_options(
    pool: &SqlitePool,
    platform: &str,
) -> Result<Vec<RouteCredentialFilterOption>, AppError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT b.id, b.name FROM batches b WHERE EXISTS (
             SELECT 1 FROM route_credentials rc WHERE rc.platform = ? AND rc.batch_id = b.id
         ) ORDER BY b.sort_order ASC, b.created_at ASC, b.id ASC",
    )
    .bind(platform)
    .fetch_all(pool)
    .await
    .map_err(|err| {
        database_error(
            "database.route_credential_filter_options",
            "Could not load account filters",
            err,
        )
    })?;
    let has_single = sqlx::query_scalar::<_, i64>(
        "SELECT EXISTS(SELECT 1 FROM route_credentials WHERE platform = ? AND batch_id IS NULL)",
    )
    .bind(platform)
    .fetch_one(pool)
    .await
    .map_err(|err| {
        database_error(
            "database.route_credential_filter_single",
            "Could not load unbatched filter",
            err,
        )
    })?;
    let mut options = rows
        .into_iter()
        .map(|(key, label)| RouteCredentialFilterOption { key, label })
        .collect::<Vec<_>>();
    if has_single != 0 {
        options.push(RouteCredentialFilterOption {
            key: "__single__".to_string(),
            label: "未分组".to_string(),
        });
    }
    Ok(options)
}

fn quota_columns_from_config_json(config_json: &str) -> QuotaColumns {
    let Ok(value) = serde_json::from_str::<Value>(config_json) else {
        return QuotaColumns::default();
    };
    let Some(object) = value.as_object() else {
        return QuotaColumns::default();
    };

    let subscription_type = object
        .get("subscription_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string);
    let primary_remain =
        json_i64(object.get("primary_remain")).or_else(|| json_i64(object.get("quota_remaining")));
    let weekly_remain = json_i64(object.get("weekly_remain"));
    let reset_primary = json_string(object.get("reset_primary"))
        .or_else(|| json_string(object.get("quota_updated_at")));
    let reset_weekly = json_string(object.get("reset_weekly"));
    // Dual-write legacy remaining from the primary window when present.
    let quota_remaining = json_i64(object.get("quota_remaining")).or(primary_remain);
    let quota_limit = json_i64(object.get("quota_limit"));
    let quota_used = json_i64(object.get("quota_used"));
    let quota_updated_at = json_string(object.get("quota_updated_at")).or_else(|| {
        // Prefer the latest known reset time for legacy "updated at" display.
        match (&reset_primary, &reset_weekly) {
            (Some(primary), Some(weekly)) => {
                if primary.as_str() >= weekly.as_str() {
                    Some(primary.clone())
                } else {
                    Some(weekly.clone())
                }
            }
            (Some(primary), None) => Some(primary.clone()),
            (None, Some(weekly)) => Some(weekly.clone()),
            (None, None) => None,
        }
    });

    QuotaColumns {
        subscription_type,
        primary_remain,
        weekly_remain,
        reset_primary,
        reset_weekly,
        quota_remaining,
        quota_limit,
        quota_used,
        quota_updated_at,
    }
}

fn json_i64(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn json_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}

async fn create_with_connection(
    connection: &mut SqliteConnection,
    platform: &str,
    kind: &str,
    display_name: &str,
    email: Option<String>,
    status: &str,
    batch_id: Option<String>,
    secret_payload_json: &str,
    config_json: &str,
    preview_json: &str,
    route_priority: i64,
    max_concurrency: i64,
    external_source: Option<ExternalSourceRef<'_>>,
    explicit_provider: Option<&str>,
) -> Result<RouteCredential, AppError> {
    // 统一账号池（G-P8 P4a）：凭据一律落在唯一池 `codex`；调用方传入的 platform
    // 是「智能体对接身份」，不再决定存储归属——但仍是 provider 的来源：
    // official 账号的厂商原本就由调用平台表达，api 账号按 base_url 识别预设。
    let inferred;
    let provider = match (explicit_provider, kind, platform) {
        (Some(id), _, _) => id,
        (_, "official", "codex") => "openai",
        (_, "official", vendor) => vendor,
        _ => {
            inferred = crate::services::provider_registry::builtin_for_config(config_json);
            &inferred
        }
    };
    let platform = super::route_pool_repository::UNIFIED_POOL_PLATFORM;
    let now = Utc::now().to_rfc3339();
    let id = Uuid::new_v4().to_string();
    let quota = quota_columns_from_config_json(config_json);
    let sort_order = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(sort_order) FROM route_credentials WHERE platform = ?",
    )
    .bind(platform)
    .fetch_one(&mut *connection)
    .await
    .map_err(|err| AppError::Database {
        code: "database.route_credential_sort_order",
        message: "Could not allocate route credential order".to_string(),
        details: Some(err.to_string()),
        recoverable: true,
    })?
    .unwrap_or(-1)
    .saturating_add(1);

    sqlx::query(
        "INSERT INTO route_credentials (
            id, platform, kind, display_name, email, status, sort_order, route_priority,
            max_concurrency, batch_id,
            secret_payload_json, config_json, preview_json,
            subscription_type, primary_remain, weekly_remain, reset_primary, reset_weekly,
            quota_remaining, quota_limit, quota_used, quota_updated_at,
            external_source_client, external_source_id,
            created_at, updated_at, provider
         )
         VALUES (
             ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
             ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
         )",
    )
    .bind(&id)
    .bind(platform)
    .bind(kind)
    .bind(display_name)
    .bind(email)
    .bind(status)
    .bind(sort_order)
    .bind(route_priority)
    .bind(max_concurrency)
    .bind(batch_id)
    .bind(secret_payload_json)
    .bind(config_json)
    .bind(preview_json)
    .bind(quota.subscription_type)
    .bind(quota.primary_remain)
    .bind(quota.weekly_remain)
    .bind(quota.reset_primary)
    .bind(quota.reset_weekly)
    .bind(quota.quota_remaining)
    .bind(quota.quota_limit)
    .bind(quota.quota_used)
    .bind(quota.quota_updated_at)
    .bind(external_source.map(|source| source.client))
    .bind(external_source.map(|source| source.source_id))
    .bind(&now)
    .bind(&now)
    .bind(provider)
    .execute(&mut *connection)
    .await
    .map_err(|err| AppError::Database {
        code: "database.route_credential_create",
        message: "Could not create route credential".to_string(),
        details: Some(err.to_string()),
        recoverable: true,
    })?;

    let group_id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM route_pool_groups
         WHERE platform = ? AND deleted_at IS NULL
         ORDER BY
           CASE
             WHEN id = printf('%s-out', ?) THEN 0
             WHEN is_active = 0 THEN 1
             ELSE 2
           END,
           sort_order ASC
         LIMIT 1",
    )
    .bind(platform)
    .bind(platform)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|err| AppError::Database {
        code: "database.route_credential_default_group",
        message: "Could not load the default route group".to_string(),
        details: Some(err.to_string()),
        recoverable: true,
    })?;
    if let Some(group_id) = group_id {
        sqlx::query(
            "INSERT INTO route_pool_members
               (id, platform, route_credential_id, enabled, sort_order, group_id, created_at, updated_at)
             VALUES (?, ?, ?, 0, ?, ?, ?, ?)
             ON CONFLICT(platform, route_credential_id) DO NOTHING",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(platform)
        .bind(&id)
        .bind(sort_order)
        .bind(&group_id)
        .bind(&now)
        .bind(&now)
        .execute(&mut *connection)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_default_group_member",
            message: "Could not assign the default route group".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
    }

    sqlx::query_as::<_, RouteCredential>(
        "SELECT
            rc.id,
            rc.platform,
            rc.kind,
            rc.provider,
            rc.display_name,
            rc.email,
            rc.status,
            rc.sort_order,
            rc.route_priority,
            rc.max_concurrency,
            rc.batch_id,
            b.name AS batch_name,
            rc.secret_payload_json,
            rc.config_json,
            rc.preview_json,
            rc.subscription_type,
            rc.primary_remain,
            rc.weekly_remain,
            rc.reset_primary,
            rc.reset_weekly,
            rc.transient_failure_count,
            rc.next_retry_at,
            rc.cooldown_until,
            rc.last_failure_kind,
            rc.last_failure_message,
            rc.last_failure_response_json,
            rc.quota_remaining,
            rc.quota_limit,
            rc.quota_used,
            rc.quota_updated_at,
            rc.archived_at,
            rc.created_at,
            rc.updated_at
         FROM route_credentials rc
         LEFT JOIN batches b ON b.id = rc.batch_id
         WHERE rc.id = ?",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await
    .map_err(|err| AppError::Database {
        code: "database.route_credential_get",
        message: "Could not load route credential".to_string(),
        details: Some(err.to_string()),
        recoverable: true,
    })
}

impl RouteCredentialRepository {
    pub async fn stored_api_provider_ids(pool: &SqlitePool) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar("SELECT DISTINCT provider FROM route_credentials WHERE kind = 'api' AND provider <> '' ORDER BY provider")
            .fetch_all(pool)
            .await
            .map_err(|error| AppError::Database {
                code: "database.stored_api_provider_ids",
                message: "Could not list saved API providers".into(),
                details: Some(error.to_string()),
                recoverable: true,
            })
    }

    pub async fn list_summaries(
        pool: &SqlitePool,
    ) -> Result<Vec<RouteProxyAccountSummary>, AppError> {
        let rows = sqlx::query_as::<_, RouteProxyAccountSummaryRow>(
            "SELECT id, platform, display_name, route_priority, kind, status,
                    max_concurrency, 0 AS active_request_count, config_json
             FROM route_credentials WHERE platform = ?
             ORDER BY route_priority, display_name, id",
        )
        .bind(super::route_pool_repository::UNIFIED_POOL_PLATFORM)
        .fetch_all(pool)
        .await
        .map_err(|error| AppError::Database {
            code: "database.route_credential_summaries",
            message: "Could not load account summaries".to_string(),
            details: Some(error.to_string()),
            recoverable: true,
        })?;
        Ok(rows
            .into_iter()
            .map(|row| RouteProxyAccountSummary {
                balance: relay_balance_from_config(&row.config_json),
                id: row.id,
                platform: row.platform,
                display_name: row.display_name,
                route_priority: row.route_priority,
                kind: row.kind,
                status: row.status,
                max_concurrency: row.max_concurrency,
                active_request_count: row.active_request_count,
            })
            .collect())
    }

    pub async fn create(
        pool: &SqlitePool,
        platform: &str,
        kind: &str,
        display_name: &str,
        email: Option<String>,
        status: &str,
        batch_id: Option<String>,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
    ) -> Result<RouteCredential, AppError> {
        Self::create_with_routing_settings(
            pool,
            platform,
            kind,
            display_name,
            email,
            status,
            batch_id,
            secret_payload_json,
            config_json,
            preview_json,
            DEFAULT_ROUTE_CREDENTIAL_PRIORITY,
            DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY,
            None,
            None,
        )
        .await
    }

    pub(crate) async fn create_with_routing_settings(
        pool: &SqlitePool,
        platform: &str,
        kind: &str,
        display_name: &str,
        email: Option<String>,
        status: &str,
        batch_id: Option<String>,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
        route_priority: i64,
        max_concurrency: i64,
        external_source: Option<ExternalSourceRef<'_>>,
        explicit_provider: Option<&str>,
    ) -> Result<RouteCredential, AppError> {
        let mut tx = pool.begin().await.map_err(|err| AppError::Database {
            code: "database.route_credential_create_tx",
            message: "Could not start route credential create transaction".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        let created = create_with_connection(
            &mut *tx,
            platform,
            kind,
            display_name,
            email,
            status,
            batch_id,
            secret_payload_json,
            config_json,
            preview_json,
            route_priority,
            max_concurrency,
            external_source,
            explicit_provider,
        )
        .await?;

        tx.commit().await.map_err(|err| AppError::Database {
            code: "database.route_credential_create_commit",
            message: "Could not save route credential".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

        Ok(created)
    }

    pub async fn create_tx(
        tx: &mut Transaction<'_, Sqlite>,
        platform: &str,
        kind: &str,
        display_name: &str,
        email: Option<String>,
        status: &str,
        batch_id: Option<String>,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
    ) -> Result<RouteCredential, AppError> {
        Self::create_tx_with_external_source(
            tx,
            platform,
            kind,
            display_name,
            email,
            status,
            batch_id,
            secret_payload_json,
            config_json,
            preview_json,
            None,
        )
        .await
    }

    /// 与 `create_tx` 相同，但允许调用方显式指定账号来源（`provider` 列）；
    /// 省略时仍按平台/协议推导。
    #[allow(clippy::too_many_arguments)]
    pub async fn create_tx_with_explicit_provider(
        tx: &mut Transaction<'_, Sqlite>,
        platform: &str,
        kind: &str,
        display_name: &str,
        email: Option<String>,
        status: &str,
        batch_id: Option<String>,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
        explicit_provider: Option<&str>,
    ) -> Result<RouteCredential, AppError> {
        create_with_connection(
            &mut **tx,
            platform,
            kind,
            display_name,
            email,
            status,
            batch_id,
            secret_payload_json,
            config_json,
            preview_json,
            DEFAULT_ROUTE_CREDENTIAL_PRIORITY,
            DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY,
            None,
            explicit_provider,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_tx_with_external_source(
        tx: &mut Transaction<'_, Sqlite>,
        platform: &str,
        kind: &str,
        display_name: &str,
        email: Option<String>,
        status: &str,
        batch_id: Option<String>,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
        external_source: Option<ExternalSourceRef<'_>>,
    ) -> Result<RouteCredential, AppError> {
        create_with_connection(
            &mut **tx,
            platform,
            kind,
            display_name,
            email,
            status,
            batch_id,
            secret_payload_json,
            config_json,
            preview_json,
            DEFAULT_ROUTE_CREDENTIAL_PRIORITY,
            DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY,
            external_source,
            None,
        )
        .await
    }

    /// Accounts already imported from `client`, keyed by the source's own id.
    ///
    /// The import preview needs every match up front — one query beats one
    /// round-trip per previewed item.
    pub async fn external_source_matches<'e>(
        executor: impl sqlx::SqliteExecutor<'e>,
        client: &str,
    ) -> Result<Vec<(String, ExternalSourceMatch)>, AppError> {
        let rows = sqlx::query_as::<_, (String, String, String, String, String)>(
            "SELECT external_source_id, id, platform, kind, display_name
             FROM route_credentials
             WHERE external_source_client = ? AND external_source_id IS NOT NULL",
        )
        .bind(client)
        .fetch_all(executor)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_external_source_list",
                "Could not load imported external accounts",
                err,
            )
        })?;

        Ok(rows
            .into_iter()
            .map(|(source_id, id, platform, kind, display_name)| {
                (
                    source_id,
                    ExternalSourceMatch {
                        id,
                        platform,
                        kind,
                        display_name,
                    },
                )
            })
            .collect())
    }

    /// Overwrites an account previously imported from the same external record.
    ///
    /// Deliberately narrower than [`Self::update`]: it replaces the payload the
    /// external client owns (name, secret, config, preview) and leaves local
    /// edits — priority, concurrency, pool membership, batch — alone. It also
    /// clears the failure bookkeeping, both account-level and per-model, since a
    /// refreshed key deserves a clean slate. `status` is left as-is unless it is
    /// `revoked`; a revoked account stays revoked so a re-import cannot silently
    /// resurrect it.
    ///
    /// `archived_at` is cleared, which `revoked` deliberately is not. An archived
    /// account is invisible in the list and out of the pool, while the unique
    /// `(client, source_id)` index still points the import at it — leaving it
    /// archived would make that external record permanently unimportable, with no
    /// way out except finding the row in the recycle bin.
    pub async fn overwrite_from_external_source(
        tx: &mut Transaction<'_, Sqlite>,
        id: &str,
        display_name: &str,
        secret_payload_json: &str,
        config_json: &str,
        preview_json: &str,
        official_identity: Option<(&str, Option<&str>)>,
    ) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        // 官方账号覆盖时允许更新厂商推导与登录邮箱：统一池下 platform 恒为
        // codex，provider 才是厂商；重新导入时登录用户可能已经换了。
        let provider = official_identity
            .map(|(vendor, _)| if vendor == "codex" { "openai" } else { vendor });
        let quota = quota_columns_from_config_json(config_json);
        let result = sqlx::query(
            "UPDATE route_credentials
             SET display_name = ?, secret_payload_json = ?, config_json = ?, preview_json = ?,
                 provider = COALESCE(?, provider), email = CASE WHEN ? THEN ? ELSE email END,
                 status = CASE WHEN status = 'revoked' THEN status ELSE 'ok' END,
                 transient_failure_count = 0, next_retry_at = NULL, cooldown_until = NULL,
                 semantic_failure_streak_count = 0, semantic_failure_streak_fingerprint = NULL,
                 last_failure_kind = NULL, last_failure_message = NULL,
                 last_failure_response_json = NULL,
                 archived_at = NULL,
                 subscription_type = ?, primary_remain = ?, weekly_remain = ?,
                 reset_primary = ?, reset_weekly = ?,
                 quota_remaining = ?, quota_limit = ?, quota_used = ?, quota_updated_at = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(display_name)
        .bind(secret_payload_json)
        .bind(config_json)
        .bind(preview_json)
        .bind(provider)
        .bind(official_identity.is_some())
        .bind(official_identity.and_then(|(_, email)| email))
        .bind(quota.subscription_type)
        .bind(quota.primary_remain)
        .bind(quota.weekly_remain)
        .bind(quota.reset_primary)
        .bind(quota.reset_weekly)
        .bind(quota.quota_remaining)
        .bind(quota.quota_limit)
        .bind(quota.quota_used)
        .bind(quota.quota_updated_at)
        .bind(&now)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_external_source_overwrite",
                "Could not overwrite the imported account",
                err,
            )
        })?;

        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        // Replacement/import cannot carry over host consent, even if the
        // imported provider and its serialized settings happen to be identical.
        sqlx::query("DELETE FROM plugin_scoped_state WHERE account_id=? AND plugin_id LIKE 'provider-grant:%'")
            .bind(id).execute(&mut **tx).await.map_err(|e|database_error("database.provider_grant","Could not clear replaced account permissions",e))?;
        // Same reasoning as the account-level reset above: a model parked while
        // the old key was failing must not stay parked once the key has been
        // replaced. A model the user paused by hand is their decision, so it
        // survives.
        RouteCredentialModelRepository::clear_all_unpaused(&mut **tx, id).await?;
        Ok(())
    }

    pub async fn get(pool: &SqlitePool, id: &str) -> Result<RouteCredential, AppError> {
        sqlx::query_as::<_, RouteCredential>(SINGLE_SELECT)
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|err| AppError::Database {
                code: "database.route_credential_get",
                message: "Could not load route credential".to_string(),
                details: Some(err.to_string()),
                recoverable: true,
            })
    }

    /// Same as [`Self::get`] but inside a caller's transaction, so an import can
    /// return the row it just wrote without committing first.
    pub async fn get_tx(
        tx: &mut Transaction<'_, Sqlite>,
        id: &str,
    ) -> Result<RouteCredential, AppError> {
        sqlx::query_as::<_, RouteCredential>(SINGLE_SELECT)
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|err| AppError::Database {
                code: "database.route_credential_get",
                message: "Could not load route credential".to_string(),
                details: Some(err.to_string()),
                recoverable: true,
            })
    }

    pub async fn list_by_ids(
        pool: &SqlitePool,
        ids: &[String],
        selection: &RouteCredentialSelectionContext,
    ) -> Result<Vec<RouteCredential>, AppError> {
        // 统一账号池（G-P8 P4a）：凭据只存在于唯一池 `codex`；selection.platform
        // 是「智能体对接身份」，不再过滤存储归属——各智能体读到的是全池账号，
        // 由各自的模型映射/槽位决定用什么。
        let platform = super::route_pool_repository::UNIFIED_POOL_PLATFORM;
        let mut seen = HashSet::with_capacity(ids.len());
        let unique_ids = ids
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .collect::<Vec<_>>();
        if unique_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT
                rc.id,
                rc.platform,
                rc.kind,
                rc.provider,
                rc.display_name,
                rc.email,
                rc.status,
                rc.sort_order,
                rc.route_priority,
                rc.max_concurrency,
                rc.batch_id,
                b.name AS batch_name,
                rc.secret_payload_json,
                rc.config_json,
                rc.preview_json,
                rc.subscription_type,
                rc.primary_remain,
                rc.weekly_remain,
                rc.reset_primary,
                rc.reset_weekly,
                rc.transient_failure_count,
                rc.next_retry_at,
                rc.cooldown_until,
                rc.last_failure_kind,
                rc.last_failure_message,
                rc.last_failure_response_json,
                rc.quota_remaining,
                rc.quota_limit,
                rc.quota_used,
                rc.quota_updated_at,
                rc.archived_at,
                rc.created_at,
                rc.updated_at
             FROM route_credentials rc
             LEFT JOIN batches b ON b.id = rc.batch_id
             WHERE rc.platform = ",
        );
        query.push_bind(platform).push(" AND rc.id IN (");
        let mut separated = query.separated(", ");
        for id in unique_ids {
            separated.push_bind(id);
        }
        separated.push_unseparated(")");
        push_pool_scope_predicate(
            &mut query,
            selection.pool_scope,
            selection.group_id.as_deref(),
            selection.group_ids.as_deref().unwrap_or(&[]),
        );
        query.push(" ORDER BY rc.sort_order ASC, rc.created_at DESC, rc.id ASC");

        query
            .build_query_as::<RouteCredential>()
            .fetch_all(pool)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_list_by_ids",
                    "Could not load selected route credentials",
                    err,
                )
            })
    }

    pub async fn list_transfer_fingerprint_candidates(
        pool: &SqlitePool,
        platforms: &[String],
    ) -> Result<Vec<RouteCredential>, AppError> {
        let mut seen = HashSet::with_capacity(platforms.len());
        let unique_platforms = platforms
            .iter()
            .filter(|platform| seen.insert(platform.as_str()))
            .collect::<Vec<_>>();
        if unique_platforms.is_empty() {
            return Ok(Vec::new());
        }

        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT
                rc.id,
                rc.platform,
                rc.kind,
                rc.provider,
                rc.display_name,
                rc.email,
                rc.status,
                rc.sort_order,
                rc.route_priority,
                rc.max_concurrency,
                rc.batch_id,
                b.name AS batch_name,
                rc.secret_payload_json,
                rc.config_json,
                rc.preview_json,
                rc.subscription_type,
                rc.primary_remain,
                rc.weekly_remain,
                rc.reset_primary,
                rc.reset_weekly,
                rc.transient_failure_count,
                rc.next_retry_at,
                rc.cooldown_until,
                rc.last_failure_kind,
                rc.last_failure_message,
                rc.last_failure_response_json,
                rc.quota_remaining,
                rc.quota_limit,
                rc.quota_used,
                rc.quota_updated_at,
                rc.archived_at,
                rc.created_at,
                rc.updated_at
             FROM route_credentials rc
             LEFT JOIN batches b ON b.id = rc.batch_id
             WHERE rc.platform IN (",
        );
        let mut separated = query.separated(", ");
        for platform in unique_platforms {
            separated.push_bind(platform);
        }
        separated.push_unseparated(")");
        query.push(" ORDER BY rc.platform ASC, rc.kind ASC, rc.id ASC");

        query
            .build_query_as::<RouteCredential>()
            .fetch_all(pool)
            .await
            .map_err(|err| AppError::Database {
                code: "database.route_credential_transfer_candidates",
                message: "Could not load route credential transfer candidates".to_string(),
                details: Some(err.to_string()),
                recoverable: true,
            })
    }

    pub async fn list_by_platform(
        pool: &SqlitePool,
        platform: &str,
    ) -> Result<Vec<RouteCredential>, AppError> {
        sqlx::query_as::<_, RouteCredential>(
            "SELECT
                rc.id,
                rc.platform,
                rc.kind,
                rc.provider,
                rc.display_name,
                rc.email,
                rc.status,
                rc.sort_order,
                rc.route_priority,
                rc.max_concurrency,
                rc.batch_id,
                b.name AS batch_name,
                rc.secret_payload_json,
                rc.config_json,
                rc.preview_json,
                rc.subscription_type,
                rc.primary_remain,
                rc.weekly_remain,
                rc.reset_primary,
                rc.reset_weekly,
                rc.transient_failure_count,
                rc.next_retry_at,
                rc.cooldown_until,
                rc.last_failure_kind,
                rc.last_failure_message,
                rc.last_failure_response_json,
                COUNT(ue.id) AS request_count,
                COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS success_count,
                COUNT(ue.id) - COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS failure_count,
                CASE WHEN COUNT(ue.id) = 0 THEN NULL
                     ELSE CAST(COALESCE(SUM(CASE WHEN ue.success = 1 THEN 1 ELSE 0 END), 0) AS REAL) * 100.0 / COUNT(ue.id)
                END AS success_rate,
                (SELECT duration_ms
                   FROM usage_events
                  WHERE route_credential_id = rc.id
                    AND source_label IN ('route_proxy', 'route_pool_model_test')
                    AND metric_type = 'request'
                    AND duration_ms IS NOT NULL
                  ORDER BY created_at DESC
                  LIMIT 1
                ) AS last_duration_ms,
                -- Correlated subqueries rather than aggregates over the joined
                -- `usage_events`: that join is grouped for the request counters, so
                -- AVG() over it would average every request ever made instead of the
                -- last ten. Failures are excluded from the average because a request
                -- that died on connect reports a duration that says nothing about how
                -- fast the account answers; `last_duration_ms` keeps them so the most
                -- recent number is always the most recent request.
                (SELECT AVG(CAST(duration_ms AS REAL))
                   FROM (SELECT duration_ms
                           FROM usage_events
                          WHERE route_credential_id = rc.id
                            AND source_label IN ('route_proxy', 'route_pool_model_test')
                            AND metric_type = 'request'
                            AND success = 1
                            AND duration_ms IS NOT NULL
                          ORDER BY created_at DESC
                          LIMIT 10)
                ) AS avg_recent_duration_ms,
                (SELECT CASE WHEN SUM(duration_ms) > 0
                             THEN CAST(SUM(output_tokens) AS REAL) * 1000000.0 / SUM(duration_ms)
                             ELSE NULL END
                   FROM (SELECT output_tokens, duration_ms
                           FROM usage_events
                          WHERE route_credential_id = rc.id
                            AND source_label IN ('route_proxy', 'route_pool_model_test')
                            AND metric_type = 'request'
                            AND success = 1
                            AND duration_ms IS NOT NULL
                            AND output_tokens IS NOT NULL
                          ORDER BY created_at DESC
                          LIMIT 10)
                ) AS recent_tps_milli,
                rc.quota_remaining,
                rc.quota_limit,
                rc.quota_used,
                rc.quota_updated_at,
                rc.archived_at,
                rc.created_at,
                rc.updated_at
             FROM route_credentials rc
             LEFT JOIN batches b ON b.id = rc.batch_id
             LEFT JOIN usage_events ue
               ON ue.route_credential_id = rc.id
              AND ue.source_label IN ('route_proxy', 'route_pool_model_test')
              AND ue.metric_type = 'request'
             WHERE rc.platform = ? AND rc.archived_at IS NULL
             GROUP BY rc.id
             ORDER BY rc.sort_order ASC, rc.created_at DESC",
        )
        .bind(platform)
        .fetch_all(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_list",
            message: "Could not list route credentials".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })
    }

    pub async fn page(
        pool: &SqlitePool,
        request: RouteCredentialPageRequest,
    ) -> Result<RouteCredentialPage, AppError> {
        let page_size = request
            .normalized_page_size()
            .map_err(|message| AppError::Validation {
                code: "validation.route_credential_page_size",
                message,
                details: None,
                recoverable: true,
            })?;
        request
            .validate_group_selection()
            .map_err(|message| AppError::Validation {
                code: "validation.route_credential_group_selection",
                message,
                details: None,
                recoverable: true,
            })?;
        let requested_page = request.normalized_page();

        let mut count_query = QueryBuilder::<Sqlite>::new(
            "SELECT COUNT(*) FROM route_credentials rc WHERE rc.platform = ",
        );
        count_query.push_bind(&request.platform);
        push_pool_scope_predicate(
            &mut count_query,
            request.pool_scope,
            request.group_id.as_deref(),
            request.group_ids.as_deref().unwrap_or(&[]),
        );
        push_filter_predicate(&mut count_query, &request.filters);
        push_keyword_predicate(&mut count_query, request.keyword.as_deref());
        push_capability_predicate(&mut count_query, request.capability.as_deref());
        push_source_predicate(&mut count_query, request.kind.as_deref(), request.provider.as_deref());
        let total: i64 = count_query
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_page_count",
                    "Could not count route credentials",
                    err,
                )
            })?;
        let page_count = if total == 0 {
            1
        } else {
            (total + page_size - 1) / page_size
        };
        let page = requested_page.min(page_count);
        let offset = (page - 1) * page_size;

        let mut item_query = QueryBuilder::<Sqlite>::new(PAGE_SELECT);
        item_query
            .push(" WHERE rc.platform = ")
            .push_bind(&request.platform);
        push_pool_scope_predicate(
            &mut item_query,
            request.pool_scope,
            request.group_id.as_deref(),
            request.group_ids.as_deref().unwrap_or(&[]),
        );
        push_filter_predicate(&mut item_query, &request.filters);
        push_keyword_predicate(&mut item_query, request.keyword.as_deref());
        push_capability_predicate(&mut item_query, request.capability.as_deref());
        push_source_predicate(&mut item_query, request.kind.as_deref(), request.provider.as_deref());
        item_query
            .push(" GROUP BY rc.id ORDER BY rc.sort_order ASC, rc.created_at DESC LIMIT ")
            .push_bind(page_size)
            .push(" OFFSET ")
            .push_bind(offset);
        let items = item_query
            .build_query_as::<RouteCredential>()
            .fetch_all(pool)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_page_items",
                    "Could not load route credential page",
                    err,
                )
            })?;

        let previous_page_account_id = if page > 1 {
            boundary_id(pool, &request, offset - 1).await?
        } else {
            None
        };
        let next_page_account_id = if page < page_count {
            boundary_id(pool, &request, offset + page_size).await?
        } else {
            None
        };

        let filter_options = load_filter_options(pool, &request.platform).await?;
        let official_account_count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM route_credentials WHERE platform = ? AND kind = 'official' AND archived_at IS NULL",
        )
        .bind(&request.platform)
        .fetch_one(pool)
        .await
        .map_err(|err| database_error("database.route_credential_official_count", "Could not count official accounts", err))?;

        Ok(RouteCredentialPage {
            items,
            total,
            page,
            page_count,
            page_size,
            previous_page_account_id,
            next_page_account_id,
            filter_options,
            official_account_count,
        })
    }

    pub async fn reorder(
        pool: &SqlitePool,
        input: ReorderRouteCredentialInput,
    ) -> Result<RouteCredentialPage, AppError> {
        let page_size = match input.page_size {
            20 | 50 | 100 => input.page_size,
            _ => {
                return Err(AppError::Validation {
                    code: "validation.route_credential_page_size",
                    message: "page_size must be 20, 50, or 100".to_string(),
                    details: None,
                    recoverable: true,
                })
            }
        };
        let mut tx = pool.begin().await.map_err(|err| {
            database_error(
                "database.route_credential_reorder_tx",
                "Could not start account reorder",
                err,
            )
        })?;
        let rows = sqlx::query_as::<_, (String, Option<String>, i64, i64)>(
            "SELECT rc.id, rc.batch_id,
                    EXISTS (
                        SELECT 1 FROM route_pool_members rpm
                        WHERE rpm.platform = rc.platform
                          AND rpm.route_credential_id = rc.id
                          AND rpm.enabled = 1
                    ) AS in_pool,
                    rc.archived_at IS NOT NULL AS archived
             FROM route_credentials rc
             WHERE rc.platform = ?
               AND (? IS NULL OR EXISTS(SELECT 1 FROM route_pool_members members JOIN route_pool_groups groups ON groups.id=members.group_id WHERE members.route_credential_id=rc.id AND groups.platform=rc.platform AND groups.deleted_at IS NULL AND groups.id=?))
             ORDER BY rc.sort_order ASC, rc.created_at DESC, rc.id ASC",
        )
        .bind(&input.platform)
        .bind(&input.group_id)
        .bind(&input.group_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_reorder_read",
                "Could not load account order",
                err,
            )
        })?;
        let all_ids: Vec<String> = rows.iter().map(|(id, _, _, _)| id.clone()).collect();
        let mut filtered_query = QueryBuilder::<Sqlite>::new("SELECT rc.id FROM route_credentials rc WHERE rc.platform = ");
        filtered_query.push_bind(&input.platform);
        push_pool_scope_predicate(&mut filtered_query, input.pool_scope, input.group_id.as_deref(), &[]);
        push_filter_predicate(&mut filtered_query, &input.filters);
        push_keyword_predicate(&mut filtered_query, input.keyword.as_deref());
        push_capability_predicate(&mut filtered_query, input.capability.as_deref());
        push_source_predicate(&mut filtered_query, input.kind.as_deref(), input.provider.as_deref());
        filtered_query.push(" ORDER BY rc.sort_order ASC, rc.created_at DESC, rc.id ASC");
        let filtered_ids: Vec<String> = filtered_query.build_query_scalar().fetch_all(&mut *tx).await
            .map_err(|error| database_error("database.route_credential_reorder_filter", "Could not load filtered account order", error))?;
        let Some(moved_index) = filtered_ids
            .iter()
            .position(|id| id == &input.moved_account_id)
        else {
            return Err(reorder_validation_error(
                "Moved route credential is not in the active filter",
            ));
        };
        let previous_account_id = input
            .previous_account_id
            .as_deref()
            .filter(|id| *id != input.moved_account_id);
        let next_account_id = input
            .next_account_id
            .as_deref()
            .filter(|id| *id != input.moved_account_id);
        let mut remaining = filtered_ids.clone();
        remaining.remove(moved_index);
        if let Some(previous) = previous_account_id {
            if !remaining.iter().any(|id| id == previous) {
                return Err(reorder_validation_error(
                    "Previous route credential is invalid",
                ));
            }
        }
        if let Some(next) = next_account_id {
            if !remaining.iter().any(|id| id == next) {
                return Err(reorder_validation_error("Next route credential is invalid"));
            }
        }
        let insert_at = if let Some(next) = next_account_id {
            let index = remaining.iter().position(|id| id == next).unwrap();
            // `index == 0` means nothing precedes `next`, so the caller must have
            // sent no previous neighbor. `saturating_sub` folded that case into
            // `remaining[0]` and rejected every drop onto the first slot.
            let expected_previous = index
                .checked_sub(1)
                .and_then(|before| remaining.get(before))
                .map(String::as_str);
            if previous_account_id != expected_previous {
                return Err(reorder_validation_error(
                    "Route credential neighbors are not adjacent",
                ));
            }
            index
        } else if let Some(previous) = previous_account_id {
            let index = remaining.iter().position(|id| id == previous).unwrap();
            if remaining.get(index + 1).is_some() {
                return Err(reorder_validation_error(
                    "Route credential neighbors are not adjacent",
                ));
            }
            index + 1
        } else if remaining.is_empty() {
            0
        } else {
            return Err(reorder_validation_error("A reorder neighbor is required"));
        };
        remaining.insert(insert_at, input.moved_account_id.clone());
        let mut reordered = all_ids.clone();
        let filtered_set: HashSet<&str> = filtered_ids.iter().map(String::as_str).collect();
        let mut filtered_cursor = 0;
        for id in &mut reordered {
            if filtered_set.contains(id.as_str()) {
                *id = remaining[filtered_cursor].clone();
                filtered_cursor += 1;
            }
        }
        let now = Utc::now().to_rfc3339();
        for (sort_order, id) in reordered.iter().enumerate() {
            sqlx::query("UPDATE route_credentials SET sort_order = ?, updated_at = ? WHERE id = ?")
                .bind(sort_order as i64)
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|err| {
                    database_error(
                        "database.route_credential_reorder_update",
                        "Could not save account order",
                        err,
                    )
                })?;
        }
        tx.commit().await.map_err(|err| {
            database_error(
                "database.route_credential_reorder_commit",
                "Could not commit account order",
                err,
            )
        })?;
        let moved_position = remaining
            .iter()
            .position(|id| id == &input.moved_account_id)
            .unwrap_or(0);
        Self::page(
            pool,
            RouteCredentialPageRequest {
                platform: input.platform,
                page: moved_position as i64 / page_size + 1,
                page_size,
                filters: input.filters,
                pool_scope: input.pool_scope,
                group_id: input.group_id,
                group_ids: None,
                capability: input.capability,
                keyword: input.keyword,
                provider: input.provider,
                kind: input.kind,
            },
        )
        .await
    }

    pub async fn update(
        pool: &SqlitePool,
        id: &str,
        input: &UpdateRouteCredentialInput,
    ) -> Result<RouteCredential, AppError> {
        Self::update_checked(pool, id, input, None).await
    }

    /// Do not hold a transaction during I/O. Re-read after the response and merge
    /// only the reading. A note edit is harmless; different query inputs, a
    /// newer reading or a deactivated account invalidate the result.
    pub(crate) async fn commit_balance_snapshot(
        pool: &SqlitePool,
        original: &RouteCredential,
        snapshot: Value,
        still_current: impl FnOnce(&RouteCredential, &Value) -> bool,
    ) -> Result<RouteCredential, AppError> {
        Self::commit_balance_snapshot_inner(pool, original, snapshot, None, still_current).await
    }

    pub(crate) async fn commit_balance_snapshot_with_grant(
        pool: &SqlitePool,
        original: &RouteCredential,
        snapshot: Value,
        expected_grant: (String, String),
        still_current: impl FnOnce(&RouteCredential, &Value) -> bool,
    ) -> Result<RouteCredential, AppError> {
        Self::commit_balance_snapshot_inner(pool, original, snapshot, Some(expected_grant), still_current).await
    }

    async fn commit_balance_snapshot_inner(
        pool: &SqlitePool,
        original: &RouteCredential,
        snapshot: Value,
        expected_grant: Option<(String, String)>,
        still_current: impl FnOnce(&RouteCredential, &Value) -> bool,
    ) -> Result<RouteCredential, AppError> {
        use crate::models::route_relay_balance::RELAY_BALANCE_SNAPSHOT_KEY as SNAPSHOT;
        let failure = |err| database_error("database.balance_snapshot", "Could not save balance reading", err);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(failure)?;
        let mut current = Self::get_tx(&mut tx, &original.id).await?;
        let mut cfg: Value = serde_json::from_str(&current.config_json)?;
        let before: Value = serde_json::from_str(&original.config_json)?;
        let grant_is_current = if let Some((namespace, expected)) = expected_grant {
            sqlx::query_scalar::<_, String>(
                "SELECT value_json FROM plugin_scoped_state
                 WHERE account_id = ? AND plugin_id = ? AND state_key = 'consent'",
            )
            .bind(&current.id)
            .bind(namespace)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failure)?
            .is_some_and(|actual| actual == expected)
        } else {
            true
        };
        if current.kind != "api" || current.archived_at.is_some() || current.status == "revoked"
            || current.provider != original.provider || !cfg.is_object()
            || cfg[SNAPSHOT] != before[SNAPSHOT] || !grant_is_current
            || !still_current(&current, &cfg)
        {
            return Err(AppError::Validation {
                code: "provider.reading_stale",
                message: "账号、授权或余额设置已变化，本次查询结果已丢弃。".into(),
                details: None,
                recoverable: true,
            });
        }
        cfg[SNAPSHOT] = snapshot;
        current.config_json = cfg.to_string();
        current.updated_at = Utc::now().to_rfc3339();
        sqlx::query("UPDATE route_credentials SET config_json = ?, updated_at = ? WHERE id = ?")
            .bind(&current.config_json)
            .bind(&current.updated_at)
            .bind(&current.id)
            .execute(&mut *tx).await.map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        Ok(current)
    }

    // A restored URL/key/selection must never resurrect a previous grant. Compare
    // the actual persisted binding, not the caller's draft. This runs in the same
    // short transaction as the edit and leaves other features/receipts alone.
    async fn invalidate_changed_grants(
        tx: &mut Transaction<'_,Sqlite>, before:&RouteCredential, provider:&str,
        config:&str, secret:&str,
    ) -> Result<(),AppError> {
        if !crate::models::account_provider::is_pack_provider(&before.provider) {return Ok(());}
        let parse=|raw:&str| serde_json::from_str::<Value>(raw).unwrap_or_default();
        let old=parse(&before.config_json);
        let next=parse(config);
        let all=before.provider!=provider || old["base_url"]!=next["base_url"] || old["proxy_url"]!=next["proxy_url"]
            || parse(&before.secret_payload_json)["api_key"]!=parse(secret)["api_key"];
        let features=|cfg:&Value|cfg["provider_options"]["features"].clone();
        if !all && old["relay_balance"]==next["relay_balance"] && features(&old)==features(&next) {return Ok(());}
        let fail=|err|database_error("database.provider_grant","Could not invalidate provider permission",err);
        let ids=sqlx::query_scalar::<_,String>("SELECT plugin_id FROM plugin_scoped_state WHERE account_id=? AND plugin_id LIKE 'provider-grant:%' AND state_key='consent'")
            .bind(&before.id).fetch_all(&mut **tx).await.map_err(fail)?;
        let prefix=format!("provider-grant:{}:",before.provider);
        for id in ids {
            let Some(feature)=id.strip_prefix(&prefix) else {continue};
            if all || old["provider_options"]["features"][feature]!=next["provider_options"]["features"][feature]
                || (old["relay_balance"]["driver_id"]==format!("{}:{feature}",before.provider) && old["relay_balance"]!=next["relay_balance"]) {
                sqlx::query("DELETE FROM plugin_scoped_state WHERE account_id=? AND plugin_id=? AND state_key='consent'")
                    .bind(&before.id).bind(&id).execute(&mut **tx).await.map_err(fail)?;
            }
        }
        Ok(())
    }

    /// A reviewed edit must not rewrite secrets, status, or failure counters.
    pub(crate) async fn save_reviewed_config(
        pool: &SqlitePool,
        expected: &RouteCredential,
        provider: &str,
        config: &str,
    ) -> Result<String, AppError> {
        let db=|e|database_error("database.route_credential_update","Could not save reviewed configuration",e);
        let mut tx=pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        let updated = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials SET provider = ?, config_json = ?, updated_at = ?
             WHERE id = ? AND kind = ? AND status != 'revoked'
               AND updated_at = ? AND config_json = ? AND provider = ?",
        )
        .bind(provider)
        .bind(config)
        .bind(&updated)
        .bind(&expected.id)
        .bind(&expected.kind)
        .bind(&expected.updated_at)
        .bind(&expected.config_json)
        .bind(&expected.provider)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("database.route_credential_update", "Could not save reviewed configuration", e))?;
        if result.rows_affected() != 1 {
            return Err(crate::services::provider_account::stale());
        }
        Self::invalidate_changed_grants(&mut tx,expected,provider,config,&expected.secret_payload_json).await?;
        tx.commit().await.map_err(db)?;
        Ok(updated)
    }

    pub async fn update_checked(
        pool: &SqlitePool,
        id: &str,
        input: &UpdateRouteCredentialInput,
        expected: Option<&RouteCredential>,
    ) -> Result<RouteCredential, AppError> {
        let now = Utc::now().to_rfc3339();

        let quota = quota_columns_from_config_json(&input.config_json);
        let db=|e|database_error("database.route_credential_update","Could not update route credential",e);
        let mut tx=pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        let before=sqlx::query_as::<_,RouteCredential>(SINGLE_SELECT).bind(id).fetch_optional(&mut *tx).await.map_err(db)?;
        let result = sqlx::query(
            "UPDATE route_credentials
             SET display_name = ?, email = ?, status = ?, route_priority = ?,
                 semantic_failure_streak_count = CASE
                     WHEN ? = 'ok' THEN 0
                     ELSE semantic_failure_streak_count
                 END,
                 semantic_failure_streak_fingerprint = CASE
                     WHEN ? = 'ok' THEN NULL
                     ELSE semantic_failure_streak_fingerprint
                 END,
                 max_concurrency = ?, secret_payload_json = ?,
                 config_json = ?, preview_json = ?, provider = COALESCE(?, provider),
                 subscription_type = ?, primary_remain = ?, weekly_remain = ?,
                 reset_primary = ?, reset_weekly = ?,
                 quota_remaining = ?, quota_limit = ?,
                 quota_used = ?, quota_updated_at = ?, updated_at = ?
            WHERE id = ? AND status != 'revoked'
              AND (? IS NULL OR (updated_at = ? AND config_json = ? AND provider = ?))",
        )
        .bind(&input.display_name)
        .bind(&input.email)
        .bind(&input.status)
        .bind(input.route_priority)
        .bind(&input.status)
        .bind(&input.status)
        .bind(input.max_concurrency)
        .bind(&input.secret_payload_json)
        .bind(&input.config_json)
        .bind(&input.preview_json)
        .bind(&input.provider)
        .bind(quota.subscription_type)
        .bind(quota.primary_remain)
        .bind(quota.weekly_remain)
        .bind(quota.reset_primary)
        .bind(quota.reset_weekly)
        .bind(quota.quota_remaining)
        .bind(quota.quota_limit)
        .bind(quota.quota_used)
        .bind(quota.quota_updated_at)
        .bind(&now)
        .bind(id)
        .bind(expected.map(|row| &row.updated_at))
        .bind(expected.map(|row| &row.updated_at))
        .bind(expected.map(|row| &row.config_json))
        .bind(expected.map(|row| &row.provider))
        .execute(&mut *tx)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_update",
            message: "Could not update route credential".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

        if result.rows_affected() == 0 && expected.is_some() {
            return Err(crate::services::provider_account::stale());
        }
        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }

        if let Some(row)=before {
            Self::invalidate_changed_grants(&mut tx,&row,input.provider.as_deref().unwrap_or(&row.provider),&input.config_json,&input.secret_payload_json).await?;
        }
        tx.commit().await.map_err(db)?;
        Self::get(pool, id).await
    }

    pub async fn update_secret_and_config(
        pool: &SqlitePool,
        id: &str,
        secret_payload_json: &str,
        config_json: &str,
    ) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        let quota = quota_columns_from_config_json(config_json);
        let result = sqlx::query(
            "UPDATE route_credentials
             SET secret_payload_json = ?, config_json = ?,
                 subscription_type = ?, primary_remain = ?, weekly_remain = ?,
                 reset_primary = ?, reset_weekly = ?,
                 quota_remaining = ?, quota_limit = ?,
                 quota_used = ?, quota_updated_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(secret_payload_json)
        .bind(config_json)
        .bind(quota.subscription_type)
        .bind(quota.primary_remain)
        .bind(quota.weekly_remain)
        .bind(quota.reset_primary)
        .bind(quota.reset_weekly)
        .bind(quota.quota_remaining)
        .bind(quota.quota_limit)
        .bind(quota.quota_used)
        .bind(quota.quota_updated_at)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_secret_update",
            message: "Could not update route credential tokens".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }

        Ok(())
    }

    pub async fn set_statuses(
        pool: &SqlitePool,
        ids: &[String],
        status: &str,
    ) -> Result<(), AppError> {
        if !matches!(status, "ok" | "warning" | "error" | "revoked" | "paused") {
            return Err(AppError::Validation {
                code: "validation.route_credential_status",
                message: "Route credential status is not supported".to_string(),
                details: Some(status.to_string()),
                recoverable: true,
            });
        }

        let mut seen = HashSet::with_capacity(ids.len());
        let unique_ids = ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .filter(|id| seen.insert(*id))
            .map(str::to_string)
            .collect::<Vec<_>>();
        if unique_ids.is_empty() {
            return Err(AppError::Validation {
                code: "validation.route_credential_selection_empty",
                message: "At least one route credential must be selected".to_string(),
                details: None,
                recoverable: true,
            });
        }

        let mut tx = pool.begin().await.map_err(|err| {
            database_error(
                "database.route_credential_statuses_tx",
                "Could not start route credential status update",
                err,
            )
        })?;

        let mut count_query =
            QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM route_credentials WHERE id IN (");
        let mut count_separated = count_query.separated(", ");
        for id in &unique_ids {
            count_separated.push_bind(id);
        }
        count_separated.push_unseparated(")");
        let count: i64 = count_query
            .build_query_scalar()
            .fetch_one(&mut *tx)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_statuses_count",
                    "Could not validate selected route credentials",
                    err,
                )
            })?;
        if count != unique_ids.len() as i64 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "One or more route credentials do not exist".to_string(),
                details: None,
                recoverable: true,
            });
        }

        let now = Utc::now().to_rfc3339();
        let mut update_query =
            QueryBuilder::<Sqlite>::new("UPDATE route_credentials SET status = ");
        update_query
            .push_bind(status)
            .push(" , semantic_failure_streak_count = CASE WHEN ")
            .push_bind(status)
            .push(" = 'ok' THEN 0 ELSE semantic_failure_streak_count END")
            .push(" , semantic_failure_streak_fingerprint = CASE WHEN ")
            .push_bind(status)
            .push(" = 'ok' THEN NULL ELSE semantic_failure_streak_fingerprint END")
            .push(", updated_at = ")
            .push_bind(&now)
            .push(" WHERE id IN (");
        let mut update_separated = update_query.separated(", ");
        for id in &unique_ids {
            update_separated.push_bind(id);
        }
        update_separated.push_unseparated(")");
        update_query
            .build()
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_statuses_update",
                    "Could not update route credential statuses",
                    err,
                )
            })?;

        tx.commit().await.map_err(|err| {
            database_error(
                "database.route_credential_statuses_commit",
                "Could not commit route credential status update",
                err,
            )
        })
    }

    pub async fn update_status(pool: &SqlitePool, id: &str, status: &str) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET status = ?,
                 semantic_failure_streak_count = CASE
                     WHEN ? = 'ok' THEN 0
                     ELSE semantic_failure_streak_count
                 END,
                 semantic_failure_streak_fingerprint = CASE
                     WHEN ? = 'ok' THEN NULL
                     ELSE semantic_failure_streak_fingerprint
                 END,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(status)
        .bind(status)
        .bind(status)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_status_update",
            message: "Could not update route credential status".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }

        Ok(())
    }

    /// Overwrite only the free-form config JSON (used by the recovery-rule editor,
    /// which stores its rule under the `recovery` key). Quota-derived columns are
    /// left untouched because the recovery key never affects them.
    pub async fn update_config_json(
        pool: &SqlitePool,
        id: &str,
        config_json: &str,
    ) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET config_json = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(config_json)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_config_update",
            message: "Could not update route credential config".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        Ok(())
    }

    /// Load the minimal fields the auto-recovery scheduler needs for every
    /// non-archived account across all platforms.
    pub async fn list_recovery_candidates(
        pool: &SqlitePool,
    ) -> Result<Vec<RecoveryCandidate>, AppError> {
        sqlx::query_as::<_, RecoveryCandidate>(
            "SELECT id, platform, status, config_json, next_retry_at, cooldown_until,
                    EXISTS (
                      SELECT 1 FROM route_credential_models m
                      WHERE m.route_credential_id = route_credentials.id AND m.status != 'paused'
                    ) AS has_model_failures
             FROM route_credentials
             WHERE archived_at IS NULL",
        )
        .fetch_all(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_recovery_candidates",
            message: "Could not load route credential recovery candidates".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })
    }

    pub async fn record_transient_failure(
        pool: &SqlitePool,
        id: &str,
        kind: &str,
        message: &str,
        response_body: Option<&[u8]>,
        scope: FailureScope<'_>,
    ) -> Result<RetryState, AppError> {
        Self::record_transient_failure_with_status(
            pool,
            id,
            kind,
            None,
            message,
            response_body,
            scope,
        )
        .await
    }

    pub(crate) async fn record_transient_failure_with_status(
        pool: &SqlitePool,
        id: &str,
        kind: &str,
        status: Option<u16>,
        message: &str,
        response_body: Option<&[u8]>,
        scope: FailureScope<'_>,
    ) -> Result<RetryState, AppError> {
        // Resolve the rule before starting the write transaction. A disabled or
        // nonmatching v2 health plugin must not fall back to historical flags.
        let (current, config) = sqlx::query_as::<_, (i64, String)>(
            "SELECT transient_failure_count, config_json FROM route_credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_retry_read",
                "Could not read route credential retry state",
                err,
            )
        })?
        .ok_or_else(|| AppError::Validation {
            code: "validation.route_credential_not_found",
            message: "Route credential does not exist".to_string(),
            details: Some(id.to_string()),
            recoverable: true,
        })?;
        let Some(policy) =
            crate::services::failure_rules::health_plan(&config, status, response_body, message)
        else {
            return Ok(RetryState {
                failure_count: current,
                next_retry_at: None,
                cooldown_until: None,
            });
        };
        Self::record_transient_failure_with_policy(
            pool,
            id,
            kind,
            message,
            response_body,
            scope,
            policy,
        )
        .await
    }

    /// The proxy resolves script policy; persistence retains its existing
    /// account/model transaction and never executes scripts while holding a lock.
    pub(crate) async fn record_transient_failure_with_policy(
        pool: &SqlitePool,
        id: &str,
        kind: &str,
        message: &str,
        response_body: Option<&[u8]>,
        scope: FailureScope<'_>,
        policy: RouteCredentialFailurePolicy,
    ) -> Result<RetryState, AppError> {
        let mut tx = pool.begin().await.map_err(|err| AppError::Database {
            code: "database.route_credential_retry_tx",
            message: "Could not start route credential retry update".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        let current = sqlx::query_scalar::<_, i64>(
            "SELECT transient_failure_count FROM route_credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_retry_read",
            message: "Could not read route credential retry state".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        let Some(current) = current else {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        };
        let cooldown_seconds = policy.cooldown_enabled.then_some(policy.cooldown_seconds);

        // A model-scoped failure charges the model row first, then asks whether
        // anything is left to serve. Both happen inside this transaction:
        // concurrent requests must not each see "not all parked yet" and skip
        // the escalation.
        let escalate = match scope {
            FailureScope::Account => true,
            FailureScope::Model { key, siblings } => {
                RouteCredentialModelRepository::record_transient_failure(
                    &mut tx,
                    id,
                    key,
                    kind,
                    message,
                    response_body,
                    cooldown_seconds,
                    None,
                    i64::from(policy.semantic_error_threshold),
                    policy.error_status_enabled,
                )
                .await?;
                let now = Utc::now().to_rfc3339();
                let unavailable =
                    RouteCredentialModelRepository::unavailable_keys(&mut tx, id, &now).await?;
                let paused = RouteCredentialModelRepository::paused_keys(&mut tx, id).await?;
                let serviceable = siblings
                    .iter()
                    .filter(|sibling| !paused.contains(sibling))
                    .count();
                let parked = siblings
                    .iter()
                    .filter(|sibling| !paused.contains(sibling) && unavailable.contains(sibling))
                    .count();
                // Only escalate when the account has run out of usable models.
                // Paused models are excluded from the denominator: pausing three
                // of four must not let the fourth's single failure fake an
                // account-wide outage.
                serviceable > 0 && parked >= serviceable
            }
        };

        let failure_count = current.saturating_add(1);
        // Every trigger uses the same account-configured window, so a flaky
        // account recovers predictably instead of sliding into a long backoff.
        let (retry_at, cooldown_until) = match (escalate, cooldown_seconds) {
            (true, Some(seconds)) => {
                let cooldown_until =
                    (Utc::now() + chrono::Duration::seconds(i64::from(seconds))).to_rfc3339();
                (Some(cooldown_until.clone()), Some(cooldown_until))
            }
            // A model-scoped failure leaves the account selectable for its other
            // models, so its own deadline must not be written — and must not
            // erase one an earlier account-scoped failure already set, which is
            // why the UPDATE below coalesces instead of assigning.
            _ => (None, None),
        };
        let message = truncate_failure_message(message);
        let response = truncate_failure_response(response_body);
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE route_credentials
             SET transient_failure_count = ?,
                 next_retry_at = COALESCE(?, next_retry_at),
                 cooldown_until = COALESCE(?, cooldown_until),
                 semantic_failure_streak_count = 0, semantic_failure_streak_fingerprint = NULL,
                 last_failure_kind = ?, last_failure_message = ?, last_failure_response_json = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(failure_count)
        .bind(retry_at.as_deref())
        .bind(cooldown_until.as_deref())
        .bind(kind)
        .bind(&message)
        .bind(&response)
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_retry_update",
            message: "Could not update route credential retry state".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        tx.commit().await.map_err(|err| AppError::Database {
            code: "database.route_credential_retry_commit",
            message: "Could not save route credential retry state".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

        Ok(RetryState {
            failure_count,
            next_retry_at: retry_at,
            cooldown_until,
        })
    }

    /// Record an explicit content-policy rejection for the account tooltip
    /// without charging it as an account-health failure. A cooling account
    /// keeps the failure that caused the cooldown: replacing it would hide the
    /// more actionable problem while the older rejection is still in force.
    pub async fn record_content_rejection(
        pool: &SqlitePool,
        id: &str,
        message: &str,
        response_body: Option<&[u8]>,
    ) -> Result<(), AppError> {
        let mut tx = pool.begin().await.map_err(|err| {
            database_error(
                "database.route_credential_content_rejection_tx",
                "Could not start content rejection update",
                err,
            )
        })?;
        let state = sqlx::query_as::<_, (Option<String>, Option<String>)>(
            "SELECT cooldown_until, next_retry_at FROM route_credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_content_rejection_read",
                "Could not read content rejection state",
                err,
            )
        })?;
        let Some((cooldown_until, next_retry_at)) = state else {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        };

        let now = Utc::now();
        let still_failing = [cooldown_until.as_deref(), next_retry_at.as_deref()]
            .into_iter()
            .flatten()
            .any(|raw| {
                chrono::DateTime::parse_from_rfc3339(raw)
                    .map(|deadline| deadline.with_timezone(&Utc) > now)
                    // A malformed deadline is unknown state; preserve the
                    // existing failure rather than overwrite something we
                    // cannot interpret.
                    .unwrap_or(true)
            });
        if still_failing {
            tx.commit().await.map_err(|err| {
                database_error(
                    "database.route_credential_content_rejection_commit",
                    "Could not finish content rejection check",
                    err,
                )
            })?;
            return Ok(());
        }

        let now = now.to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET last_failure_kind = 'content_rejected',
                 last_failure_message = ?,
                 last_failure_response_json = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(truncate_failure_message(message))
        .bind(truncate_failure_response(response_body))
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_content_rejection_update",
                "Could not record content rejection",
                err,
            )
        })?;
        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        tx.commit().await.map_err(|err| {
            database_error(
                "database.route_credential_content_rejection_commit",
                "Could not save content rejection",
                err,
            )
        })?;
        Ok(())
    }

    /// A success clears this account's backoff and, when the request named a
    /// model, that model's row. Sibling models keep their own state: proving
    /// `glm-5.3` works says nothing about `gpt-5.6-sol`.
    ///
    /// Returns whether anything was actually cleared. Almost every successful
    /// request lands on an account that was already healthy, and the write used
    /// to be unconditional, so it reported success for those too — and the proxy
    /// turns a reported clear into a `route-credential-status` event, i.e. one
    /// "this account's availability changed" per proxied request. The account
    /// screen answers such an event by refetching the account page, the full
    /// account list and the pool, and by re-running the config-write staleness
    /// check, which renders every managed client config and diffs it against
    /// disk.
    pub async fn clear_transient_failure(
        pool: &SqlitePool,
        id: &str,
        model_key: Option<&str>,
    ) -> Result<bool, AppError> {
        let model_cleared = match model_key {
            Some(model_key) => RouteCredentialModelRepository::clear(pool, id, model_key).await?,
            None => false,
        };
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET transient_failure_count = 0, next_retry_at = NULL, cooldown_until = NULL,
                 semantic_failure_streak_count = 0, semantic_failure_streak_fingerprint = NULL,
                 last_failure_kind = NULL, last_failure_message = NULL,
                 last_failure_response_json = NULL, updated_at = ?
             WHERE id = ?
               AND (transient_failure_count != 0
                    OR next_retry_at IS NOT NULL
                    OR cooldown_until IS NOT NULL
                    OR semantic_failure_streak_count != 0
                    OR semantic_failure_streak_fingerprint IS NOT NULL
                    OR last_failure_kind IS NOT NULL
                    OR last_failure_message IS NOT NULL
                    OR last_failure_response_json IS NOT NULL)",
        )
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| AppError::Database {
            code: "database.route_credential_retry_clear",
            message: "Could not clear route credential retry state".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;
        if result.rows_affected() > 0 {
            return Ok(true);
        }
        // Zero rows now means either "there was nothing to clear" or "no such
        // account", and callers still need the second one to be an error.
        let exists = sqlx::query_scalar::<_, i64>("SELECT 1 FROM route_credentials WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|err| AppError::Database {
                code: "database.route_credential_retry_clear",
                message: "Could not clear route credential retry state".to_string(),
                details: Some(err.to_string()),
                recoverable: true,
            })?
            .is_some();
        if !exists {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        Ok(model_cleared)
    }

    /// Overwrite the account-level backoff deadline, or lift it with `None`.
    ///
    /// Only the two timestamps move. The failure count, the semantic streak and
    /// the last-failure details stay put on purpose: shortening a wait is a
    /// scheduling decision, not evidence the account recovered, and `错误 N 次`
    /// plus the hover detail are how the user judges whether to shorten it again.
    /// Callers that do want the whole record gone use `clear_transient_failure`.
    ///
    /// Both columns get the same value because every writer sets them together —
    /// selection treats the later of the two as the single deadline.
    pub async fn set_cooldown_until(
        pool: &SqlitePool,
        id: &str,
        cooldown_until: Option<&str>,
    ) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET next_retry_at = ?, cooldown_until = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(cooldown_until)
        .bind(cooldown_until)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_cooldown_update",
                "Could not update route credential cooldown",
                err,
            )
        })?;
        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        Ok(())
    }

    pub async fn record_semantic_failure_with_status(
        pool: &SqlitePool,
        id: &str,
        response_status: Option<u16>,
        error_threshold: i64,
        message: &str,
        response_body: Option<&[u8]>,
    ) -> Result<(), AppError> {
        let error_status_enabled =
            Self::error_status_enabled(pool, id, response_status, message, response_body, false)
                .await?;
        Self::record_semantic_failure_internal(
            pool,
            id,
            response_status,
            error_threshold,
            message,
            response_body,
            error_status_enabled,
        )
        .await
    }

    /// 旧账号额度耗尽立即标记异常；v2 尊重账号健康插件的异常开关。
    pub async fn record_quota_exhaustion_failure(
        pool: &SqlitePool,
        id: &str,
        response_status: Option<u16>,
        message: &str,
        response_body: Option<&[u8]>,
    ) -> Result<(), AppError> {
        let error_status_enabled =
            Self::error_status_enabled(pool, id, response_status, message, response_body, true)
                .await?;
        Self::record_semantic_failure_internal(
            pool,
            id,
            response_status,
            1,
            message,
            response_body,
            error_status_enabled,
        )
        .await
    }

    async fn record_semantic_failure_internal(
        pool: &SqlitePool,
        id: &str,
        response_status: Option<u16>,
        error_threshold: i64,
        message: &str,
        response_body: Option<&[u8]>,
        error_status_enabled: bool,
    ) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339();
        let error_threshold = error_threshold.max(1);
        let fingerprint = semantic_failure_fingerprint(response_status, message);
        let response = truncate_failure_response(response_body);
        // The streak keeps counting even when the toggle is off, so turning it
        // back on judges the account on its real history rather than from zero.
        let result = sqlx::query(
            "UPDATE route_credentials
             SET status = CASE
                     WHEN status IN ('revoked', 'paused') THEN status
                     WHEN NOT ? THEN status
                     WHEN CASE
                         WHEN semantic_failure_streak_fingerprint = ?
                             THEN MIN(semantic_failure_streak_count + 1, ?)
                         ELSE 1
                     END >= ? THEN 'error'
                     ELSE status
                 END,
                 transient_failure_count = 0,
                 next_retry_at = NULL, cooldown_until = NULL,
                 semantic_failure_streak_count = CASE
                     WHEN semantic_failure_streak_fingerprint = ?
                         THEN MIN(semantic_failure_streak_count + 1, ?)
                     ELSE 1
                 END,
                 semantic_failure_streak_fingerprint = ?,
                 last_failure_kind = 'semantic_response_failed',
                 last_failure_message = ?, last_failure_response_json = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(error_status_enabled)
        .bind(&fingerprint)
        .bind(error_threshold)
        .bind(error_threshold)
        .bind(&fingerprint)
        .bind(error_threshold)
        .bind(&fingerprint)
        .bind(truncate_failure_message(message))
        .bind(&response)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_semantic_failure",
                "Could not record semantic response failure",
                err,
            )
        })?;
        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }
        Ok(())
    }

    /// Whether this account may be flipped to `error` by a failure streak.
    /// Missing rows return the default so callers keep their existing
    /// not-found handling instead of failing here.
    async fn error_status_enabled(
        pool: &SqlitePool,
        id: &str,
        status: Option<u16>,
        message: &str,
        body: Option<&[u8]>,
        definitive_quota: bool,
    ) -> Result<bool, AppError> {
        let config_json = sqlx::query_scalar::<_, String>(
            "SELECT config_json FROM route_credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_failure_policy_read",
                "Could not read route credential failure policy",
                err,
            )
        })?;
        Ok(config_json
            .map(|config| {
                if definitive_quota && !crate::models::pipeline::has_explicit_pipeline(&config) {
                    return true;
                }
                crate::services::failure_rules::health_plan(&config, status, body, message)
                    .is_some_and(|policy| policy.error_status_enabled)
            })
            .unwrap_or(DEFAULT_ROUTE_CREDENTIAL_ERROR_STATUS_ENABLED))
    }

    pub async fn recover_after_explicit_test(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
        // Account columns only. An explicit test asks about one model, and
        // `clear_transient_failure` already cleared that model's row; dropping
        // its siblings here would claim the upstream answered for models it was
        // never asked about.
        Self::reactivate(pool, id, false).await
    }

    /// Set the account back to "ok" and clear any cooldown/retry backoff, unless
    /// it is `revoked` (a hard auth failure that must not be silently re-enabled).
    /// Scheduled recovery means "revive unconditionally", so it also drops every
    /// automatic model row.
    pub async fn reactivate_credential(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
        Self::reactivate(pool, id, true).await
    }

    async fn reactivate(
        pool: &SqlitePool,
        id: &str,
        clear_model_state: bool,
    ) -> Result<(), AppError> {
        let mut tx = pool.begin().await.map_err(|err| {
            database_error(
                "database.route_credential_recover",
                "Could not start route credential recovery",
                err,
            )
        })?;
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE route_credentials
             SET status = 'ok', transient_failure_count = 0,
                 next_retry_at = NULL, cooldown_until = NULL,
                 semantic_failure_streak_count = 0, semantic_failure_streak_fingerprint = NULL,
                 last_failure_kind = NULL, last_failure_message = NULL,
                 last_failure_response_json = NULL,
                 updated_at = ?
             WHERE id = ? AND status != 'revoked'",
        )
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| {
            database_error(
                "database.route_credential_recover",
                "Could not recover route credential",
                err,
            )
        })?;

        if clear_model_state {
            // Automation may undo automation, never a human decision.
            RouteCredentialModelRepository::clear_all_unpaused(&mut tx, id).await?;
        }

        if result.rows_affected() == 0 {
            let exists =
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM route_credentials WHERE id = ?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|err| {
                        database_error(
                            "database.route_credential_recover",
                            "Could not verify route credential",
                            err,
                        )
                    })?;
            if exists == 0 {
                return Err(AppError::Validation {
                    code: "validation.route_credential_not_found",
                    message: "Route credential does not exist".to_string(),
                    details: Some(id.to_string()),
                    recoverable: true,
                });
            }
        }
        tx.commit().await.map_err(|err| {
            database_error(
                "database.route_credential_recover",
                "Could not save route credential recovery",
                err,
            )
        })?;
        Ok(())
    }

    pub async fn set_archived(
        pool: &SqlitePool,
        ids: &[String],
        archived: bool,
    ) -> Result<(), AppError> {
        let mut seen = HashSet::with_capacity(ids.len());
        let unique_ids = ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .filter(|id| seen.insert((*id).to_string()))
            .map(str::to_string)
            .collect::<Vec<_>>();
        if unique_ids.is_empty() {
            return Err(AppError::Validation {
                code: "validation.route_credential_selection_empty",
                message: "At least one route credential is required".to_string(),
                details: None,
                recoverable: true,
            });
        }

        let mut tx = pool.begin().await.map_err(|err| {
            database_error(
                "database.route_credential_archive_tx",
                "Could not start route credential archive transaction",
                err,
            )
        })?;

        let mut count_query =
            QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM route_credentials WHERE id IN (");
        let mut count_ids = count_query.separated(", ");
        for id in &unique_ids {
            count_ids.push_bind(id);
        }
        count_ids.push_unseparated(")");
        let existing_count: i64 = count_query
            .build_query_scalar()
            .fetch_one(&mut *tx)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_archive_verify",
                    "Could not verify route credentials",
                    err,
                )
            })?;
        if existing_count != unique_ids.len() as i64 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "One or more route credentials do not exist".to_string(),
                details: None,
                recoverable: true,
            });
        }

        let now = Utc::now().to_rfc3339();
        let archived_at = archived.then_some(now.clone());
        let mut update_query =
            QueryBuilder::<Sqlite>::new("UPDATE route_credentials SET archived_at = ");
        update_query
            .push_bind(archived_at)
            .push(", updated_at = ")
            .push_bind(&now)
            .push(" WHERE id IN (");
        let mut update_ids = update_query.separated(", ");
        for id in &unique_ids {
            update_ids.push_bind(id);
        }
        update_ids.push_unseparated(")");
        update_query
            .build()
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                database_error(
                    "database.route_credential_archive_update",
                    "Could not update route credential archive state",
                    err,
                )
            })?;

        tx.commit().await.map_err(|err| {
            database_error(
                "database.route_credential_archive_commit",
                "Could not commit route credential archive state",
                err,
            )
        })?;

        Ok(())
    }

    pub async fn delete(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
        let result = sqlx::query("DELETE FROM route_credentials WHERE id = ?")
            .bind(id)
            .execute(pool)
            .await
            .map_err(|err| AppError::Database {
                code: "database.route_credential_delete",
                message: "Could not delete route credential".to_string(),
                details: Some(err.to_string()),
                recoverable: true,
            })?;

        if result.rows_affected() == 0 {
            return Err(AppError::Validation {
                code: "validation.route_credential_not_found",
                message: "Route credential does not exist".to_string(),
                details: Some(id.to_string()),
                recoverable: true,
            });
        }

        Ok(())
    }

    pub async fn platform_of(pool: &SqlitePool, id: &str) -> Result<String, AppError> {
        let row =
            sqlx::query_scalar::<_, String>("SELECT platform FROM route_credentials WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|err| AppError::Database {
                    code: "database.route_credential_platform",
                    message: "Could not load route credential platform".to_string(),
                    details: Some(err.to_string()),
                    recoverable: true,
                })?;

        row.ok_or_else(|| AppError::Validation {
            code: "validation.route_credential_not_found",
            message: "Route credential does not exist".to_string(),
            details: Some(id.to_string()),
            recoverable: true,
        })
    }
}

pub(crate) fn truncate_failure_message(message: &str) -> String {
    let end = message
        .char_indices()
        .take_while(|(index, character)| *index + character.len_utf8() <= 512)
        .map(|(index, character)| index + character.len_utf8())
        .last()
        .unwrap_or(0);
    message[..end].to_string()
}

pub(crate) fn semantic_failure_fingerprint(response_status: Option<u16>, message: &str) -> String {
    use sha2::{Digest, Sha256};

    let normalized_message = message
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let input = format!(
        "semantic_response_failed|{}|{normalized_message}",
        response_status
            .map(|status| status.to_string())
            .unwrap_or_else(|| "none".to_string())
    );
    let digest = Sha256::digest(input.as_bytes());
    format!("sha256:{digest:x}")
}

const MAX_FAILURE_RESPONSE_CHARS: usize = 8192;

pub(crate) fn truncate_failure_response(response_body: Option<&[u8]>) -> Option<String> {
    let body = std::str::from_utf8(response_body?).ok()?.trim();
    if body.is_empty() {
        return None;
    }
    let mut chars = body.chars();
    let mut response = chars
        .by_ref()
        .take(MAX_FAILURE_RESPONSE_CHARS.saturating_sub(1))
        .collect::<String>();
    if chars.next().is_some() {
        response.push('…');
    }
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::route_credential_transfer::RouteCredentialSelectionContext;
    use chrono::DateTime;

    async fn create_api_credential(
        pool: &SqlitePool,
        platform: &str,
        display_name: &str,
    ) -> RouteCredential {
        create_api_credential_with_config(
            pool,
            platform,
            display_name,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[]}"#,
        )
        .await
    }

    async fn create_api_credential_with_config(
        pool: &SqlitePool,
        platform: &str,
        display_name: &str,
        config_json: &str,
    ) -> RouteCredential {
        RouteCredentialRepository::create(
            pool,
            platform,
            "api",
            display_name,
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            config_json,
            "{}",
        )
        .await
        .unwrap()
    }

    fn page_request(
        platform: &str,
        page: i64,
        pool_scope: RouteCredentialPoolScope,
    ) -> RouteCredentialPageRequest {
        RouteCredentialPageRequest {
            platform: platform.to_string(),
            page,
            page_size: 20,
            filters: Vec::new(),
            pool_scope,
            group_id: None,
                group_ids: None,
            capability: None,
            keyword: None,
            provider: None,
            kind: None,
        }
    }

    #[tokio::test]
    async fn page_filters_public_account_metadata_by_keyword_before_pagination() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let hit = create_api_credential_with_config(
            &pool,
            "codex",
            "Needle Account",
            r#"{"base_url":"https://openrouter.ai/api/v1","interface_format":"openai"}"#,
        )
        .await;
        for index in 0..20 {
            create_api_credential(&pool, "codex", &format!("Other Account {index}")).await;
        }

        let request: RouteCredentialPageRequest = serde_json::from_value(serde_json::json!({
            "platform": "codex", "page": 1, "page_size": 20, "filters": [],
            "pool_scope": "out_of_pool", "keyword": "  nEeDlE  "
        })).unwrap();
        let page = RouteCredentialRepository::page(&pool, request).await.unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.page_count, 1);
        assert_eq!(page.items[0].id, hit.id);

        let provider_request: RouteCredentialPageRequest = serde_json::from_value(serde_json::json!({
            "platform": "codex", "page": 1, "page_size": 20, "filters": [],
            "pool_scope": "out_of_pool", "keyword": "OPENROUTER"
        })).unwrap();
        let provider_page = RouteCredentialRepository::page(&pool, provider_request).await.unwrap();
        assert_eq!(provider_page.total, 1);
        assert_eq!(provider_page.items[0].id, hit.id);

        let legacy_request: RouteCredentialPageRequest = serde_json::from_value(serde_json::json!({
            "platform": "codex", "page": 1, "page_size": 20, "filters": [],
            "pool_scope": "out_of_pool"
        })).unwrap();
        assert_eq!(RouteCredentialRepository::page(&pool, legacy_request).await.unwrap().total, 21);
    }

    #[tokio::test]
    async fn provider_survives_creation_get_lists_and_serialization() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential_with_config(&pool, "codex", "Router", r#"{"base_url":"https://openrouter.ai/api/v1","interface_format":"openai"}"#).await;
        assert_eq!(serde_json::to_value(&created).unwrap()["provider"], "openrouter");
        let fetched = RouteCredentialRepository::get(&pool, &created.id).await.unwrap();
        assert_eq!(serde_json::to_value(&fetched).unwrap()["provider"], "openrouter");
        let page = RouteCredentialRepository::page(&pool, page_request("codex", 1, RouteCredentialPoolScope::OutOfPool)).await.unwrap();
        assert_eq!(serde_json::to_value(&page.items[0]).unwrap()["provider"], "openrouter");
        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex").await.unwrap();
        assert_eq!(serde_json::to_value(&listed[0]).unwrap()["provider"], "openrouter");
        let selected = RouteCredentialRepository::list_by_ids(&pool, &[created.id.clone()], &RouteCredentialSelectionContext { platform: "codex".to_string(), group_id: None,
                group_ids: None, pool_scope: RouteCredentialPoolScope::OutOfPool }).await.unwrap();
        assert_eq!(serde_json::to_value(&selected[0]).unwrap()["provider"], "openrouter");
    }

    #[tokio::test]
    async fn media_page_excludes_official_subscriptions_from_items_and_count() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let config = r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[{"from":"gpt-image-2","to":"gpt-image-2","capabilities":["image.generate"]}]}"#;
        let api = create_api_credential_with_config(&pool, "codex", "Image API", config).await;
        RouteCredentialRepository::create(&pool, "codex", "official", "Subscription", None, "ok", None, "{}", config, "{}").await.unwrap();
        let mut request = page_request("codex", 1, RouteCredentialPoolScope::OutOfPool);
        request.capability = Some("image.generate".to_string());
        let page = RouteCredentialRepository::page(&pool, request).await.unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec![api.id.as_str()]);
    }

    #[tokio::test]
    async fn provider_and_kind_filters_keep_pages_and_reorder_in_the_same_source() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let first = create_api_credential_with_config(&pool, "codex", "First relay", r#"{"base_url":"https://openrouter.ai/api/v1","interface_format":"openai"}"#).await;
        let other = create_api_credential(&pool, "codex", "Custom relay").await;
        let second = create_api_credential_with_config(&pool, "codex", "Second relay", r#"{"base_url":"https://openrouter.ai/api/v1","interface_format":"openai"}"#).await;
        RouteCredentialRepository::create(&pool, "claude", "official", "Subscription", None, "ok", None, "{}", "{}", "{}").await.unwrap();
        let request: RouteCredentialPageRequest = serde_json::from_value(serde_json::json!({
            "platform": "codex", "page": 1, "page_size": 20, "filters": [], "pool_scope": "out_of_pool",
            "provider": "openrouter", "kind": "api"
        })).unwrap();
        let page = RouteCredentialRepository::page(&pool, request).await.unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec![first.id.as_str(), second.id.as_str()]);
        let reorder: ReorderRouteCredentialInput = serde_json::from_value(serde_json::json!({
            "platform": "codex", "moved_account_id": second.id, "previous_account_id": null,
            "next_account_id": first.id, "filters": [], "pool_scope": "out_of_pool", "page_size": 20,
            "provider": "openrouter", "kind": "api"
        })).unwrap();
        let changed = RouteCredentialRepository::reorder(&pool, reorder).await.unwrap();
        assert_eq!(changed.total, 2);
        assert_eq!(changed.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec![second.id.as_str(), first.id.as_str()]);
        let unchanged = RouteCredentialRepository::get(&pool, &other.id).await.unwrap();
        assert_eq!(unchanged.sort_order, other.sort_order, "filtered reordering must not move other providers");
    }

    #[tokio::test]
    async fn page_filters_accounts_by_dynamic_group() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let default_account = create_api_credential(&pool, "codex", "Default").await.id;
        let alternate_account = create_api_credential(&pool, "codex", "Alternate").await.id;
        let default_group = crate::database::repositories::route_pool_repository::RoutePoolRepository::active_group_id(&pool, "codex")
            .await
            .unwrap()
            .unwrap();
        let alternate_group =
            crate::database::repositories::route_pool_repository::RoutePoolRepository::create_group(
                &pool, "codex", "备选组", false,
            )
            .await
            .unwrap();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_group_members(
            &pool,
            "codex",
            &default_group,
            &[default_account.clone()],
        )
        .await
        .unwrap();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_group_members(
            &pool,
            "codex",
            &alternate_group,
            &[alternate_account.clone()],
        )
        .await
        .unwrap();

        let page = RouteCredentialRepository::page(
            &pool,
            RouteCredentialPageRequest {
                platform: "codex".to_string(),
                page: 1,
                page_size: 20,
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::InPool,
                group_id: Some(alternate_group),
                group_ids: None,
                capability: None,
            keyword: None,
            provider: None,
            kind: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, alternate_account);
    }

    /// 备份视图一次看多个分组的账号：成员属于**任一**列出分组即命中，
    /// 计数与条目共用同一谓词，去重（一个账号同时在两个组里只出现一次）。
    #[tokio::test]
    async fn page_unions_accounts_across_multiple_groups() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let first = create_api_credential(&pool, "codex", "First").await.id;
        let second = create_api_credential(&pool, "codex", "Second").await.id;
        let outside = create_api_credential(&pool, "codex", "Outside").await.id;
        let legacy_one =
            crate::database::repositories::route_pool_repository::RoutePoolRepository::create_group(
                &pool, "codex", "Claude备份一", false,
            )
            .await
            .unwrap();
        let legacy_two =
            crate::database::repositories::route_pool_repository::RoutePoolRepository::create_group(
                &pool, "codex", "Claude备份二", false,
            )
            .await
            .unwrap();
        let active_group = crate::database::repositories::route_pool_repository::RoutePoolRepository::active_group_id(&pool, "codex")
            .await
            .unwrap()
            .unwrap();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_group_members(
            &pool, "codex", &active_group, &[outside.clone()],
        )
        .await
        .unwrap();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_group_members(
            &pool, "codex", &legacy_one, &[first.clone()],
        )
        .await
        .unwrap();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_group_members(
            &pool, "codex", &legacy_two, &[first.clone(), second.clone()],
        )
        .await
        .unwrap();

        let page = RouteCredentialRepository::page(
            &pool,
            RouteCredentialPageRequest {
                platform: "codex".to_string(),
                page: 1,
                page_size: 20,
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::InPool,
                group_id: None,
                group_ids: Some(vec![legacy_one.clone(), legacy_two.clone()]),
                capability: None,
                keyword: None,
                provider: None,
                kind: None,
            },
        )
        .await
        .unwrap();

        // First belongs to both groups and must appear exactly once; the pool's
        // own member (outside) must not leak into the merged view.
        assert_eq!(page.total, 2);
        let ids: Vec<&str> = page.items.iter().map(|item| item.id.as_str()).collect();
        assert!(ids.contains(&first.as_str()));
        assert!(ids.contains(&second.as_str()));
        assert!(!ids.contains(&outside.as_str()));
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len(), "no duplicates across groups");
    }

    #[tokio::test]
    async fn page_rejects_multi_group_request_with_single_group_or_empty_list() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let base = |group_ids: Option<Vec<String>>, group_id: Option<String>| RouteCredentialPageRequest {
            platform: "codex".to_string(),
            page: 1,
            page_size: 20,
            filters: Vec::new(),
            pool_scope: RouteCredentialPoolScope::InPool,
            group_id,
            group_ids,
            capability: None,
            keyword: None,
            provider: None,
            kind: None,
        };

        let both = RouteCredentialRepository::page(
            &pool,
            base(Some(vec!["codex-default".to_string()]), Some("codex-default".to_string())),
        )
        .await
        .expect_err("group_ids and group_id are mutually exclusive");
        assert!(matches!(both, AppError::Validation { .. }));

        let empty = RouteCredentialRepository::page(
            &pool,
            base(Some(Vec::new()), None),
        )
        .await
        .expect_err("an explicit empty group list must not fall back to the whole pool");
        assert!(matches!(empty, AppError::Validation { .. }));
    }

    /// 按能力过滤只留**声明了**该能力的账号。
    ///
    /// 这是 codex 页「生图」段的基础：生图没有自己的平台，它是池里账号的一个能力，
    /// 所以「这个池里哪些账号能出图」只能从 `model_mappings[*].capabilities` 读。
    ///
    /// 断言里特意钉了两点：未声明的账号必须被排除（否则生图段会混进纯文本账号），
    /// 且 `total` 必须跟着过滤走 —— 只过滤 `items` 而不过滤计数，前端会多出一页空白。
    #[tokio::test]
    async fn page_filters_accounts_by_declared_capability() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let plain = create_api_credential(&pool, "codex", "Plain").await.id;
        let image_only = create_api_credential_with_config(
            &pool,
            "codex",
            "Image Only",
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[{"from":"gpt-image-2","to":"gpt-image-2","capabilities":["image.generate"]}]}"#,
        )
        .await
        .id;
        // 一个账号可以同时声明多个能力，也可以大小写不同
        let mixed = create_api_credential_with_config(
            &pool,
            "codex",
            "Mixed",
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[{"from":"gpt-5","to":"gpt-5","capabilities":["text.generate"]},{"from":"gpt-image-1","to":"gpt-image-1","capabilities":["Image.Generate"]}]}"#,
        )
        .await
        .id;

        let page = RouteCredentialRepository::page(
            &pool,
            RouteCredentialPageRequest {
                platform: "codex".to_string(),
                page: 1,
                page_size: 20,
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::OutOfPool,
                group_id: None,
                group_ids: None,
                capability: Some("image.generate".to_string()),
                keyword: None,
                provider: None,
                kind: None,
            },
        )
        .await
        .unwrap();

        let mut ids = page
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        ids.sort();
        let mut expected = vec![image_only, mixed];
        expected.sort();
        assert_eq!(ids, expected);
        assert!(!ids.contains(&plain), "未声明能力的账号不该出现");
        assert_eq!(page.total, 2, "total 必须跟着过滤走");
    }

    /// 不传能力时行为与从前完全一致 —— 这条过滤是纯增量。
    #[tokio::test]
    async fn page_without_capability_returns_every_account() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        create_api_credential(&pool, "codex", "Plain").await;
        create_api_credential_with_config(
            &pool,
            "codex",
            "Image Only",
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[{"from":"gpt-image-2","to":"gpt-image-2","capabilities":["image.generate"]}]}"#,
        )
        .await;

        let page = RouteCredentialRepository::page(
            &pool,
            RouteCredentialPageRequest {
                platform: "codex".to_string(),
                page: 1,
                page_size: 20,
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::OutOfPool,
                group_id: None,
                group_ids: None,
                capability: None,
            keyword: None,
            provider: None,
            kind: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(page.total, 2);
    }

    async fn record_request(
        pool: &SqlitePool,
        credential_id: &str,
        created_at: &str,
        duration_ms: i64,
        success: bool,
    ) {
        sqlx::query(
            "INSERT INTO usage_events
             (id, route_credential_id, source_label, metric_type, amount, unit, metadata_json, success, duration_ms, created_at)
             VALUES (?, ?, 'route_proxy', 'request', 1, 'count', ?, ?, ?, ?)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(credential_id)
        .bind(format!(
            r#"{{"success":{},"duration_ms":{}}}"#,
            i32::from(success),
            duration_ms
        ))
        .bind(i64::from(success))
        .bind(duration_ms)
        .bind(created_at)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn created_credentials_start_outside_the_active_route_group() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let credential = create_api_credential(&pool, "codex", "New account").await;

        let group_id =
            crate::database::repositories::route_pool_repository::RoutePoolRepository::group_id_for_account(
                &pool,
                "codex",
                &credential.id,
            )
            .await
            .unwrap();

        assert_eq!(group_id.as_deref(), Some("codex-out"));
    }

    #[tokio::test]
    async fn latency_columns_report_the_last_request_and_average_the_last_ten_successes() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let credential = create_api_credential(&pool, "codex", "Latency").await;

        // Eleven successes at 100..1100ms, so the oldest (100) must fall out of the
        // ten-request window: an average that includes it is averaging everything.
        for index in 0..11 {
            record_request(
                &pool,
                &credential.id,
                &format!("2026-09-01T00:{:02}:00Z", index),
                100 + index as i64 * 100,
                true,
            )
            .await;
        }
        // A later failure: it is the most recent request, but a request that died on
        // connect says nothing about how fast the account answers, so it must move
        // `last_duration_ms` without dragging the average down.
        record_request(&pool, &credential.id, "2026-09-01T00:20:00Z", 9, false).await;

        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].last_duration_ms, Some(9));
        // Mean of 200..1100 = 650. Including the dropped 100 would give ~613, and
        // including the 9ms failure would give ~596.
        assert_eq!(listed[0].avg_recent_duration_ms, Some(650.0));

        // The paged projection has to agree: a reorder answers with a page, and a
        // missing column there would blank the tags out after every drag.
        let page = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 1, RouteCredentialPoolScope::OutOfPool),
        )
        .await
        .unwrap();
        assert_eq!(page.items[0].last_duration_ms, Some(9));
        assert_eq!(page.items[0].avg_recent_duration_ms, Some(650.0));
    }

    #[tokio::test]
    async fn recent_tps_milli_reports_scaled_output_speed_for_get_list_and_page() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let credential = create_api_credential(&pool, "codex", "Throughput").await;

        for (index, output_tokens, duration_ms) in [(0, 100_i64, 1000_i64), (1, 300, 1000)] {
            sqlx::query(
                "INSERT INTO usage_events
                 (id, route_credential_id, source_label, metric_type, amount, unit, metadata_json, success, duration_ms, output_tokens, created_at)
                 VALUES (?, ?, 'route_proxy', 'request', 1, 'count', ?, 1, ?, ?, ?)",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(&credential.id)
            .bind(format!(r#"{{"success":1,"duration_ms":{duration_ms}}}"#))
            .bind(duration_ms)
            .bind(output_tokens)
            .bind(format!("2026-09-01T00:0{index}:00Z"))
            .execute(&pool)
            .await
            .unwrap();
        }

        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        // 400 output tokens / 2 seconds = 200 tok/s, transported in milli-tok/s.
        assert_eq!(listed[0].recent_tps_milli, Some(200_000.0));
        let fetched = RouteCredentialRepository::get(&pool, &credential.id).await.unwrap();
        assert_eq!(fetched.recent_tps_milli, Some(200_000.0));

        let page = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 1, RouteCredentialPoolScope::OutOfPool),
        )
        .await
        .unwrap();
        assert_eq!(page.items[0].recent_tps_milli, Some(200_000.0));
    }

    #[tokio::test]
    async fn latency_columns_stay_empty_without_timed_requests() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let credential = create_api_credential(&pool, "codex", "Untimed").await;
        // A row from before durations were recorded: counted as a request, but it can
        // neither be the last duration nor enter the average. Post-migration such a
        // row has `success` backfilled from its metadata and `duration_ms` left NULL.
        sqlx::query(
            "INSERT INTO usage_events
             (id, route_credential_id, source_label, metric_type, amount, unit, metadata_json, success, duration_ms, created_at)
             VALUES (?, ?, 'route_proxy', 'request', 1, 'count', '{\"success\":1}', 1, NULL, '2026-09-01T00:00:00Z')",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&credential.id)
        .execute(&pool)
        .await
        .unwrap();

        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(listed[0].request_count, 1);
        assert_eq!(listed[0].last_duration_ms, None);
        assert_eq!(listed[0].avg_recent_duration_ms, None);
    }

    #[tokio::test]
    async fn external_source_pair_is_unique_and_looked_up_by_source_id() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        let imported = RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "goRouter",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-one"}"#,
            r#"{"base_url":"https://one.example","interface_format":"anthropic"}"#,
            "{}",
            Some(ExternalSourceRef {
                client: "cc-switch",
                source_id: "provider-1",
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let matches = RouteCredentialRepository::external_source_matches(&pool, "cc-switch")
            .await
            .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].0, "provider-1");
        assert_eq!(matches[0].1.id, imported.id);
        assert_eq!(matches[0].1.display_name, "goRouter");

        // A different client with the same source id is a different account.
        let mut tx = pool.begin().await.unwrap();
        RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "Other tool",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-two"}"#,
            "{}",
            "{}",
            Some(ExternalSourceRef {
                client: "other-tool",
                source_id: "provider-1",
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Re-inserting the same pair must fail: the import path overwrites
        // instead, and the index is what makes that the only option.
        let mut tx = pool.begin().await.unwrap();
        let duplicate = RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "goRouter again",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-one"}"#,
            "{}",
            "{}",
            Some(ExternalSourceRef {
                client: "cc-switch",
                source_id: "provider-1",
            }),
        )
        .await
        .expect_err("duplicate external source pair must be rejected");
        tx.rollback().await.unwrap();
        assert!(matches!(
            duplicate,
            AppError::Database {
                code: "database.route_credential_create",
                ..
            }
        ));

        // Hand-made accounts leave the pair NULL, so any number of them coexist.
        for name in ["Manual one", "Manual two"] {
            create_api_credential(&pool, "claude", name).await;
        }
        assert_eq!(
            RouteCredentialRepository::external_source_matches(&pool, "cc-switch")
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn overwrite_from_external_source_replaces_payload_and_keeps_local_edits() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let imported = RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "goRouter",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-old"}"#,
            r#"{"base_url":"https://old.example","interface_format":"anthropic"}"#,
            "{}",
            Some(ExternalSourceRef {
                client: "cc-switch",
                source_id: "provider-1",
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Local routing edits plus a failure streak, both of which a re-import
        // must not undo (routing) and must clear (failure state).
        RouteCredentialRepository::update(
            &pool,
            &imported.id,
            &UpdateRouteCredentialInput {
                provider: None,
                display_name: "goRouter".to_string(),
                email: None,
                status: "error".to_string(),
                route_priority: 5,
                max_concurrency: 9,
                secret_payload_json: r#"{"api_key":"sk-old"}"#.to_string(),
                config_json: r#"{"base_url":"https://old.example","interface_format":"anthropic"}"#
                    .to_string(),
                preview_json: "{}".to_string(),
            },
        )
        .await
        .unwrap();
        RouteCredentialRepository::record_transient_failure(
            &pool,
            &imported.id,
            "http_5xx",
            "upstream down",
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        RouteCredentialRepository::overwrite_from_external_source(
            &mut tx,
            &imported.id,
            "goRouter renamed",
            r#"{"api_key":"sk-new"}"#,
            r#"{"base_url":"https://new.example","interface_format":"anthropic"}"#,
            r#"{"settings_json":"{}"}"#,
            None,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let updated = RouteCredentialRepository::get(&pool, &imported.id)
            .await
            .unwrap();
        assert_eq!(updated.display_name, "goRouter renamed");
        assert!(updated.secret_payload_json.contains("sk-new"));
        assert!(updated.config_json.contains("https://new.example"));
        assert_eq!(updated.preview_json, r#"{"settings_json":"{}"}"#);
        assert_eq!(updated.route_priority, 5);
        assert_eq!(updated.max_concurrency, 9);
        assert_eq!(updated.status, "ok");
        assert_eq!(updated.transient_failure_count, 0);
        assert!(updated.last_failure_kind.is_none());
        assert!(updated.cooldown_until.is_none());
        // The row is still bound to the same source, so the next import finds it.
        let matches = RouteCredentialRepository::external_source_matches(&pool, "cc-switch")
            .await
            .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].1.id, imported.id);
    }

    #[tokio::test]
    async fn overwrite_from_external_source_brings_an_archived_account_back() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let imported = RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "Archived",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-old"}"#,
            "{}",
            "{}",
            Some(ExternalSourceRef {
                client: "cc-switch",
                source_id: "provider-1",
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Park a model failure too: the account-level reset already happens, and
        // leaving the model row behind makes a freshly re-imported account look
        // healthy while one of its models is still skipped.
        let mut conn = pool.acquire().await.unwrap();
        RouteCredentialModelRepository::record_transient_failure(
            &mut conn,
            &imported.id,
            "upstream-sol",
            "upstream_status",
            "boom",
            None,
            Some(30),
            Some(429),
            10,
            true,
        )
        .await
        .unwrap();
        drop(conn);

        RouteCredentialRepository::set_archived(&pool, std::slice::from_ref(&imported.id), true)
            .await
            .unwrap();

        let mut tx = pool.begin().await.unwrap();
        RouteCredentialRepository::overwrite_from_external_source(
            &mut tx,
            &imported.id,
            "Archived",
            r#"{"api_key":"sk-new"}"#,
            "{}",
            "{}",
            None,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let updated = RouteCredentialRepository::get(&pool, &imported.id)
            .await
            .unwrap();
        // Otherwise the row stays in the recycle bin while the unique index keeps
        // pointing every future import at it: the record becomes unimportable.
        assert!(updated.archived_at.is_none());
        assert!(updated.config_json.is_empty() || updated.secret_payload_json.contains("sk-new"));
        let states = RouteCredentialModelRepository::list_for_credentials(&pool, &[imported.id])
            .await
            .unwrap();
        assert!(states.is_empty(), "a replaced key clears parked models");
    }

    #[tokio::test]
    async fn overwrite_from_external_source_keeps_revoked_accounts_revoked() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let imported = RouteCredentialRepository::create_tx_with_external_source(
            &mut tx,
            "claude",
            "api",
            "Revoked",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-old"}"#,
            "{}",
            "{}",
            Some(ExternalSourceRef {
                client: "cc-switch",
                source_id: "provider-1",
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        RouteCredentialRepository::update_status(&pool, &imported.id, "revoked")
            .await
            .unwrap();

        let mut tx = pool.begin().await.unwrap();
        RouteCredentialRepository::overwrite_from_external_source(
            &mut tx,
            &imported.id,
            "Revoked",
            r#"{"api_key":"sk-new"}"#,
            "{}",
            "{}",
            None,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let updated = RouteCredentialRepository::get(&pool, &imported.id)
            .await
            .unwrap();
        assert_eq!(updated.status, "revoked");
        assert!(updated.secret_payload_json.contains("sk-new"));
    }

    #[tokio::test]
    async fn create_tx_preserves_quota_allocates_order_and_obeys_rollback() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let config = r#"{"subscription_type":"team","primary_remain":11,"weekly_remain":22,"reset_primary":"2026-08-05T00:00:00Z","reset_weekly":"2026-08-12T00:00:00Z","quota_limit":100,"quota_used":67}"#;
        let direct = RouteCredentialRepository::create(
            &pool,
            "codex",
            "official",
            "Direct",
            Some("direct@example.com".to_string()),
            "ok",
            None,
            r#"{"access_token":"direct"}"#,
            config,
            "{}",
        )
        .await
        .unwrap();
        assert_eq!(direct.sort_order, 0);
        assert_eq!(direct.subscription_type.as_deref(), Some("team"));
        assert_eq!(direct.primary_remain, Some(11));
        assert_eq!(direct.weekly_remain, Some(22));
        assert_eq!(direct.quota_remaining, Some(11));

        let mut tx = pool.begin().await.unwrap();
        let first = RouteCredentialRepository::create_tx(
            &mut tx,
            "codex",
            "official",
            "Transactional one",
            Some("one@example.com".to_string()),
            "ok",
            None,
            r#"{"access_token":"one"}"#,
            config,
            "{}",
        )
        .await
        .unwrap();
        let second = RouteCredentialRepository::create_tx(
            &mut tx,
            "codex",
            "api",
            "Transactional two",
            None,
            "ok",
            None,
            r#"{"api_key":"two"}"#,
            r#"{"base_url":"https://example.com"}"#,
            "{}",
        )
        .await
        .unwrap();

        assert_eq!(first.sort_order, 1);
        assert_eq!(second.sort_order, 2);
        assert_eq!(first.subscription_type, direct.subscription_type);
        assert_eq!(first.primary_remain, direct.primary_remain);
        assert_eq!(first.weekly_remain, direct.weekly_remain);
        assert_eq!(first.reset_primary, direct.reset_primary);
        assert_eq!(first.reset_weekly, direct.reset_weekly);
        assert_eq!(first.quota_remaining, direct.quota_remaining);
        assert_eq!(first.quota_limit, direct.quota_limit);
        assert_eq!(first.quota_used, direct.quota_used);

        tx.rollback().await.unwrap();

        let remaining = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, direct.id);
    }

    #[tokio::test]
    async fn transfer_fingerprint_candidates_filter_and_sort_deterministically() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let codex_official = RouteCredentialRepository::create(
            &pool,
            "codex",
            "official",
            "Codex official",
            None,
            "ok",
            None,
            "{}",
            "{}",
            "{}",
        )
        .await
        .unwrap();
        let codex_api = create_api_credential(&pool, "codex", "Codex API").await;
        let claude_api = create_api_credential(&pool, "claude", "Claude API").await;
        let _grok_api = create_api_credential(&pool, "grok", "Grok API").await;

        let candidates = RouteCredentialRepository::list_transfer_fingerprint_candidates(
            &pool,
            &[
                "codex".to_string(),
                "claude".to_string(),
                "codex".to_string(),
            ],
        )
        .await
        .unwrap();
        let actual = candidates
            .iter()
            .map(|item| (item.platform.as_str(), item.kind.as_str(), item.id.as_str()))
            .collect::<Vec<_>>();
        // 统一账号池（G-P8 P4a）：四个账号都归属唯一池，grok 也进指纹候选。
        let mut expected = vec![
            ("codex", "official", codex_official.id.as_str()),
            ("codex", "api", codex_api.id.as_str()),
            ("codex", "api", claude_api.id.as_str()),
            ("codex", "api", _grok_api.id.as_str()),
        ];
        expected.sort_unstable();
        assert_eq!(actual, expected);

        let empty = RouteCredentialRepository::list_transfer_fingerprint_candidates(&pool, &[])
            .await
            .unwrap();
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn list_by_ids_deduplicates_and_filters_by_selection_context() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let pool_primary = create_api_credential(&pool, "codex", "Pool primary").await;
        let pool_created_old = create_api_credential(&pool, "codex", "Pool created old").await;
        let pool_tie_a = create_api_credential(&pool, "codex", "Pool tie A").await;
        let pool_tie_b = create_api_credential(&pool, "codex", "Pool tie B").await;
        let outside = create_api_credential(&pool, "codex", "Outside").await;
        let disabled_member = create_api_credential(&pool, "codex", "Disabled member").await;
        // 统一池后没有"别的平台"：other 账号留在池外，验证 InPool 过滤仍排除它。
        let other_platform = create_api_credential(&pool, "codex", "Outside selection").await;
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
            &pool,
            "codex",
            &[
                pool_primary.id.clone(),
                pool_created_old.id.clone(),
                pool_tie_a.id.clone(),
                pool_tie_b.id.clone(),
                disabled_member.id.clone(),
            ],
        )
        .await
        .unwrap();
        sqlx::query(
            "UPDATE route_pool_members SET enabled = 0, group_id = 'codex-out' WHERE platform = ? AND route_credential_id = ?",
        )
        .bind("codex")
        .bind(&disabled_member.id)
        .execute(&pool)
        .await
        .unwrap();

        for (id, sort_order, created_at) in [
            (&pool_primary.id, 0, "2026-08-04T00:00:00Z"),
            (&outside.id, 1, "2026-08-04T03:00:00Z"),
            (&disabled_member.id, 2, "2026-08-04T04:00:00Z"),
            (&pool_created_old.id, 10, "2026-08-04T01:00:00Z"),
            (&pool_tie_a.id, 10, "2026-08-04T02:00:00Z"),
            (&pool_tie_b.id, 10, "2026-08-04T02:00:00Z"),
        ] {
            sqlx::query(
                "UPDATE route_credentials SET sort_order = ?, created_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(sort_order)
            .bind(created_at)
            .bind(created_at)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }

        let mut all_ids = vec![
            outside.id.clone(),
            disabled_member.id.clone(),
            pool_primary.id.clone(),
            pool_created_old.id.clone(),
            pool_tie_b.id.clone(),
            other_platform.id.clone(),
            pool_tie_a.id.clone(),
            pool_tie_b.id.clone(),
            "missing".to_string(),
        ];
        all_ids.extend(std::iter::repeat(pool_tie_b.id.clone()).take(40_000));
        let in_pool = RouteCredentialRepository::list_by_ids(
            &pool,
            &all_ids,
            &RouteCredentialSelectionContext {
                group_id: None,
                group_ids: None,
                platform: "codex".to_string(),
                pool_scope: RouteCredentialPoolScope::InPool,
            },
        )
        .await
        .unwrap();
        let mut tied_ids = [pool_tie_a.id.as_str(), pool_tie_b.id.as_str()];
        tied_ids.sort_unstable();
        assert_eq!(
            in_pool
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                pool_primary.id.as_str(),
                tied_ids[0],
                tied_ids[1],
                pool_created_old.id.as_str(),
            ]
        );

        let out_of_pool = RouteCredentialRepository::list_by_ids(
            &pool,
            &all_ids,
            &RouteCredentialSelectionContext {
                group_id: None,
                group_ids: None,
                platform: "codex".to_string(),
                pool_scope: RouteCredentialPoolScope::OutOfPool,
            },
        )
        .await
        .unwrap();
        let out_ids = out_of_pool
            .iter()
            .map(|item| item.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            out_ids,
            std::collections::HashSet::from([
                outside.id.as_str(),
                disabled_member.id.as_str(),
                other_platform.id.as_str(),
            ])
        );
    }

    #[tokio::test]
    async fn list_by_ids_returns_empty_for_empty_input() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let rows = RouteCredentialRepository::list_by_ids(
            &pool,
            &[],
            &RouteCredentialSelectionContext {
                group_id: None,
                group_ids: None,
                platform: "codex".to_string(),
                pool_scope: RouteCredentialPoolScope::InPool,
            },
        )
        .await
        .unwrap();

        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn create_and_list_api_credential() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Demo API",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[]}"#,
            r#"{"auth_json":"{}","config_toml":""}"#,
        )
        .await
        .unwrap();
        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);
        assert_eq!(listed[0].kind, "api");
        assert_eq!(listed[0].request_count, 0);
        assert_eq!(listed[0].success_count, 0);
        assert_eq!(listed[0].failure_count, 0);
        assert_eq!(listed[0].success_rate, None);
    }

    #[tokio::test]
    async fn new_credentials_start_at_the_default_max_concurrency() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Default concurrency").await;

        assert_eq!(
            created.max_concurrency,
            DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY
        );

        let mut tx = pool.begin().await.unwrap();
        let transactional = RouteCredentialRepository::create_tx(
            &mut tx,
            "codex",
            "api",
            "Transactional concurrency",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com"}"#,
            "{}",
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(
            transactional.max_concurrency,
            DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY
        );
    }

    #[tokio::test]
    async fn set_statuses_updates_all_selected_accounts_atomically() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let first = create_api_credential(&pool, "codex", "First").await;
        let second = create_api_credential(&pool, "codex", "Second").await;
        let third = create_api_credential(&pool, "codex", "Third").await;

        RouteCredentialRepository::set_statuses(
            &pool,
            &[first.id.clone(), second.id.clone(), first.id.clone()],
            "paused",
        )
        .await
        .unwrap();

        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|credential| (credential.id.as_str(), credential.status.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (first.id.as_str(), "paused"),
                (second.id.as_str(), "paused"),
                (third.id.as_str(), "ok"),
            ]
        );

        let empty_error = RouteCredentialRepository::set_statuses(&pool, &[], "ok")
            .await
            .expect_err("empty selection");
        assert!(matches!(
            empty_error,
            AppError::Validation {
                code: "validation.route_credential_selection_empty",
                ..
            }
        ));

        let invalid_status_error =
            RouteCredentialRepository::set_statuses(&pool, &[first.id.clone()], "invalid")
                .await
                .expect_err("invalid status");
        assert!(matches!(
            invalid_status_error,
            AppError::Validation {
                code: "validation.route_credential_status",
                ..
            }
        ));

        let missing_error = RouteCredentialRepository::set_statuses(
            &pool,
            &[first.id.clone(), "missing".to_string()],
            "error",
        )
        .await
        .expect_err("missing account");
        assert!(matches!(
            missing_error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));

        let unchanged = RouteCredentialRepository::get(&pool, &first.id)
            .await
            .unwrap();
        assert_eq!(unchanged.status, "paused");
    }

    #[tokio::test]
    async fn list_includes_request_success_statistics() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Demo API",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[]}"#,
            r#"{}"#,
        )
        .await
        .unwrap();
        for success in [true, true, false] {
            crate::database::repositories::route_pool_repository::RoutePoolRepository::insert_usage_event(
                &pool,
                &created.id,
                "route_proxy",
                "request",
                1,
                "count",
                &serde_json::json!({"success": success}).to_string(),
            )
            .await
            .unwrap();
        }
        let listed = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(listed[0].request_count, 3);
        assert_eq!(listed[0].success_count, 2);
        assert_eq!(listed[0].failure_count, 1);
        assert!((listed[0].success_rate.unwrap() - (200.0 / 3.0)).abs() < 0.01);
    }

    #[tokio::test]
    async fn page_filters_pool_scope_and_clamps_empty_or_oversized_pages() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let first = create_api_credential(&pool, "codex", "First").await;
        let second = create_api_credential(&pool, "codex", "Second").await;
        let outside = create_api_credential(&pool, "codex", "Outside").await;
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
            &pool,
            "codex",
            &[first.id.clone(), second.id.clone()],
        )
        .await
        .unwrap();

        let in_pool = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 1, RouteCredentialPoolScope::InPool),
        )
        .await
        .unwrap();
        assert_eq!(in_pool.total, 2);
        assert_eq!(in_pool.page, 1);
        assert_eq!(in_pool.page_count, 1);
        assert_eq!(
            in_pool
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![first.id.as_str(), second.id.as_str()]
        );

        let out_of_pool = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 99, RouteCredentialPoolScope::OutOfPool),
        )
        .await
        .unwrap();
        assert_eq!(out_of_pool.total, 1);
        assert_eq!(out_of_pool.page, 1);
        assert_eq!(out_of_pool.items[0].id, outside.id);

        let empty = RouteCredentialRepository::page(
            &pool,
            page_request("claude", 5, RouteCredentialPoolScope::InPool),
        )
        .await
        .unwrap();
        assert_eq!(empty.total, 0);
        assert_eq!(empty.page, 1);
        assert_eq!(empty.page_count, 1);
        assert!(empty.items.is_empty());
        assert!(empty.previous_page_account_id.is_none());
        assert!(empty.next_page_account_id.is_none());
    }

    #[tokio::test]
    async fn archive_scope_hides_active_views_preserves_pool_membership_and_restores() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let in_pool = create_api_credential(&pool, "codex", "In pool").await;
        let out_of_pool = create_api_credential(&pool, "codex", "Out of pool").await;
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
            &pool,
            "codex",
            std::slice::from_ref(&in_pool.id),
        )
        .await
        .unwrap();

        RouteCredentialRepository::set_archived(
            &pool,
            &[
                in_pool.id.clone(),
                out_of_pool.id.clone(),
                in_pool.id.clone(),
            ],
            true,
        )
        .await
        .unwrap();

        assert_eq!(
            RouteCredentialRepository::page(
                &pool,
                page_request("codex", 1, RouteCredentialPoolScope::InPool),
            )
            .await
            .unwrap()
            .total,
            0
        );
        assert_eq!(
            RouteCredentialRepository::page(
                &pool,
                page_request("codex", 1, RouteCredentialPoolScope::OutOfPool),
            )
            .await
            .unwrap()
            .total,
            0
        );
        let archived = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 1, RouteCredentialPoolScope::Archived),
        )
        .await
        .unwrap();
        assert_eq!(archived.total, 2);
        assert!(archived.items.iter().all(|item| item.archived_at.is_some()));

        let member_ids = crate::database::repositories::route_pool_repository::RoutePoolRepository::list_member_ids(
            &pool,
            "codex",
        )
        .await
        .unwrap();
        assert_eq!(member_ids, vec![in_pool.id.clone()]);
        assert!(RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap()
            .is_empty());

        let empty_error = RouteCredentialRepository::set_archived(&pool, &[], true)
            .await
            .unwrap_err();
        assert!(matches!(
            empty_error,
            AppError::Validation {
                code: "validation.route_credential_selection_empty",
                ..
            }
        ));

        let missing_error = RouteCredentialRepository::set_archived(
            &pool,
            &[out_of_pool.id.clone(), "missing".to_string()],
            true,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            missing_error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));
        assert!(RouteCredentialRepository::get(&pool, &out_of_pool.id)
            .await
            .unwrap()
            .archived_at
            .is_some());

        RouteCredentialRepository::set_archived(
            &pool,
            &[in_pool.id.clone(), out_of_pool.id.clone()],
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            RouteCredentialRepository::page(
                &pool,
                page_request("codex", 1, RouteCredentialPoolScope::InPool),
            )
            .await
            .unwrap()
            .total,
            1
        );
        assert_eq!(
            RouteCredentialRepository::page(
                &pool,
                page_request("codex", 1, RouteCredentialPoolScope::OutOfPool),
            )
            .await
            .unwrap()
            .total,
            1
        );
        assert_eq!(
            RouteCredentialRepository::page(
                &pool,
                page_request("codex", 1, RouteCredentialPoolScope::Archived),
            )
            .await
            .unwrap()
            .total,
            0
        );
    }

    #[tokio::test]
    async fn reorder_in_pool_across_page_boundary_preserves_out_of_pool_slots() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut credentials = Vec::new();
        for index in 0..23 {
            credentials
                .push(create_api_credential(&pool, "codex", &format!("Account {index:02}")).await);
        }
        let outside_id = credentials[1].id.clone();
        let member_ids = credentials
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 1)
            .map(|(_, credential)| credential.id.clone())
            .collect::<Vec<_>>();
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
            &pool,
            "codex",
            &member_ids,
        )
        .await
        .unwrap();

        let first_page = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 1, RouteCredentialPoolScope::InPool),
        )
        .await
        .unwrap();
        let second_page = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 2, RouteCredentialPoolScope::InPool),
        )
        .await
        .unwrap();
        assert_eq!(first_page.total, 22);
        assert_eq!(
            first_page.next_page_account_id.as_deref(),
            Some(member_ids[20].as_str())
        );
        assert_eq!(
            second_page.previous_page_account_id.as_deref(),
            Some(member_ids[19].as_str())
        );

        let reordered_page = RouteCredentialRepository::reorder(
            &pool,
            ReorderRouteCredentialInput {
                group_id: None,
                platform: "codex".to_string(),
                moved_account_id: member_ids[20].clone(),
                previous_account_id: Some(member_ids[18].clone()),
                next_account_id: Some(member_ids[19].clone()),
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::InPool,
                page_size: 20,
                capability: None,
            keyword: None,
            provider: None,
            kind: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(reordered_page.page, 1);
        assert_eq!(reordered_page.items[19].id, member_ids[20]);

        let all = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(all[1].id, outside_id);
        let second_page_after = RouteCredentialRepository::page(
            &pool,
            page_request("codex", 2, RouteCredentialPoolScope::InPool),
        )
        .await
        .unwrap();
        assert_eq!(
            second_page_after.previous_page_account_id.as_deref(),
            Some(member_ids[20].as_str())
        );
        assert_eq!(
            second_page_after
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![member_ids[19].as_str(), member_ids[21].as_str()]
        );
    }

    #[tokio::test]
    async fn reorder_accepts_a_drop_onto_the_first_slot() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut ids = Vec::new();
        for index in 0..3 {
            ids.push(
                create_api_credential(&pool, "codex", &format!("Account {index}"))
                    .await
                    .id,
            );
        }

        // Dragging the last row to the top sends no previous neighbor, which the
        // adjacency check used to compare against `remaining[0]` and reject.
        let reordered_page = RouteCredentialRepository::reorder(
            &pool,
            ReorderRouteCredentialInput {
                group_id: None,
                platform: "codex".to_string(),
                moved_account_id: ids[2].clone(),
                previous_account_id: None,
                next_account_id: Some(ids[0].clone()),
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::OutOfPool,
                page_size: 20,
                capability: None,
            keyword: None,
            provider: None,
            kind: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(
            reordered_page
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![ids[2].as_str(), ids[0].as_str(), ids[1].as_str()]
        );
    }

    #[tokio::test]
    async fn reorder_rejects_a_first_slot_drop_with_a_stale_next_neighbor() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut ids = Vec::new();
        for index in 0..3 {
            ids.push(
                create_api_credential(&pool, "codex", &format!("Account {index}"))
                    .await
                    .id,
            );
        }

        // Only the real head may pair with an absent previous neighbor; the
        // adjacency check still has to catch a stale middle row.
        let error = RouteCredentialRepository::reorder(
            &pool,
            ReorderRouteCredentialInput {
                group_id: None,
                platform: "codex".to_string(),
                moved_account_id: ids[2].clone(),
                previous_account_id: None,
                next_account_id: Some(ids[1].clone()),
                filters: Vec::new(),
                pool_scope: RouteCredentialPoolScope::OutOfPool,
                page_size: 20,
                capability: None,
            keyword: None,
            provider: None,
            kind: None,
            },
        )
        .await
        .unwrap_err();
        assert!(
            matches!(&error, AppError::Validation { code, .. } if *code == "validation.route_credential_reorder"),
            "unexpected error: {error:?}"
        );

        let all = RouteCredentialRepository::list_by_platform(&pool, "codex")
            .await
            .unwrap();
        assert_eq!(
            all.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec![ids[0].as_str(), ids[1].as_str(), ids[2].as_str()]
        );
    }

    #[tokio::test]
    async fn create_persists_quota_columns_from_config_json() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "grok",
            "official",
            "Grok Free",
            Some("free@example.com".to_string()),
            "ok",
            None,
            r#"{"access_token":"at"}"#,
            r#"{"subscription_type":"free","primary_remain":0,"weekly_remain":12,"reset_primary":"2026-07-22T00:00:00Z","reset_weekly":"2026-07-28T00:00:00Z","quota_limit":1000000,"quota_used":1177205}"#,
            r#"{"auth_json":"{}","config_toml":""}"#,
        )
        .await
        .unwrap();
        assert_eq!(created.subscription_type.as_deref(), Some("free"));
        assert_eq!(created.primary_remain, Some(0));
        assert_eq!(created.weekly_remain, Some(12));
        assert_eq!(
            created.reset_primary.as_deref(),
            Some("2026-07-22T00:00:00Z")
        );
        assert_eq!(
            created.reset_weekly.as_deref(),
            Some("2026-07-28T00:00:00Z")
        );
        assert_eq!(created.quota_remaining, Some(0));
        assert_eq!(created.quota_limit, Some(1_000_000));
        assert_eq!(created.quota_used, Some(1_177_205));
        assert_eq!(
            created.quota_updated_at.as_deref(),
            Some("2026-07-28T00:00:00Z")
        );
    }

    #[tokio::test]
    async fn transient_failure_state_uses_backoff_and_clears() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Retry API",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[],"failure_policy":{"cooldown_enabled":true,"cooldown_seconds":30}}"#,
            "{}",
        )
        .await
        .unwrap();

        let before_first = Utc::now();
        let first = RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            &"x".repeat(600),
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();
        assert_eq!(first.failure_count, 1);
        // Every trigger uses the same configured cooldown, so the very first
        // failure already parks the account instead of only counting it.
        assert_eq!(first.next_retry_at, first.cooldown_until);
        assert_cooldown_within(&first, before_first, 30);

        let before_second = Utc::now();
        let second = RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            "temporary",
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();
        assert_eq!(second.failure_count, 2);
        assert_cooldown_within(&second, before_second, 30);

        let before_third = Utc::now();
        let third = RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "upstream",
            "temporary",
            Some(br#"{"error":{"message":"bad key"}}"#),
            FailureScope::Account,
        )
        .await
        .unwrap();
        assert_eq!(third.failure_count, 3);
        assert_eq!(third.next_retry_at, third.cooldown_until);
        // The old schedule jumped to 10 minutes here; a repeated failure must
        // not stretch beyond the configured window any more.
        assert_cooldown_within(&third, before_third, 30);

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.transient_failure_count, 3);
        assert_eq!(stored.last_failure_kind.as_deref(), Some("upstream"));
        assert_eq!(stored.last_failure_message.as_deref(), Some("temporary"));
        assert_eq!(
            stored.last_failure_response_json.as_deref(),
            Some(r#"{"error":{"message":"bad key"}}"#)
        );

        RouteCredentialRepository::clear_transient_failure(&pool, &created.id, None)
            .await
            .unwrap();
        let cleared = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(cleared.transient_failure_count, 0);
        assert!(cleared.next_retry_at.is_none());
        assert!(cleared.cooldown_until.is_none());
        assert!(cleared.last_failure_kind.is_none());
        assert!(cleared.last_failure_message.is_none());
        assert!(cleared.last_failure_response_json.is_none());
    }

    /// The proxy calls this after every successful request and announces a
    /// status change whenever it reports one. Only the request that actually
    /// revived the account may do so: otherwise the account screen reloads its
    /// whole list, plus the config-write staleness check, once per request.
    #[tokio::test]
    async fn clearing_reports_a_change_only_for_an_account_that_had_failed() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Quiet Success").await;

        assert!(
            !RouteCredentialRepository::clear_transient_failure(&pool, &created.id, None)
                .await
                .unwrap(),
            "a healthy account has nothing to clear"
        );
        // The row must not even be touched: `updated_at` moving is what a status
        // change looks like to everything downstream.
        let untouched = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(untouched.updated_at, created.updated_at);

        RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            "temporary",
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();

        assert!(
            RouteCredentialRepository::clear_transient_failure(&pool, &created.id, None)
                .await
                .unwrap(),
            "the success that ends a cooldown is a real status change"
        );
        assert!(
            !RouteCredentialRepository::clear_transient_failure(&pool, &created.id, None)
                .await
                .unwrap(),
            "the next success has nothing left to clear"
        );
    }

    #[tokio::test]
    async fn clearing_an_unknown_account_still_fails() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let error = RouteCredentialRepository::clear_transient_failure(&pool, "missing", None)
            .await
            .expect_err("an unknown id is not just 'nothing to clear'");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));
    }

    /// A cooldown deadline is "correct" when it lands inside the configured
    /// window measured from just before the call, allowing for clock movement
    /// during the write.
    fn assert_cooldown_within(state: &RetryState, started: DateTime<Utc>, seconds: i64) {
        let cooldown_until = state
            .cooldown_until
            .as_deref()
            .expect("cooldown deadline is set");
        let deadline = DateTime::parse_from_rfc3339(cooldown_until)
            .expect("cooldown deadline parses")
            .with_timezone(&Utc);
        let elapsed = (deadline - started).num_milliseconds();
        assert!(
            elapsed > (seconds - 1) * 1_000 && elapsed <= (seconds + 5) * 1_000,
            "cooldown {cooldown_until} should be about {seconds}s after {started}, got {elapsed}ms"
        );
    }

    #[tokio::test]
    async fn v2_policy_health_actions_override_stale_flags_and_respect_passthrough() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        for (mode, enabled, recorded) in [
            ("process", true, true),
            ("process", false, false),
            ("passthrough", true, false),
        ] {
            let config = serde_json::json!({
                "base_url": "https://example.com",
                "failure_policy": {"cooldown_enabled": false, "error_status_enabled": true},
                "pipeline": {
                    "version": 2,
                    "request": {"mode":"process", "chain":[]},
                    "response": {"mode":"process", "chain":[]},
                    "recovery": {"mode":mode, "chain":[{
                        "id":"builtin.recovery.accountHealth", "enabled":enabled,
                        "config":{"cooldown_enabled":true, "cooldown_seconds":35,
                                  "error_status_enabled":false, "semantic_error_threshold":2}
                    }]}
                }
            });
            let created = create_api_credential_with_config(
                &pool,
                "codex",
                &format!("Health {mode} {enabled}"),
                &config.to_string(),
            )
            .await;
            let started = Utc::now();
            let state = RouteCredentialRepository::record_transient_failure(
                &pool,
                &created.id,
                "transport",
                "temporary",
                None,
                FailureScope::Account,
            )
            .await
            .unwrap();
            assert_eq!(state.failure_count, i64::from(recorded));
            if recorded {
                assert_cooldown_within(&state, started, 35);
            } else {
                assert!(state.cooldown_until.is_none());
            }
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                Some(400),
                1,
                "permanent",
                None,
            )
            .await
            .unwrap();
            let stored = RouteCredentialRepository::get(&pool, &created.id)
                .await
                .unwrap();
            assert_eq!(stored.status, "ok");
            RouteCredentialRepository::record_quota_exhaustion_failure(
                &pool,
                &created.id,
                Some(429),
                "quota exhausted",
                None,
            )
            .await
            .unwrap();
            let stored = RouteCredentialRepository::get(&pool, &created.id)
                .await
                .unwrap();
            assert_eq!(stored.status, "ok");
        }
    }

    #[tokio::test]
    async fn transient_failure_cooldown_defaults_to_ten_seconds() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Default Cooldown",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","failure_policy":{"cooldown_enabled":true}}"#,
            "{}",
        )
        .await
        .unwrap();

        let started = Utc::now();
        let state = RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            "temporary",
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();

        assert_eq!(state.failure_count, 1);
        assert_cooldown_within(&state, started, 10);
    }

    #[tokio::test]
    async fn transient_failure_skips_backoff_when_cooldown_is_disabled_by_default() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "No Cooldown").await;

        for expected in 1..=3 {
            let state = RouteCredentialRepository::record_transient_failure(
                &pool,
                &created.id,
                "transport",
                "temporary",
                None,
                FailureScope::Account,
            )
            .await
            .unwrap();
            assert_eq!(state.failure_count, expected);
            assert!(state.next_retry_at.is_none());
            assert!(state.cooldown_until.is_none());
        }

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.transient_failure_count, 3);
        assert!(stored.next_retry_at.is_none());
        assert!(stored.cooldown_until.is_none());
        assert_eq!(stored.last_failure_message.as_deref(), Some("temporary"));
    }

    #[tokio::test]
    async fn a_model_scoped_failure_leaves_an_existing_account_cooldown_alone() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Keeps Account Backoff",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","failure_policy":{"cooldown_enabled":true}}"#,
            "{}",
        )
        .await
        .unwrap();

        RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            "temporary",
            None,
            FailureScope::Account,
        )
        .await
        .unwrap();
        let parked = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        let account_cooldown = parked.cooldown_until.clone().expect("account cooldown");

        // One of two models fails, so this does not escalate. The account is
        // still inside the backoff the transport failure just bought it, and
        // erasing that would put it straight back into rotation.
        let siblings = vec!["upstream-a".to_string(), "upstream-b".to_string()];
        RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "upstream_status",
            "upstream returned 429",
            None,
            FailureScope::Model {
                key: "upstream-a",
                siblings: &siblings,
            },
        )
        .await
        .unwrap();

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(
            stored.cooldown_until.as_deref(),
            Some(account_cooldown.as_str())
        );
        assert_eq!(
            stored.next_retry_at.as_deref(),
            Some(account_cooldown.as_str())
        );
        assert_eq!(stored.transient_failure_count, 2);
    }

    #[tokio::test]
    async fn semantic_failure_keeps_status_ok_but_counts_streak_when_error_status_disabled() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "No Error Flag",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[],"failure_policy":{"retry_count":2,"retry_interval_ms":200,"semantic_error_threshold":2,"error_status_enabled":false}}"#,
            "{}",
        )
        .await
        .unwrap();

        for _ in 0..4 {
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                Some(400),
                2,
                "permanent",
                None,
            )
            .await
            .unwrap();
        }

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.status, "ok");
        // The streak still accrues, so re-enabling the toggle judges real history.
        let streak_count: i64 = sqlx::query_scalar(
            "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak_count, 2);
    }

    #[tokio::test]
    async fn semantic_failure_requires_ten_matching_errors_before_marking_account_error() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Semantic retry API").await;

        for expected_count in 1..10 {
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                None,
                10,
                "Upstream rejected this request",
                Some(br#"{"error":{"message":"Upstream rejected this request"}}"#),
            )
            .await
            .unwrap();

            let stored = RouteCredentialRepository::get(&pool, &created.id)
                .await
                .unwrap();
            assert_eq!(stored.status, "ok");
            let streak_count: i64 = sqlx::query_scalar(
                "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
            )
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(streak_count, expected_count);
        }

        RouteCredentialRepository::record_semantic_failure_with_status(
            &pool,
            &created.id,
            None,
            10,
            "Upstream rejected this request",
            Some(br#"{"error":{"message":"Upstream rejected this request"}}"#),
        )
        .await
        .unwrap();

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.status, "error");
        let streak_count: i64 = sqlx::query_scalar(
            "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak_count, 10);
    }

    #[tokio::test]
    async fn semantic_failure_counter_resets_when_the_error_changes() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Semantic reset API").await;

        for _ in 0..9 {
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                None,
                10,
                "First upstream error",
                None,
            )
            .await
            .unwrap();
        }

        RouteCredentialRepository::record_semantic_failure_with_status(
            &pool,
            &created.id,
            None,
            10,
            "Second upstream error",
            None,
        )
        .await
        .unwrap();

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.status, "ok");
        let streak_count: i64 = sqlx::query_scalar(
            "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak_count, 1);
        assert_eq!(
            stored.last_failure_message.as_deref(),
            Some("Second upstream error")
        );
    }

    #[tokio::test]
    async fn restoring_an_account_to_ok_clears_its_semantic_failure_streak() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Semantic restore API").await;

        for _ in 0..10 {
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                None,
                10,
                "Upstream rejected this request",
                None,
            )
            .await
            .unwrap();
        }
        RouteCredentialRepository::set_statuses(&pool, &[created.id.clone()], "ok")
            .await
            .unwrap();

        RouteCredentialRepository::record_semantic_failure_with_status(
            &pool,
            &created.id,
            None,
            10,
            "Upstream rejected this request",
            None,
        )
        .await
        .unwrap();

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .unwrap();
        assert_eq!(stored.status, "ok");
        let streak_count: i64 = sqlx::query_scalar(
            "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak_count, 1);
    }

    #[tokio::test]
    async fn updating_an_account_to_ok_clears_semantic_streak_without_reordering_it() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Semantic update API").await;

        RouteCredentialRepository::record_semantic_failure_with_status(
            &pool,
            &created.id,
            None,
            10,
            "Upstream rejected this request",
            None,
        )
        .await
        .unwrap();

        let updated = RouteCredentialRepository::update(
            &pool,
            &created.id,
            &UpdateRouteCredentialInput {
                provider: None,
                display_name: "Updated semantic API".to_string(),
                email: Some("updated@example.com".to_string()),
                status: "ok".to_string(),
                route_priority: 5,
                max_concurrency: 3,
                secret_payload_json: created.secret_payload_json.clone(),
                config_json: created.config_json.clone(),
                preview_json: created.preview_json.clone(),
            },
        )
        .await
        .unwrap();

        assert_eq!(updated.display_name, "Updated semantic API");
        assert_eq!(updated.email.as_deref(), Some("updated@example.com"));
        assert_eq!(updated.status, "ok");
        assert_eq!(updated.route_priority, 5);
        assert_eq!(updated.max_concurrency, 3);
        let streak_count: i64 = sqlx::query_scalar(
            "SELECT semantic_failure_streak_count FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak_count, 0);
    }

    #[tokio::test]
    async fn semantic_failure_uses_the_account_specific_error_threshold() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Custom threshold API").await;

        for _ in 0..2 {
            RouteCredentialRepository::record_semantic_failure_with_status(
                &pool,
                &created.id,
                Some(400),
                3,
                "Unsupported model",
                None,
            )
            .await
            .unwrap();
        }
        assert_eq!(
            RouteCredentialRepository::get(&pool, &created.id)
                .await
                .unwrap()
                .status,
            "ok"
        );

        RouteCredentialRepository::record_semantic_failure_with_status(
            &pool,
            &created.id,
            Some(400),
            3,
            "Unsupported model",
            None,
        )
        .await
        .unwrap();

        assert_eq!(
            RouteCredentialRepository::get(&pool, &created.id)
                .await
                .unwrap()
                .status,
            "error"
        );
    }

    #[test]
    fn quota_columns_from_config_json_reads_values() {
        let quota = quota_columns_from_config_json(
            r#"{"subscription_type":"free","primary_remain":0,"weekly_remain":12,"reset_primary":"2026-07-22T00:00:00Z","reset_weekly":"2026-07-28T00:00:00Z","quota_limit":1000000,"quota_used":1177205}"#,
        );
        assert_eq!(quota.subscription_type.as_deref(), Some("free"));
        assert_eq!(quota.primary_remain, Some(0));
        assert_eq!(quota.weekly_remain, Some(12));
        assert_eq!(quota.reset_primary.as_deref(), Some("2026-07-22T00:00:00Z"));
        assert_eq!(quota.reset_weekly.as_deref(), Some("2026-07-28T00:00:00Z"));
        assert_eq!(quota.quota_remaining, Some(0));
        assert_eq!(quota.quota_limit, Some(1_000_000));
        assert_eq!(quota.quota_used, Some(1_177_205));
        assert_eq!(
            quota.quota_updated_at.as_deref(),
            Some("2026-07-28T00:00:00Z")
        );
    }

    #[test]
    fn quota_columns_from_config_json_falls_back_to_legacy_remaining() {
        let quota = quota_columns_from_config_json(
            r#"{"subscription_type":"free","quota_remaining":3,"quota_updated_at":"2026-07-22T00:00:00Z"}"#,
        );
        assert_eq!(quota.primary_remain, Some(3));
        assert_eq!(quota.quota_remaining, Some(3));
        assert_eq!(quota.reset_primary.as_deref(), Some("2026-07-22T00:00:00Z"));
    }

    #[tokio::test]
    async fn reactivating_an_account_keeps_paused_models_paused() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Reactivate").await;

        let mut conn = pool.acquire().await.expect("conn");
        RouteCredentialModelRepository::record_transient_failure(
            &mut conn,
            &created.id,
            "auto-parked",
            "upstream_status",
            "boom",
            None,
            Some(600),
            Some(429),
            10,
            true,
        )
        .await
        .expect("park");
        drop(conn);
        RouteCredentialModelRepository::set_status(&pool, &created.id, "held", "paused")
            .await
            .expect("pause");

        RouteCredentialRepository::reactivate_credential(&pool, &created.id)
            .await
            .expect("reactivate");

        let states = RouteCredentialModelRepository::list_for_credentials(&pool, &[created.id])
            .await
            .expect("states");
        // Scheduled recovery clears what automation parked, never what the user did.
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].model_key, "held");
    }

    #[tokio::test]
    async fn recovery_candidates_flag_accounts_whose_only_problem_is_a_model() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Model only").await;

        let candidates = RouteCredentialRepository::list_recovery_candidates(&pool)
            .await
            .expect("candidates");
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].has_model_failures, 0);

        // A paused model is the user's decision, not something to recover from.
        RouteCredentialModelRepository::set_status(&pool, &created.id, "held", "paused")
            .await
            .expect("pause");
        let candidates = RouteCredentialRepository::list_recovery_candidates(&pool)
            .await
            .expect("candidates");
        assert_eq!(candidates[0].has_model_failures, 0);

        let mut conn = pool.acquire().await.expect("conn");
        RouteCredentialModelRepository::record_transient_failure(
            &mut conn,
            &created.id,
            "auto-parked",
            "upstream_status",
            "boom",
            None,
            Some(600),
            Some(429),
            10,
            true,
        )
        .await
        .expect("park");
        drop(conn);

        let candidates = RouteCredentialRepository::list_recovery_candidates(&pool)
            .await
            .expect("candidates");
        assert_eq!(candidates[0].has_model_failures, 1);
    }

    #[tokio::test]
    async fn setting_a_cooldown_moves_both_timestamps_and_keeps_the_failure_record() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Cooldown").await;
        RouteCredentialRepository::record_transient_failure(
            &pool,
            &created.id,
            "transport",
            "connection reset",
            None,
            FailureScope::Account,
        )
        .await
        .expect("record failure");

        RouteCredentialRepository::set_cooldown_until(
            &pool,
            &created.id,
            Some("2099-01-01T00:00:00+00:00"),
        )
        .await
        .expect("set cooldown");

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .expect("row");
        // Selection reads the later of the two, so a caller that moved only one
        // would leave the account parked by the stale column.
        assert_eq!(
            stored.next_retry_at.as_deref(),
            Some("2099-01-01T00:00:00+00:00")
        );
        assert_eq!(
            stored.cooldown_until.as_deref(),
            Some("2099-01-01T00:00:00+00:00")
        );
        // Waiting less is a scheduling call, not proof the account is healthy.
        assert_eq!(stored.transient_failure_count, 1);
        assert_eq!(stored.last_failure_kind.as_deref(), Some("transport"));
    }

    #[tokio::test]
    async fn lifting_a_cooldown_clears_both_timestamps_without_touching_the_count() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Lift").await;
        sqlx::query(
            "UPDATE route_credentials
             SET transient_failure_count = 3, next_retry_at = ?, cooldown_until = ?
             WHERE id = ?",
        )
        .bind("2099-01-01T00:00:00+00:00")
        .bind("2099-01-01T00:00:00+00:00")
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();

        RouteCredentialRepository::set_cooldown_until(&pool, &created.id, None)
            .await
            .expect("lift cooldown");

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .expect("row");
        assert!(stored.next_retry_at.is_none());
        assert!(stored.cooldown_until.is_none());
        assert_eq!(stored.transient_failure_count, 3);
    }

    #[tokio::test]
    async fn content_rejection_records_only_last_failure_fields() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Content hint").await;

        sqlx::query(
            "UPDATE route_credentials
             SET transient_failure_count = 4,
                 semantic_failure_streak_count = 7,
                 semantic_failure_streak_fingerprint = 'keep-me'
             WHERE id = ?",
        )
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();

        RouteCredentialRepository::record_content_rejection(
            &pool,
            &created.id,
            "sensitive words detected (request id: test)",
            Some(br#"{"error":{"code":"sensitive_words_detected"}}"#),
        )
        .await
        .expect("record content rejection");

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .expect("row");
        assert_eq!(stored.status, "ok");
        assert_eq!(stored.transient_failure_count, 4);
        assert!(stored.next_retry_at.is_none());
        assert!(stored.cooldown_until.is_none());
        assert_eq!(
            stored.last_failure_kind.as_deref(),
            Some("content_rejected")
        );
        assert_eq!(
            stored.last_failure_message.as_deref(),
            Some("sensitive words detected (request id: test)")
        );
        assert_eq!(
            stored.last_failure_response_json.as_deref(),
            Some(r#"{"error":{"code":"sensitive_words_detected"}}"#)
        );

        let streak: (i64, Option<String>) = sqlx::query_as(
            "SELECT semantic_failure_streak_count, semantic_failure_streak_fingerprint
             FROM route_credentials WHERE id = ?",
        )
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(streak, (7, Some("keep-me".to_string())));
    }

    #[tokio::test]
    async fn content_rejection_does_not_overwrite_an_active_failure() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let created = create_api_credential(&pool, "codex", "Cooling").await;
        let future = "2099-01-01T00:00:00+00:00";
        sqlx::query(
            "UPDATE route_credentials
             SET transient_failure_count = 2, next_retry_at = ?, cooldown_until = ?,
                 last_failure_kind = 'transport', last_failure_message = 'connection reset',
                 last_failure_response_json = '{\"error\":\"keep\"}'
             WHERE id = ?",
        )
        .bind(future)
        .bind(future)
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();

        RouteCredentialRepository::record_content_rejection(
            &pool,
            &created.id,
            "sensitive words detected",
            Some(br#"{"error":{"code":"sensitive_words_detected"}}"#),
        )
        .await
        .expect("preserve active failure");

        let stored = RouteCredentialRepository::get(&pool, &created.id)
            .await
            .expect("row");
        assert_eq!(stored.cooldown_until.as_deref(), Some(future));
        assert_eq!(stored.last_failure_kind.as_deref(), Some("transport"));
        assert_eq!(
            stored.last_failure_message.as_deref(),
            Some("connection reset")
        );
    }

    #[tokio::test]
    async fn content_rejection_on_a_missing_account_is_a_validation_error() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let error = RouteCredentialRepository::record_content_rejection(
            &pool,
            "missing",
            "sensitive words detected",
            None,
        )
        .await
        .expect_err("missing account");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn setting_a_cooldown_on_a_missing_account_is_a_validation_error() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();

        let error = RouteCredentialRepository::set_cooldown_until(&pool, "nope", None)
            .await
            .expect_err("missing account");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));
    }
}
