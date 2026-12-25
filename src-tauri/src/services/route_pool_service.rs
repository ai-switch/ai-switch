use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::database::repositories::route_pool_repository::{RoutePoolRepository, UNIFIED_POOL_PLATFORM};
use crate::database::repositories::CLAUDE_BACKUP_GROUP_IDS;
use crate::error::AppError;
use crate::models::platform::{PlatformId, PlatformOperation};
use crate::models::route_pool::{
    CreateRoutePoolGroupInput, DeleteRoutePoolGroupInput, RoutePoolRouteOutcome,
    RoutePoolRouteRequest, RoutePoolState, SetRoutePoolBaselineModelsInput,
    SetRoutePoolGroupMembersInput, SetRoutePoolMembersInput, SetRoutePoolModelModeInput,
    UpdateRoutePoolGroupInput,
};
use crate::services::platform_capability_service::PlatformCapabilityService;
use crate::services::route_credential_activity::RouteCredentialActivityRegistry;
use crate::services::route_pool_baseline_models::default_models;
use crate::services::route_pool_model_mode::PoolModelMode;
use chrono::DateTime;
use sqlx::SqlitePool;
use std::collections::{BTreeMap, HashSet};

pub struct RoutePoolService;

const DEFAULT_REQUEST_PAGE: i64 = 1;
const DEFAULT_REQUEST_PAGE_SIZE: i64 = 20;
const MAX_REQUEST_PAGE_SIZE: i64 = 100;

impl RoutePoolService {
    pub async fn get(
        pool: &SqlitePool,
        platform: String,
        since: Option<String>,
        request_page: Option<i64>,
        request_page_size: Option<i64>,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let since = normalize_since(since)?;
        let pagination = normalize_request_pagination(request_page, request_page_size);
        Self::state(
            pool,
            platform.as_str(),
            since.as_deref(),
            pagination.page,
            pagination.page_size,
        )
        .await
    }

    pub async fn get_for_group(
        pool: &SqlitePool,
        platform: String,
        group_id: Option<String>,
        since: Option<String>,
        request_page: Option<i64>,
        request_page_size: Option<i64>,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = normalize_optional_id(group_id);
        let since = normalize_since(since)?;
        let pagination = normalize_request_pagination(request_page, request_page_size);
        Self::state_for_group(
            pool,
            platform.as_str(),
            group_id.as_deref(),
            since.as_deref(),
            pagination.page,
            pagination.page_size,
        )
        .await
    }

    pub async fn create_group(
        pool: &SqlitePool,
        input: CreateRoutePoolGroupInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let name = normalize_group_name(&input.name)?;
        Self::ensure_group_name_is_available(pool, platform.as_str(), &name, None).await?;
        let group_id =
            RoutePoolRepository::create_group(pool, platform.as_str(), &name, input.is_internal)
                .await?;
        Self::state_for_group(
            pool,
            platform.as_str(),
            Some(&group_id),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    pub async fn update_group(
        pool: &SqlitePool,
        input: UpdateRoutePoolGroupInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = normalize_group_id(&input.id)?;
        let name = match input.name {
            Some(value) => Some(normalize_group_name(&value)?),
            None => None,
        };
        if let Some(name) = &name {
            Self::ensure_group_name_is_available(pool, platform.as_str(), name, Some(&group_id))
                .await?;
        }
        RoutePoolRepository::update_group(
            pool,
            platform.as_str(),
            &group_id,
            name.as_deref(),
            input.is_internal,
            input.activate,
            input.sort_order,
        )
        .await?;
        Self::state_for_group(
            pool,
            platform.as_str(),
            Some(&group_id),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    pub async fn delete_group(
        pool: &SqlitePool,
        input: DeleteRoutePoolGroupInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = normalize_group_id(&input.id)?;
        let active_group_id = RoutePoolRepository::active_group_id(pool, platform.as_str())
            .await?
            .ok_or_else(|| AppError::Validation {
                code: "validation.route_pool_group_active_missing",
                message: "Platform has no active route group".to_string(),
                details: Some(platform.as_str().to_string()),
                recoverable: true,
            })?;
        if active_group_id == group_id {
            return Err(AppError::Validation {
                code: "validation.route_pool_group_active_delete",
                message: "Switch the active route group before deleting this one".to_string(),
                details: Some(format!("{}:{}", platform.as_str(), group_id)),
                recoverable: true,
            });
        }
        RoutePoolRepository::delete_group(pool, platform.as_str(), &group_id).await?;
        Self::state(
            pool,
            platform.as_str(),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    /// 备份分组一键清理：删掉旧 Claude 三个遗留组内的全部账号（硬删，与现有
    /// 账号删除一致）并软删组本体。被 SaaS 密钥/计费设置引用时拒绝——删组会让
    /// 那些引用悬空。组已不存在时幂等成功。
    pub async fn delete_claude_backup_group(
        pool: &SqlitePool,
        platform: String,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let platform = UNIFIED_POOL_PLATFORM;
        let [default_id, out_id, archived_id] = CLAUDE_BACKUP_GROUP_IDS;
        let group_list = "?, ?, ?";
        for (table, label) in
            [("saas_api_keys", "SaaS 密钥"), ("saas_group_settings", "SaaS 计费设置")]
        {
            let references = match sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COUNT(*) FROM {table} WHERE group_id IN ({group_list})"
            ))
            .bind(default_id)
            .bind(out_id)
            .bind(archived_id)
            .fetch_one(pool)
            .await
            {
                Ok(count) => count,
                // SaaS 的表由 SaasRuntime 懒初始化；没启用过 SaaS 的库里
                // 这两张表不存在——那就不可能有引用，跳过而不是报错。
                Err(err) if err.to_string().contains("no such table") => continue,
                Err(err) => {
                    return Err(AppError::Database {
                        code: "database.route_group_delete",
                        message: "Could not check SaaS references for legacy groups".to_string(),
                        details: Some(err.to_string()),
                        recoverable: true,
                    });
                }
            };
            if references > 0 {
                return Err(AppError::Validation {
                    code: "validation.claude_backup_group_saas_referenced",
                    message: format!(
                        "The legacy Claude backup groups are still referenced by {label}. \
                         Unbind them before cleaning up."
                    ),
                    details: None,
                    recoverable: true,
                });
            }
        }
        RoutePoolRepository::delete_claude_backup_groups_atomic(pool, platform).await?;
        best_effort_sync(pool, platform).await;
        Self::state(
            pool,
            platform,
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    /// Switch how this platform names the models it advertises. Stored per
    /// platform because the dialog that offers it always opens in one platform's
    /// context, and one agent tab may want pinning while another wants rotation.
    pub async fn set_model_mode(
        pool: &SqlitePool,
        input: SetRoutePoolModelModeInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        RoutePoolRepository::save_model_mode(
            pool,
            platform.as_str(),
            PoolModelMode::parse(&input.mode),
        )
        .await?;
        best_effort_sync(pool, platform.as_str()).await;
        Self::state(
            pool,
            platform.as_str(),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    pub async fn set_baseline_models(
        pool: &SqlitePool,
        input: SetRoutePoolBaselineModelsInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        if platform != PlatformId::Codex {
            return Err(AppError::Validation {
                code: "validation.route_pool_baseline_models_platform",
                message: "Baseline models are configurable for Codex only".to_string(),
                details: Some(platform.as_str().to_string()),
                recoverable: true,
            });
        }
        RoutePoolRepository::save_baseline_models(pool, platform.as_str(), &input.models).await?;
        best_effort_sync(pool, platform.as_str()).await;
        Self::state(
            pool,
            platform.as_str(),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }
    pub async fn set_members(
        pool: &SqlitePool,
        input: SetRoutePoolMembersInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = RoutePoolRepository::active_group_id(pool, platform.as_str())
            .await?
            .ok_or_else(|| AppError::Validation {
                code: "validation.route_pool_group_active_missing",
                message: "Platform has no active route group".to_string(),
                details: Some(platform.as_str().to_string()),
                recoverable: true,
            })?;
        Self::set_group_members(
            pool,
            SetRoutePoolGroupMembersInput {
                platform: platform.as_str().to_string(),
                group_id,
                account_ids: input.account_ids,
            },
        )
        .await
    }

    pub async fn set_group_members(
        pool: &SqlitePool,
        input: SetRoutePoolGroupMembersInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = normalize_group_id(&input.group_id)?;
        let groups = RoutePoolRepository::list_groups(pool, platform.as_str(), false).await?;
        if !groups.iter().any(|group| group.id == group_id) {
            return Err(AppError::Validation {
                code: "validation.route_pool_group_not_found",
                message: "Route group was not found".to_string(),
                details: Some(format!("{}:{}", platform.as_str(), group_id)),
                recoverable: true,
            });
        }

        let mut seen = HashSet::new();
        let account_ids: Vec<String> = input
            .account_ids
            .into_iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .filter(|id| seen.insert(id.clone()))
            .collect();

        // 统一账号池（G-P8 P4a）：凭据一律归属唯一池，平台维度不再区分账号；
        // 校验收窄为「账号存在且属于统一池」。
        for account_id in &account_ids {
            let account_platform = RouteCredentialRepository::platform_of(pool, account_id).await?;
            if account_platform != crate::database::repositories::route_pool_repository::UNIFIED_POOL_PLATFORM {
                return Err(AppError::Validation {
                    code: "validation.route_pool_platform_mismatch",
                    message: "Route pool account belongs to another platform".to_string(),
                    details: Some(format!("{account_id}:{account_platform}")),
                    recoverable: true,
                });
            }
        }

        RoutePoolRepository::replace_group_members(
            pool,
            platform.as_str(),
            &group_id,
            &account_ids,
        )
        .await?;
        best_effort_sync(pool, platform.as_str()).await;
        Self::state(
            pool,
            platform.as_str(),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    pub async fn move_group_members(
        pool: &SqlitePool,
        input: SetRoutePoolGroupMembersInput,
    ) -> Result<RoutePoolState, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let group_id = normalize_group_id(&input.group_id)?;
        RoutePoolRepository::move_group_members(
            pool,
            platform.as_str(),
            &group_id,
            &input.account_ids,
        )
        .await?;
        best_effort_sync(pool, platform.as_str()).await;
        Self::state_for_group(
            pool,
            platform.as_str(),
            Some(&group_id),
            None,
            DEFAULT_REQUEST_PAGE,
            DEFAULT_REQUEST_PAGE_SIZE,
        )
        .await
    }

    pub async fn route_once(
        pool: &SqlitePool,
        request: RoutePoolRouteRequest,
    ) -> Result<RoutePoolRouteOutcome, AppError> {
        Self::route_once_with_activity(pool, &RouteCredentialActivityRegistry::default(), request)
            .await
    }

    pub async fn route_once_with_activity(
        pool: &SqlitePool,
        activity: &RouteCredentialActivityRegistry,
        request: RoutePoolRouteRequest,
    ) -> Result<RoutePoolRouteOutcome, AppError> {
        let platform = PlatformId::parse(&request.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::GenericApiRouting)?;
        let platform_key = platform.as_str();
        let metadata_json = normalize_metadata_json(request.metadata_json)?;
        let token_count = non_negative(request.token_count.unwrap_or(0), "token_count")?;
        let cost_micros = non_negative(request.cost_micros.unwrap_or(0), "cost_micros")?;
        let members = RoutePoolRepository::member_accounts(pool, platform_key).await?;

        if members.is_empty() {
            return Err(AppError::Validation {
                code: "validation.route_pool_empty",
                message: "Route pool has no enabled accounts".to_string(),
                details: Some(platform_key.to_string()),
                recoverable: true,
            });
        }

        let cursor = RoutePoolRepository::next_cursor_index(pool, platform_key).await?;
        let candidate_indexes = Self::member_indexes_by_priority(&members, cursor);
        let mut selected = None;
        let mut selected_index = 0;
        let mut selected_lease = None;
        for index in candidate_indexes {
            let member = &members[index];
            if member.status != "ok" {
                continue;
            }
            let Some(lease) = activity
                .try_acquire(platform_key, &member.id, member.max_concurrency)
                .await
            else {
                continue;
            };
            selected = Some(member.clone());
            selected_index = index;
            selected_lease = Some(lease);
            break;
        }
        let Some(selected) = selected else {
            let has_routeable_member = members.iter().any(|member| member.status == "ok");
            return Err(AppError::Validation {
                code: if has_routeable_member {
                    "route_pool.concurrency_exhausted"
                } else {
                    "validation.route_pool_empty"
                },
                message: if has_routeable_member {
                    "All route pool accounts are at their concurrency limit".to_string()
                } else {
                    "Route pool has no available accounts".to_string()
                },
                details: Some(platform_key.to_string()),
                recoverable: true,
            });
        };
        let _selected_lease = selected_lease;
        let next_index = (selected_index + 1) as i64 % members.len() as i64;

        RoutePoolRepository::insert_usage_event(
            pool,
            &selected.id,
            "route_pool",
            "request",
            1,
            "count",
            &metadata_json,
        )
        .await?;
        if token_count > 0 {
            RoutePoolRepository::insert_usage_event(
                pool,
                &selected.id,
                "route_pool",
                "token",
                token_count,
                "token",
                &metadata_json,
            )
            .await?;
        }
        if cost_micros > 0 {
            RoutePoolRepository::insert_usage_event(
                pool,
                &selected.id,
                "route_pool",
                "cost",
                cost_micros,
                "usd_micros",
                &metadata_json,
            )
            .await?;
        }

        RoutePoolRepository::save_cursor_index(pool, platform_key, next_index).await?;

        Ok(RoutePoolRouteOutcome {
            platform: platform_key.to_string(),
            selected_account_id: selected.id,
            selected_account_name: selected.display_name,
            stats: RoutePoolRepository::stats(
                pool,
                platform_key,
                None,
                DEFAULT_REQUEST_PAGE,
                DEFAULT_REQUEST_PAGE_SIZE,
            )
            .await?,
        })
    }

    fn member_indexes_by_priority(
        members: &[crate::models::route_pool::RoutePoolMemberAccount],
        cursor: i64,
    ) -> Vec<usize> {
        let mut groups = BTreeMap::<i64, Vec<usize>>::new();
        for (index, member) in members.iter().enumerate() {
            groups.entry(member.route_priority).or_default().push(index);
        }
        groups
            .into_values()
            .flat_map(|indexes| {
                let first = cursor.rem_euclid(indexes.len() as i64) as usize;
                (0..indexes.len()).map(move |offset| indexes[(first + offset) % indexes.len()])
            })
            .collect()
    }

    async fn state(
        pool: &SqlitePool,
        platform: &str,
        since: Option<&str>,
        request_page: i64,
        request_page_size: i64,
    ) -> Result<RoutePoolState, AppError> {
        Self::state_for_group(pool, platform, None, since, request_page, request_page_size).await
    }

    async fn state_for_group(
        pool: &SqlitePool,
        platform: &str,
        group_id: Option<&str>,
        since: Option<&str>,
        request_page: i64,
        request_page_size: i64,
    ) -> Result<RoutePoolState, AppError> {
        let groups = RoutePoolRepository::list_groups(pool, platform, false).await?;
        let active_group_id = RoutePoolRepository::active_group_id(pool, platform).await?;
        let selected_group_id = match group_id {
            Some(value) => Some(value.to_string()),
            None => active_group_id.clone(),
        };
        if let Some(selected_group_id) = &selected_group_id {
            if !groups.iter().any(|group| group.id == *selected_group_id) {
                return Err(AppError::Validation {
                    code: "validation.route_pool_group_not_found",
                    message: "Route group was not found".to_string(),
                    details: Some(format!("{platform}:{selected_group_id}")),
                    recoverable: true,
                });
            }
        }

        let account_ids = match &selected_group_id {
            Some(group_id) => RoutePoolRepository::list_group_member_ids(pool, group_id).await?,
            None => Vec::new(),
        };

        Ok(RoutePoolState {
            platform: platform.to_string(),
            groups,
            group_id: selected_group_id,
            active_group_id,
            account_ids,
            model_mode: RoutePoolRepository::model_mode(pool, platform)
                .await?
                .as_str()
                .to_string(),
            baseline_models: RoutePoolRepository::baseline_models(pool, platform).await?,
            default_baseline_models: default_models(platform),
            stats: RoutePoolRepository::stats(
                pool,
                platform,
                since,
                request_page,
                request_page_size,
            )
            .await?,
        })
    }
}

fn normalize_metadata_json(metadata_json: Option<String>) -> Result<String, AppError> {
    let raw = metadata_json.unwrap_or_else(|| "{}".to_string());
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("{}".to_string());
    }

    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|err| AppError::Validation {
            code: "validation.route_pool_metadata_json",
            message: "Route metadata JSON is invalid".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        })?;

    if !value.is_object() {
        return Err(AppError::Validation {
            code: "validation.route_pool_metadata_json",
            message: "Route metadata JSON must be an object".to_string(),
            details: Some(trimmed.to_string()),
            recoverable: true,
        });
    }

    Ok(value.to_string())
}

fn normalize_since(since: Option<String>) -> Result<Option<String>, AppError> {
    let Some(value) = since
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };

    DateTime::parse_from_rfc3339(&value).map_err(|err| AppError::Validation {
        code: "validation.route_pool_since",
        message: "Route pool stats start time is invalid".to_string(),
        details: Some(err.to_string()),
        recoverable: true,
    })?;

    Ok(Some(value))
}

fn normalize_optional_id(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn normalize_group_id(value: &str) -> Result<String, AppError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::Validation {
            code: "validation.route_pool_group_id",
            message: "Route group id is required".to_string(),
            details: None,
            recoverable: true,
        });
    }
    Ok(value.to_string())
}

fn normalize_group_name(value: &str) -> Result<String, AppError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::Validation {
            code: "validation.route_pool_group_name",
            message: "Route group name is required".to_string(),
            details: None,
            recoverable: true,
        });
    }
    if value.chars().count() > 60 {
        return Err(AppError::Validation {
            code: "validation.route_pool_group_name",
            message: "Route group name must be 60 characters or fewer".to_string(),
            details: Some(value.chars().take(61).collect()),
            recoverable: true,
        });
    }
    Ok(value.to_string())
}

impl RoutePoolService {
    async fn ensure_group_name_is_available(
        pool: &SqlitePool,
        platform: &str,
        name: &str,
        excluded_group_id: Option<&str>,
    ) -> Result<(), AppError> {
        let groups = RoutePoolRepository::list_groups(pool, platform, false).await?;
        if groups.iter().any(|group| {
            group.name.eq_ignore_ascii_case(name) && excluded_group_id != Some(group.id.as_str())
        }) {
            return Err(AppError::Validation {
                code: "validation.route_pool_group_name_duplicate",
                message: "A route group with this name already exists".to_string(),
                details: Some(format!("{platform}:{name}")),
                recoverable: true,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RequestPagination {
    page: i64,
    page_size: i64,
}

fn normalize_request_pagination(page: Option<i64>, page_size: Option<i64>) -> RequestPagination {
    RequestPagination {
        page: page.unwrap_or(DEFAULT_REQUEST_PAGE).max(1),
        page_size: page_size
            .unwrap_or(DEFAULT_REQUEST_PAGE_SIZE)
            .clamp(1, MAX_REQUEST_PAGE_SIZE),
    }
}

fn non_negative(value: i64, field: &'static str) -> Result<i64, AppError> {
    if value < 0 {
        return Err(AppError::Validation {
            code: "validation.route_pool_metric_negative",
            message: "Route metric values must be non-negative".to_string(),
            details: Some(field.to_string()),
            recoverable: true,
        });
    }
    Ok(value)
}

/// Best-effort SaaS catalog refresh after a route-pool mutation committed.
///
/// Never fails the caller: the pool change is already durable, and the next
/// read or billing path re-runs the same reconciliation anyway.
async fn best_effort_sync(pool: &SqlitePool, platform: &str) {
    if let Err(error) =
        crate::saas::domain::model_sync::best_effort_sync_platform(pool, None).await
    {
        eprintln!("Claude SaaS model sync failed for {platform}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
    use crate::database::{create_memory_pool, run_migrations};
    use chrono::Utc;
    use sqlx::SqlitePool;
    use uuid::Uuid;

    #[tokio::test]
    async fn baseline_model_service_validates_and_returns_state() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        let state = RoutePoolService::set_baseline_models(
            &pool,
            crate::models::route_pool::SetRoutePoolBaselineModelsInput {
                platform: "codex".to_string(),
                models: vec!["  custom-z ".to_string(), "custom-a".to_string()],
            },
        )
        .await
        .expect("save baseline models");
        assert_eq!(state.baseline_models, vec!["custom-z", "custom-a"]);
        assert_eq!(
            state.default_baseline_models,
            vec![
                "gpt-6-astra",
                "gpt-6.2-astra",
                "gpt-6.2-sol",
                "gpt-6.3-astra",
                "gpt-6.3-sol",
                "gpt-6.4-astra",
                "gpt-5.6-sol",
                "gpt-5.6-terra",
                "gpt-5.6-luna",
                "gpt-5.5",
            ]
        );

        let reset = RoutePoolService::set_baseline_models(
            &pool,
            crate::models::route_pool::SetRoutePoolBaselineModelsInput {
                platform: "codex".to_string(),
                models: vec!["  ".to_string(), "".to_string()],
            },
        )
        .await
        .expect("reset baseline models");
        assert_eq!(reset.baseline_models, reset.default_baseline_models);

        let duplicate = RoutePoolService::set_baseline_models(
            &pool,
            crate::models::route_pool::SetRoutePoolBaselineModelsInput {
                platform: "codex".to_string(),
                models: vec!["custom".to_string(), "CUSTOM".to_string()],
            },
        )
        .await
        .expect_err("duplicate ids must be rejected");
        assert!(matches!(
            duplicate,
            AppError::Validation {
                code: "validation.route_pool_baseline_models_duplicate",
                ..
            }
        ));
    }
    #[tokio::test]
    async fn route_pool_does_not_default_unknown_platform_to_codex() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        let error = RoutePoolService::get(&pool, "custom-agent".to_string(), None, None, None)
            .await
            .expect_err("unknown platforms must fail closed");

        assert!(matches!(
            error,
            AppError::Validation {
                code: "platform.unknown",
                ..
            }
        ));
    }

    async fn account(pool: &SqlitePool, platform: &str, name: &str) -> String {
        credential(pool, platform, name, "ok").await
    }

    async fn credential(pool: &SqlitePool, platform: &str, name: &str, status: &str) -> String {
        RouteCredentialRepository::create(
            pool,
            platform,
            "official",
            name,
            Some(format!("{}@example.com", name.to_lowercase())),
            status,
            None,
            r#"{"access_token":"at","refresh_token":"rt"}"#,
            r#"{"type":"official"}"#,
            r#"{"settings_json":"{}"}"#,
        )
        .await
        .expect("account")
        .id
    }

    async fn usage_event_at(
        pool: &SqlitePool,
        account_id: &str,
        source_label: &str,
        metric_type: &str,
        amount: i64,
        unit: &str,
        metadata_json: &str,
        created_at: &str,
    ) {
        sqlx::query(
            "INSERT INTO usage_events
             (id, route_credential_id, source_label, metric_type, amount, unit, metadata_json, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(account_id)
        .bind(source_label)
        .bind(metric_type)
        .bind(amount)
        .bind(unit)
        .bind(metadata_json)
        .bind(created_at)
        .execute(pool)
        .await
        .expect("usage event");
    }

    #[tokio::test]
    async fn dynamic_groups_create_move_activate_and_delete_safely() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let account_id = account(&pool, "codex", "CodexOne").await;

        let state = RoutePoolService::create_group(
            &pool,
            CreateRoutePoolGroupInput {
                platform: "codex".to_string(),
                name: "内部测试组".to_string(),
                is_internal: true,
            },
        )
        .await
        .expect("create group");
        let created = state
            .groups
            .iter()
            .find(|group| group.name == "内部测试组")
            .expect("created group is listed");
        assert!(!created.is_active);
        assert_eq!(created.account_count, 0);

        let default_group_id = RoutePoolRepository::active_group_id(&pool, "codex")
            .await
            .expect("active group")
            .expect("default active group");
        RoutePoolService::set_group_members(
            &pool,
            SetRoutePoolGroupMembersInput {
                platform: "codex".to_string(),
                group_id: default_group_id.clone(),
                account_ids: vec![account_id.clone()],
            },
        )
        .await
        .expect("assign default member");

        RoutePoolService::set_group_members(
            &pool,
            SetRoutePoolGroupMembersInput {
                platform: "codex".to_string(),
                group_id: created.id.clone(),
                account_ids: vec![account_id.clone()],
            },
        )
        .await
        .expect("move account");
        let groups = RoutePoolRepository::list_groups(&pool, "codex", false)
            .await
            .expect("groups");
        assert_eq!(
            groups
                .iter()
                .find(|group| group.id == default_group_id)
                .expect("default group")
                .account_count,
            0
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.id == created.id)
                .expect("created group")
                .account_count,
            1
        );

        let state = RoutePoolService::update_group(
            &pool,
            UpdateRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: created.id.clone(),
                name: Some("内部测试组二".to_string()),
                is_internal: None,
                activate: true,
                sort_order: None,
            },
        )
        .await
        .expect("activate group");
        assert_eq!(state.active_group_id.as_deref(), Some(created.id.as_str()));
        assert_eq!(
            state
                .groups
                .iter()
                .find(|group| group.id == created.id)
                .expect("renamed group")
                .name,
            "内部测试组二"
        );

        let active_delete_error = RoutePoolService::delete_group(
            &pool,
            DeleteRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: created.id.clone(),
            },
        )
        .await
        .expect_err("active groups cannot be deleted");
        assert!(matches!(
            active_delete_error,
            AppError::Validation {
                code: "validation.route_pool_group_active_delete",
                ..
            }
        ));

        RoutePoolService::update_group(
            &pool,
            UpdateRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: default_group_id.clone(),
                name: None,
                is_internal: None,
                activate: true,
                sort_order: None,
            },
        )
        .await
        .expect("activate default group");

        let nonempty_delete_error = RoutePoolService::delete_group(
            &pool,
            DeleteRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: created.id.clone(),
            },
        )
        .await
        .expect_err("nonempty groups cannot be deleted");
        assert!(matches!(
            nonempty_delete_error,
            AppError::Validation {
                code: "validation.route_pool_group_nonempty_delete",
                ..
            }
        ));

        RoutePoolService::set_group_members(
            &pool,
            SetRoutePoolGroupMembersInput {
                platform: "codex".to_string(),
                group_id: default_group_id.clone(),
                account_ids: vec![account_id],
            },
        )
        .await
        .expect("move account back");
        RoutePoolService::update_group(
            &pool,
            UpdateRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: default_group_id,
                name: None,
                is_internal: None,
                activate: true,
                sort_order: None,
            },
        )
        .await
        .expect("activate default group");
        RoutePoolService::delete_group(
            &pool,
            DeleteRoutePoolGroupInput {
                platform: "codex".to_string(),
                id: created.id.clone(),
            },
        )
        .await
        .expect("delete empty inactive group");
        assert!(!RoutePoolRepository::list_groups(&pool, "codex", false)
            .await
            .expect("groups")
            .iter()
            .any(|group| group.name == "内部测试组二"));
    }

    #[tokio::test]
    async fn dynamic_group_membership_rejects_unknown_accounts() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        // 统一账号池后平台维度不再区分账号；mismatch 路径由未知账号触发。
        let claude_account = "missing-account-id".to_string();
        let default_group_id = RoutePoolRepository::active_group_id(&pool, "codex")
            .await
            .expect("active group")
            .expect("default active group");

        let error = RoutePoolService::set_group_members(
            &pool,
            SetRoutePoolGroupMembersInput {
                platform: "codex".to_string(),
                group_id: default_group_id,
                account_ids: vec![claude_account],
            },
        )
        .await
        .expect_err("unknown accounts must fail");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.route_credential_not_found",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn set_members_persists_account_ids_and_stats() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let account_id = account(&pool, "codex", "CodexOne").await;

        let now = chrono::Utc::now().to_rfc3339();
        for (metric_type, amount, unit) in [
            ("request", 1_i64, "count"),
            ("token", 4096_i64, "token"),
            ("cost", 2500_i64, "usd_micros"),
        ] {
            sqlx::query(
                "INSERT INTO usage_events
                 (id, route_credential_id, source_label, metric_type, amount, unit, metadata_json, created_at)
                 VALUES (?, ?, 'test', ?, ?, ?, '{}', ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&account_id)
            .bind(metric_type)
            .bind(amount)
            .bind(unit)
            .bind(&now)
            .execute(&pool)
            .await
            .expect("usage event");
        }

        let state = RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![account_id.clone(), account_id.clone()],
            },
        )
        .await
        .expect("state");

        assert_eq!(state.platform, "codex");
        assert_eq!(state.account_ids, vec![account_id]);
        assert_eq!(state.stats.member_count, 1);
        assert_eq!(state.stats.request_count, 1);
        assert_eq!(state.stats.token_count, 4096);
        assert_eq!(state.stats.cost_micros, 2500);
        assert_eq!(state.stats.recent_logs.len(), 3);
    }

    #[tokio::test]
    async fn get_filters_stats_by_since_and_returns_request_rows() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let account_id = account(&pool, "codex", "CodexOne").await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![account_id.clone()],
            },
        )
        .await
        .expect("members");

        let old_time = "2026-07-01T00:00:00Z";
        let since = "2026-07-17T00:00:00Z";
        let new_time = "2026-07-17T08:00:00Z";

        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/old","status":200}"#,
            old_time,
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "token",
            100,
            "token",
            r#"{"path":"/v1/old","status":200}"#,
            old_time,
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/responses","status":201}"#,
            new_time,
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "token",
            200,
            "token",
            r#"{"path":"/v1/responses","status":201}"#,
            new_time,
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "cost",
            300,
            "usd_micros",
            r#"{"path":"/v1/responses","status":201}"#,
            new_time,
        )
        .await;

        let state = RoutePoolService::get(
            &pool,
            "codex".to_string(),
            Some(since.to_string()),
            Some(1),
            Some(20),
        )
        .await
        .expect("filtered state");

        assert_eq!(state.stats.member_count, 1);
        assert_eq!(state.stats.request_count, 1);
        assert_eq!(state.stats.token_count, 200);
        assert_eq!(state.stats.cost_micros, 300);
        assert_eq!(state.stats.recent_logs.len(), 3);
        assert_eq!(state.stats.requests.len(), 1);
        assert_eq!(state.stats.request_row_count, 1);
        assert_eq!(state.stats.request_page, 1);
        assert_eq!(state.stats.request_page_size, 20);
        assert_eq!(state.stats.requests[0].metric_type, "request");
        assert_eq!(state.stats.requests[0].source_label, "route_proxy");
        assert_eq!(
            state.stats.requests[0].account_name.as_deref(),
            Some("CodexOne")
        );
        assert!(state.stats.requests[0]
            .metadata_json
            .contains("/v1/responses"));
    }

    #[tokio::test]
    async fn stats_include_removed_pool_credentials_for_same_platform() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let removed_id = account(&pool, "codex", "RemovedCodex").await;
        let active_id = account(&pool, "codex", "ActiveCodex").await;
        let claude_id = account(&pool, "claude", "ClaudeOne").await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![removed_id.clone(), active_id.clone()],
            },
        )
        .await
        .expect("initial members");

        usage_event_at(
            &pool,
            &removed_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/removed","status":200}"#,
            "2026-07-17T08:00:00Z",
        )
        .await;
        usage_event_at(
            &pool,
            &removed_id,
            "route_proxy",
            "token",
            512,
            "token",
            r#"{"path":"/v1/removed","status":200}"#,
            "2026-07-17T08:00:01Z",
        )
        .await;
        usage_event_at(
            &pool,
            &active_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/active","status":201}"#,
            "2026-07-17T08:01:00Z",
        )
        .await;
        usage_event_at(
            &pool,
            &claude_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/claude","status":202}"#,
            "2026-07-17T08:02:00Z",
        )
        .await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![active_id.clone()],
            },
        )
        .await
        .expect("removed one member");

        let state = RoutePoolService::get(&pool, "codex".to_string(), None, Some(1), Some(20))
            .await
            .expect("state");

        // 统一账号池（G-P8 P4a）：claude 账号同属唯一池，其 usage 计入统计。
        assert_eq!(state.stats.member_count, 1);
        assert_eq!(state.stats.request_count, 3);
        assert_eq!(state.stats.token_count, 512);
        assert_eq!(state.stats.request_row_count, 3);
        assert_eq!(state.stats.request_page, 1);
        assert_eq!(state.stats.request_page_size, 20);

        let request_names: Vec<&str> = state
            .stats
            .requests
            .iter()
            .filter_map(|request| request.account_name.as_deref())
            .collect();
        assert!(request_names.contains(&"RemovedCodex"));
        assert!(request_names.contains(&"ActiveCodex"));
        assert!(request_names.contains(&"ClaudeOne"));
    }

    #[tokio::test]
    async fn stats_paginates_request_rows_and_reports_total() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let account_id = account(&pool, "codex", "CodexOne").await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![account_id.clone()],
            },
        )
        .await
        .expect("members");

        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/oldest","status":200}"#,
            "2026-07-17T08:00:00Z",
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/middle","status":200}"#,
            "2026-07-17T09:00:00Z",
        )
        .await;
        usage_event_at(
            &pool,
            &account_id,
            "route_proxy",
            "request",
            1,
            "count",
            r#"{"path":"/v1/newest","status":200}"#,
            "2026-07-17T10:00:00Z",
        )
        .await;

        let state = RoutePoolService::get(&pool, "codex".to_string(), None, Some(2), Some(2))
            .await
            .expect("page two");

        assert_eq!(state.stats.request_count, 3);
        assert_eq!(state.stats.request_row_count, 3);
        assert_eq!(state.stats.request_page, 2);
        assert_eq!(state.stats.request_page_size, 2);
        assert_eq!(state.stats.requests.len(), 1);
        assert!(state.stats.requests[0].metadata_json.contains("/v1/oldest"));
    }

    #[tokio::test]
    async fn stats_normalizes_request_pagination_values() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        let state = RoutePoolService::get(&pool, "codex".to_string(), None, Some(0), Some(500))
            .await
            .expect("normalized pagination");

        assert_eq!(state.stats.request_page, 1);
        assert_eq!(state.stats.request_page_size, 100);
    }

    #[tokio::test]
    async fn get_rejects_invalid_since_timestamp() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        let error = RoutePoolService::get(
            &pool,
            "codex".to_string(),
            Some("not-a-date".to_string()),
            None,
            None,
        )
        .await
        .expect_err("invalid since");

        match error {
            AppError::Validation { code, .. } => {
                assert_eq!(code, "validation.route_pool_since");
            }
            _ => panic!("expected validation error"),
        }
    }

    #[tokio::test]
    async fn set_members_rejects_unknown_accounts() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        // 统一账号池后平台维度不再区分账号；mismatch 路径由未知账号触发。
        let account_id = "missing-account-id".to_string();

        let error = RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![account_id],
            },
        )
        .await
        .expect_err("unknown account");

        match error {
            AppError::Validation { code, .. } => {
                assert_eq!(code, "validation.route_credential_not_found");
            }
            _ => panic!("expected validation error"),
        }
    }

    #[tokio::test]
    async fn set_members_accepts_credentials_in_any_status() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let warning_id = credential(&pool, "codex", "CodexWarning", "warning").await;
        let error_id = credential(&pool, "codex", "CodexError", "error").await;
        let revoked_id = credential(&pool, "codex", "CodexRevoked", "revoked").await;

        let state = RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![warning_id.clone(), error_id.clone(), revoked_id.clone()],
            },
        )
        .await
        .expect("members in any status");

        assert_eq!(
            state.account_ids,
            vec![warning_id, error_id.clone(), revoked_id]
        );
        assert_eq!(state.stats.member_count, 3);

        let state = RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![error_id.clone()],
            },
        )
        .await
        .expect("remove members regardless of retained status");

        assert_eq!(state.account_ids, vec![error_id]);
    }

    #[tokio::test]
    async fn route_once_skips_non_ok_pool_members() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let error_id = credential(&pool, "codex", "CodexError", "error").await;
        let healthy_id = account(&pool, "codex", "CodexHealthy").await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![error_id, healthy_id.clone()],
            },
        )
        .await
        .expect("pool members");

        let outcome = RoutePoolService::route_once(
            &pool,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect("healthy route member");

        assert_eq!(outcome.selected_account_id, healthy_id);
    }

    #[tokio::test]
    async fn route_once_prefers_priority_and_falls_back_when_slots_are_full() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let first = account(&pool, "codex", "PriorityOne").await;
        let second = account(&pool, "codex", "PriorityTwo").await;
        sqlx::query(
            "UPDATE route_credentials
             SET route_priority = CASE id WHEN ? THEN 1 ELSE 2 END,
                 max_concurrency = 1
             WHERE id IN (?, ?)",
        )
        .bind(&first)
        .bind(&first)
        .bind(&second)
        .execute(&pool)
        .await
        .expect("routing settings");
        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![first.clone(), second.clone()],
            },
        )
        .await
        .expect("members");

        let activity = RouteCredentialActivityRegistry::default();
        let held_first = activity
            .try_acquire("codex", &first, 1)
            .await
            .expect("hold priority one slot");
        let fallback = RoutePoolService::route_once_with_activity(
            &pool,
            &activity,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect("fallback route");
        assert_eq!(fallback.selected_account_id, second);

        drop(held_first);
        let primary = RoutePoolService::route_once_with_activity(
            &pool,
            &activity,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect("priority one route");
        assert_eq!(primary.selected_account_id, first);

        let held_first = activity
            .try_acquire("codex", &first, 1)
            .await
            .expect("hold priority one slot again");
        let held_second = activity
            .try_acquire("codex", &second, 1)
            .await
            .expect("hold priority two slot");
        let error = RoutePoolService::route_once_with_activity(
            &pool,
            &activity,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect_err("all slots are full");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "route_pool.concurrency_exhausted",
                ..
            }
        ));
        drop(held_first);
        drop(held_second);
    }

    #[tokio::test]
    async fn route_once_keeps_paused_members_but_never_selects_them() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let paused = credential(&pool, "codex", "Paused", "paused").await;
        let healthy = account(&pool, "codex", "Healthy").await;
        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![paused.clone(), healthy.clone()],
            },
        )
        .await
        .expect("members");

        let state = RoutePoolService::get(&pool, "codex".to_string(), None, None, None)
            .await
            .expect("pool state");
        assert_eq!(state.account_ids, vec![paused.clone(), healthy.clone()]);

        let outcome = RoutePoolService::route_once(
            &pool,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect("healthy route");
        assert_eq!(outcome.selected_account_id, healthy);
    }

    #[tokio::test]
    async fn route_once_selects_accounts_round_robin_and_records_usage() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        let first = account(&pool, "codex", "CodexOne").await;
        let second = account(&pool, "codex", "CodexTwo").await;

        RoutePoolService::set_members(
            &pool,
            SetRoutePoolMembersInput {
                platform: "codex".to_string(),
                account_ids: vec![first.clone(), second.clone()],
            },
        )
        .await
        .expect("members");

        let first_outcome = RoutePoolService::route_once(
            &pool,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: Some(512),
                cost_micros: Some(1200),
                metadata_json: Some(r#"{"source":"test"}"#.to_string()),
            },
        )
        .await
        .expect("first route");
        let second_outcome = RoutePoolService::route_once(
            &pool,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: Some(256),
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect("second route");

        assert_eq!(first_outcome.selected_account_id, first);
        assert_eq!(second_outcome.selected_account_id, second);
        assert_eq!(second_outcome.stats.request_count, 2);
        assert_eq!(second_outcome.stats.token_count, 768);
        assert_eq!(second_outcome.stats.cost_micros, 1200);
    }

    #[tokio::test]
    async fn route_once_rejects_empty_pool() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        let error = RoutePoolService::route_once(
            &pool,
            RoutePoolRouteRequest {
                platform: "codex".to_string(),
                token_count: None,
                cost_micros: None,
                metadata_json: None,
            },
        )
        .await
        .expect_err("empty pool");

        match error {
            AppError::Validation { code, .. } => {
                assert_eq!(code, "validation.route_pool_empty");
            }
            _ => panic!("expected validation error"),
        }
    }

    #[tokio::test]
    async fn removing_pool_members_marks_claude_saas_models_stale() {
        let pool = crate::saas::repository::test_pool().await;
        crate::saas::repository::insert_claude_sync_fixture(&pool).await;
        crate::saas::domain::model_sync::sync_group(&pool, "claude-saas")
            .await
            .expect("initial sync");
        sqlx::query(
            "UPDATE saas_group_models SET enabled=1,sync_state='active',
                    input_price_micros=1000,cache_price_micros=100,output_price_micros=2000
             WHERE group_id='claude-saas' AND model='provider-sonnet'",
        )
        .execute(&pool)
        .await
        .expect("price row");

        RoutePoolService::set_group_members(
            &pool,
            SetRoutePoolGroupMembersInput {
                platform: "claude".to_string(),
                group_id: "claude-saas".to_string(),
                account_ids: Vec::new(),
            },
        )
        .await
        .expect("remove members");

        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT model,sync_state,input_price_micros FROM saas_group_models
             WHERE group_id='claude-saas' ORDER BY model",
        )
        .fetch_all(&pool)
        .await
        .expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "provider-sonnet");
        assert_eq!(rows[0].1, "stale");
        assert_eq!(rows[0].2, 1000);
    }

    async fn legacy_group(pool: &SqlitePool, id: &str) {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO route_pool_groups
             (id, platform, name, sort_order, is_internal, is_active, created_at, updated_at)
             VALUES (?, 'codex', ?, 0, 0, 0, ?, ?)",
        )
        .bind(id)
        .bind(id)
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("legacy group");
    }

    /// `RouteCredentialRepository::create` 自动把账号挂进默认组成员行
    /// （ON CONFLICT DO NOTHING）；seed 遗留组成员时复用那一行改组。
    async fn member(pool: &SqlitePool, group_id: &str, account_id: &str) {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE route_pool_members SET group_id = ?, updated_at = ?
             WHERE route_credential_id = ? AND platform = 'codex'",
        )
        .bind(group_id)
        .bind(&now)
        .bind(account_id)
        .execute(pool)
        .await
        .expect("member row");
    }

    async fn count(pool: &SqlitePool, sql: &str) -> i64 {
        sqlx::query_scalar::<_, i64>(sql).fetch_one(pool).await.expect("count")
    }

    #[tokio::test]
    async fn cleanup_deletes_accounts_members_and_groups() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        for id in ["claude-default", "claude-out", "claude-archived"] {
            legacy_group(&pool, id).await;
        }
        let mut legacy_accounts = Vec::new();
        for id in ["claude-default", "claude-out", "claude-archived"] {
            let account_id = credential(&pool, "codex", &format!("Legacy-{id}"), "ok").await;
            member(&pool, id, &account_id).await;
            legacy_accounts.push(account_id);
        }
        RoutePoolService::create_group(
            &pool,
            CreateRoutePoolGroupInput {
                platform: "codex".to_string(),
                name: "普通组".to_string(),
                is_internal: false,
            },
        )
        .await
        .expect("plain group");

        let state = RoutePoolService::delete_claude_backup_group(&pool, "codex".to_string())
            .await
            .expect("cleanup");

        for id in ["claude-default", "claude-out", "claude-archived"] {
            assert!(
                !state.groups.iter().any(|group| group.id == id),
                "{id} must be gone from the pool state"
            );
        }
        assert!(
            state.groups.iter().any(|group| group.name == "普通组"),
            "unrelated groups must survive"
        );
        for account_id in &legacy_accounts {
            assert_eq!(
                count(&pool, &format!(
                    "SELECT COUNT(*) FROM route_credentials WHERE id = '{account_id}'"
                ))
                .await,
                0,
                "legacy account must be hard-deleted"
            );
            assert_eq!(
                count(&pool, &format!(
                    "SELECT COUNT(*) FROM route_pool_members WHERE route_credential_id = '{account_id}'"
                ))
                .await,
                0,
                "member rows cascade away with the account"
            );
        }
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM route_pool_groups
                  WHERE id IN ('claude-default','claude-out','claude-archived') AND deleted_at IS NULL")
                .await,
            0,
            "legacy groups must be soft-deleted"
        );
    }

    #[tokio::test]
    async fn cleanup_is_idempotent_when_groups_are_gone() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");

        RoutePoolService::delete_claude_backup_group(&pool, "codex".to_string())
            .await
            .expect("cleanup on an empty pool is a no-op, not an error");
    }

    #[tokio::test]
    async fn cleanup_is_refused_when_saas_keys_reference_the_archived_group() {
        let pool = create_memory_pool().await.expect("pool");
        run_migrations(&pool).await.expect("migrations");
        // SaaS 表由 SaasRuntime 懒初始化，测试里直接跑它的迁移建表。
        crate::saas::repository::migrate(&pool).await.expect("saas migrations");
        legacy_group(&pool, "claude-archived").await;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO saas_users
             (id, github_id, login, github_created_at, status, balance_micros, frozen_micros, created_at, updated_at)
             VALUES ('user-1', 'gh-1', 'legacy-user', '2026-01-01T00:00:00Z', 'active', 0, 0, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("saas user");
        sqlx::query(
            "INSERT INTO saas_api_keys
             (id, user_id, group_id, name, token_hash, prefix, suffix, status, spent_micros, frozen_micros, created_at, updated_at)
             VALUES ('key-1', 'user-1', 'claude-archived', 'legacy', 'hash', 'pfx', 'sfx', 'active', 0, 0, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("saas key");

        let error = RoutePoolService::delete_claude_backup_group(&pool, "codex".to_string())
            .await
            .expect_err("saas-referenced groups must not be deleted");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.claude_backup_group_saas_referenced",
                ..
            }
        ));

        // 计费设置引用同样阻止。
        legacy_group(&pool, "claude-default").await;
        sqlx::query("DELETE FROM saas_api_keys WHERE id = 'key-1'")
            .execute(&pool)
            .await
            .expect("clear key");
        sqlx::query(
            "INSERT INTO saas_group_settings
             (group_id, multiplier_micros, max_output_tokens, timeout_seconds, max_concurrency, allow_subscription, allow_balance, version, created_at, updated_at)
             VALUES ('claude-default', 1000000, 4096, 120, 10, 1, 1, 1, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("saas settings");
        let error = RoutePoolService::delete_claude_backup_group(&pool, "codex".to_string())
            .await
            .expect_err("saas group settings must also block the cleanup");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.claude_backup_group_saas_referenced",
                ..
            }
        ));
    }
}
