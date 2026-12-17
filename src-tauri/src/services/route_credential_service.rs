use self::sub2api_import_service::{is_sub2api_shape_error, parse_sub2api_text};
use crate::database::repositories::batch_repository::BatchRepository;
use crate::database::repositories::route_credential_model_repository::RouteCredentialModelRepository;
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::database::repositories::route_pool_repository::RoutePoolRepository;
use crate::error::AppError;
use crate::models::batch::NewBatch;
use crate::models::platform::{ApiDialect, PlatformId, PlatformOperation};
use crate::models::account_provider::ProviderCatalog;
use crate::services::provider_account::{self, ProviderDraft};
use crate::services::provider_registry::{builtins, validate_api_choice};
use crate::models::route_credential::{
    is_fallback_mapping, is_masked_secret_payload, normalize_anthropic_api_key_field,
    CopyRouteCredentialInput, CreateApiRouteCredentialInput, ImportOfficialFilesInput,
    ImportOfficialTextInput, ModelMapping, ReorderRouteCredentialInput, RouteCredential,
    RouteCredentialFailurePolicy, RouteCredentialImportFailure, RouteCredentialImportResult,
    RouteCredentialPage, RouteCredentialPageRequest, UpdateRouteCredentialInput,
    CLAUDE_MODEL_SLOTS, CLAUDE_SUBAGENT_MODEL_ALIAS, FALLBACK_MODEL_ALIAS,
    MAX_ROUTE_CREDENTIAL_COOLDOWN_SECONDS,
};
use crate::models::route_credential_model::{
    RouteCredentialModelState, MODEL_STATUS_OK, MODEL_STATUS_PAUSED,
};
use crate::models::route_credential_transfer::TransferPlatformChoice;
use crate::models::route_pool::FetchedRouteModel;
use crate::models::route_relay_balance::{
    RelayBalanceConfig, RelayBalanceProvider, RELAY_BALANCE_ACCESS_TOKEN_KEY,
    RELAY_BALANCE_ACCESS_TOKEN_USER_ID_KEY, RELAY_BALANCE_CONFIG_KEY,
};
use crate::services::cc_switch_import_service::ExtractedApiCredential;
use crate::services::cpa_import_service::{parse_cpa_text, ParsedOfficialCredential};
use crate::services::external_client_import_service::{build_payload, PreparedBody};
use crate::services::external_client_json_import_service;
use crate::models::external_client_import::{EXTERNAL_CLIENT_MAX_ITEMS, EXTERNAL_CLIENT_MAX_SOURCE_BYTES};
use crate::services::platform_capability_service::PlatformCapabilityService;
use crate::services::route_credential_activity::RouteCredentialActivityRegistry;
use crate::services::route_credential_transfer_import_service::{
    normalize_transfer_items, NormalizedImportItem,
};
use crate::services::route_model_capability::{
    aliases_for_model_key, known_upstream_models_with_baseline, parse_model_capability,
};
use crate::services::route_preview_service::RoutePreviewService;
use chrono::Utc;
use serde_json::{json, Map, Value};
use sqlx::SqlitePool;
use url::Url;

#[path = "sub2api_import_service.rs"]
mod sub2api_import_service;

#[cfg(test)]
#[path = "route_credential_service/external_export_tests.rs"]
mod external_export_tests;

pub struct RouteCredentialService;

enum ParsedBatchCredential {
    Official(ParsedOfficialCredential),
    Api(NormalizedImportItem),
    PreparedApi(ExtractedApiCredential),
}

#[derive(Default)]
struct ParsedBatchImport {
    credentials: Vec<ParsedBatchCredential>,
    failed: Vec<RouteCredentialImportFailure>,
}

impl RouteCredentialService {
    pub async fn list(
        pool: &SqlitePool,
        platform: String,
    ) -> Result<Vec<RouteCredential>, AppError> {
        let platform = PlatformId::parse(&platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let credentials =
            RouteCredentialRepository::list_by_platform(pool, platform.as_str()).await?;
        attach_model_states(pool, credentials).await
    }

    pub async fn list_with_activity(
        pool: &SqlitePool,
        activity: &RouteCredentialActivityRegistry,
        platform: String,
    ) -> Result<Vec<RouteCredential>, AppError> {
        let credentials = Self::list(pool, platform).await?;
        Ok(apply_activity_counts(credentials, activity))
    }

    /// 只读脱敏摘要：可视化目录用，绝不包含凭据载荷或配置。
    pub async fn list_summaries(
        pool: &SqlitePool,
        activity: &RouteCredentialActivityRegistry,
        platform: &str,
    ) -> Result<Vec<crate::models::route_credential::RouteProxyAccountSummary>, AppError> {
        let platform = PlatformId::parse(platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let mut accounts = RouteCredentialRepository::list_summaries(pool).await?;
        for account in &mut accounts {
            account.active_request_count = activity.snapshot(&account.id);
        }
        Ok(accounts)
    }

    pub async fn get(pool: &SqlitePool, id: String) -> Result<RouteCredential, AppError> {
        let credential = RouteCredentialRepository::get(pool, &id).await?;
        Ok(attach_model_states(pool, vec![credential])
            .await?
            .pop()
            .expect("attach_model_states keeps every credential"))
    }

    pub async fn get_with_activity(
        pool: &SqlitePool,
        activity: &RouteCredentialActivityRegistry,
        id: String,
    ) -> Result<RouteCredential, AppError> {
        let mut credential = Self::get(pool, id).await?;
        credential.active_request_count = activity.snapshot(&credential.id);
        Ok(credential)
    }

    pub async fn page(
        pool: &SqlitePool,
        request: RouteCredentialPageRequest,
    ) -> Result<RouteCredentialPage, AppError> {
        let platform = PlatformId::parse(&request.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        let mut page = RouteCredentialRepository::page(
            pool,
            RouteCredentialPageRequest {
                platform: platform.as_str().to_string(),
                ..request
            },
        )
        .await?;
        page.items = attach_model_states(pool, page.items).await?;
        Ok(page)
    }

    pub async fn page_with_activity(
        pool: &SqlitePool,
        activity: &RouteCredentialActivityRegistry,
        request: RouteCredentialPageRequest,
    ) -> Result<RouteCredentialPage, AppError> {
        let mut page = Self::page(pool, request).await?;
        page.items = apply_activity_counts(page.items, activity);
        Ok(page)
    }

    pub async fn reorder(
        pool: &SqlitePool,
        input: ReorderRouteCredentialInput,
    ) -> Result<RouteCredentialPage, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        RouteCredentialRepository::reorder(
            pool,
            ReorderRouteCredentialInput {
                platform: platform.as_str().to_string(),
                ..input
            },
        )
        .await
    }

    pub async fn create_api(
        pool: &SqlitePool,
        input: CreateApiRouteCredentialInput,
    ) -> Result<RouteCredential, AppError> {
        Self::create_api_with_catalog(pool, input, builtins(), None).await
    }

    pub async fn create_api_with_catalog(
        pool: &SqlitePool,
        input: CreateApiRouteCredentialInput,
        catalog: &ProviderCatalog,
        draft: Option<ProviderDraft>,
    ) -> Result<RouteCredential, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        validate_required("display_name", &input.display_name)?;
        validate_required("api_key", &input.api_key)?;
        validate_required("base_url", &input.base_url)?;
        // 在 `platform` 被 shadow 成 `&str` 之前校验：合法取值**按平台分**。
        validate_interface_format(platform, &input.interface_format)?;
        let provider = input.provider.as_deref().map(|id| validate_api_choice(catalog, id, None)).transpose()?;
        let platform = platform.as_str();
        crate::services::responses_plaintext_reasoning::validate(
            input
                .responses_plaintext_reasoning_compat
                .as_ref()
                .map(|s| json!(s))
                .as_ref(),
        )?;
        crate::services::request_compression::validate(
            input
                .request_brotli_compression
                .as_ref()
                .map(|mode| json!(mode))
                .as_ref(),
        )?;
        crate::services::responses_cross_resource_strip::validate(
            input
                .responses_cross_resource_strip
                .as_ref()
                .map(|mode| json!(mode))
                .as_ref(),
        )?;
        crate::services::request_content_rejection::validate(
            input
                .content_rejection_compat
                .as_ref()
                .map(|mode| json!(mode))
                .as_ref(),
        )?;
        validate_model_mappings(
            &input.model_mappings_json,
            declares_modality_capability(&input.model_mappings_json),
        )?;
        let fetched_models = parse_fetched_models_json(input.fetched_models_json.as_deref())?;
        let api_key_field =
            validate_api_key_field(input.api_key_field.as_deref(), &input.interface_format)?;

        let mut secret = json!({ "api_key": input.api_key.trim() });
        if let Some(access_token) = input
            .relay_balance_access_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            secret[RELAY_BALANCE_ACCESS_TOKEN_KEY] = json!(access_token);
        }
        if let Some(user_id) = input
            .relay_balance_access_token_user_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            secret[RELAY_BALANCE_ACCESS_TOKEN_USER_ID_KEY] = json!(user_id);
        }
        let secret_payload_json = secret.to_string();
        let mut config = json!({
            "base_url": input.base_url.trim(),
            "interface_format": input.interface_format,
            "model_mappings": serde_json::from_str::<serde_json::Value>(&input.model_mappings_json)?,
            "fetched_models": fetched_models,
            "responses_custom_tool_compat": input.responses_custom_tool_compat.unwrap_or(false),
            "responses_encrypted_content_cleanup": input.responses_encrypted_content_cleanup.unwrap_or(false),
            "responses_encrypted_content_aggressive_strip": input
                .responses_encrypted_content_aggressive_strip
                .unwrap_or(false),
        });
        if let Some(mode) = input.responses_plaintext_reasoning_compat {
            config[crate::services::responses_plaintext_reasoning::CONFIG_KEY] = json!(mode);
        }
        // `auto` is the built-in site list, so it is omitted rather than written.
        if let Some(mode) = input
            .responses_cross_resource_strip
            .as_deref()
            .filter(|mode| *mode != "auto")
        {
            config[crate::services::responses_cross_resource_strip::CONFIG_KEY] = json!(mode);
        }
        if let Some(mode) = input.request_brotli_compression {
            config[crate::services::request_compression::CONFIG_KEY] = json!(mode);
        }
        if let Some(mode) = input
            .content_rejection_compat
            .as_deref()
            .filter(|mode| *mode != "off")
        {
            config[crate::services::request_content_rejection::CONFIG_KEY] = json!(mode);
        }
        // Omitted rather than written as `false`, so an account that never opts in
        // carries no trace of the feature in its config.
        if input.force_reasoning_content.unwrap_or(false) {
            config["force_reasoning_content"] = json!(true);
        }
        if let Some(api_key_field) = api_key_field {
            config["api_key_field"] = json!(api_key_field);
        }
        if let Some(user_agent) = input
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            config["headers"] = json!({ "User-Agent": user_agent });
        }
        if let Some(relay_balance) =
            parse_relay_balance_provider(input.relay_balance_provider.as_deref())?
        {
            config[RELAY_BALANCE_CONFIG_KEY] = serde_json::to_value(relay_balance)?;
        }
        // A fresh API account must have a complete, editable v2 pipeline before
        // applying provider choices. With no legacy policy, recovery uses the
        // current rules rather than migrated matching semantics.
        let pipeline = super::plugin_center::editable_pipeline(&config)?;
        config["pipeline"] = serde_json::to_value(pipeline)?;
        if let Some(draft) = &draft {
            provider_account::apply_reviewed(&mut config, provider.as_deref().unwrap_or(""), None, draft, catalog)?;
        }
        let config_json = config.to_string();
        let preview_json = input.preview_json.unwrap_or_else(|| {
            RoutePreviewService::generate(&platform, "api", &secret_payload_json, &config_json)
        });

        let created = RouteCredentialRepository::create_with_routing_settings(
            pool,
            &platform,
            "api",
            input.display_name.trim(),
            None,
            "ok",
            input.batch_id,
            &secret_payload_json,
            &config_json,
            &preview_json,
            crate::models::route_credential::DEFAULT_ROUTE_CREDENTIAL_PRIORITY,
            crate::models::route_credential::DEFAULT_ROUTE_CREDENTIAL_MAX_CONCURRENCY,
            None,
            provider.as_deref(),
        )
        .await?;
        best_effort_sync(pool, platform).await;
        Ok(created)
    }

    pub async fn import_official_text(
        pool: &SqlitePool,
        input: ImportOfficialTextInput,
    ) -> Result<RouteCredentialImportResult, AppError> {
        // 统一账号池：没有「选中平台」这回事，厂商逐条从凭据自身推断。
        // 官方导入是池级能力，用池身份做一次能力检查即可。
        let pool_platform = PlatformId::Codex.as_str();
        PlatformCapabilityService::require(PlatformId::Codex, PlatformOperation::OfficialImport)?;
        let parsed = parse_batch_credentials_text(&input.text)?;
        let batch_id = if parsed.credentials.is_empty() {
            None
        } else {
            ensure_optional_batch(pool, input.batch_name).await?
        };
        let mut imported = Vec::with_capacity(parsed.credentials.len());

        for credential in parsed.credentials {
            imported
                .push(create_batch_credential(pool, batch_id.clone(), credential).await?);
        }

        best_effort_sync(pool, pool_platform).await;
        Ok(RouteCredentialImportResult {
            imported,
            failed: parsed.failed,
        })
    }

    pub async fn import_official_files(
        pool: &SqlitePool,
        input: ImportOfficialFilesInput,
    ) -> Result<RouteCredentialImportResult, AppError> {
        let pool_platform = PlatformId::Codex.as_str();
        PlatformCapabilityService::require(PlatformId::Codex, PlatformOperation::OfficialImport)?;
        let mut parsed = ParsedBatchImport::default();
        for path in input.file_paths {
            let result = async {
                use tokio::io::AsyncReadExt;
                let file = tokio::fs::File::open(&path).await?;
                let mut content = Vec::new();
                file.take((EXTERNAL_CLIENT_MAX_SOURCE_BYTES + 1) as u64)
                    .read_to_end(&mut content).await?;
                validate_batch_source_size(content.len())?;
                let content = std::str::from_utf8(&content).map_err(|_| AppError::Validation {
                    code: "external_import.export_invalid",
                    message: "账号 JSON 文件必须为 UTF-8 文本。".to_string(),
                    details: None,
                    recoverable: true,
                })?;
                parse_batch_credentials_file(&path, content)
            }.await;
            match result {
                Ok(mut file) => {
                    if parsed.credentials.len() + file.credentials.len() > EXTERNAL_CLIENT_MAX_ITEMS {
                        parsed.failed.push(RouteCredentialImportFailure {
                            label: path,
                            error: "单次最多导入 2000 个账号条目。".to_string(),
                        });
                        continue;
                    }
                    parsed.credentials.append(&mut file.credentials);
                    parsed.failed.append(&mut file.failed);
                }
                Err(err) => parsed.failed.push(RouteCredentialImportFailure {
                    label: path,
                    error: err.to_string(),
                }),
            }
        }
        let batch_id = if parsed.credentials.is_empty() {
            None
        } else {
            ensure_optional_batch(pool, input.batch_name).await?
        };
        let mut imported = Vec::with_capacity(parsed.credentials.len());
        for credential in parsed.credentials {
            imported.push(create_batch_credential(pool, batch_id.clone(), credential).await?);
        }

        best_effort_sync(pool, pool_platform).await;
        Ok(RouteCredentialImportResult { imported, failed: parsed.failed })
    }

    pub async fn update(
        pool: &SqlitePool,
        id: String,
        input: UpdateRouteCredentialInput,
    ) -> Result<RouteCredential, AppError> {
        Self::update_with_catalog(pool, id, input, builtins(), None).await
    }

    pub async fn update_with_catalog(
        pool: &SqlitePool,
        id: String,
        input: UpdateRouteCredentialInput,
        catalog: &ProviderCatalog,
        draft: Option<ProviderDraft>,
    ) -> Result<RouteCredential, AppError> {
        validate_required("display_name", &input.display_name)?;
        validate_route_credential_status(&input.status)?;
        validate_route_priority(input.route_priority)?;
        validate_max_concurrency(input.max_concurrency)?;
        validate_failure_policy_config(&input.config_json)?;
        if let Ok(config) = serde_json::from_str::<Value>(&input.config_json) {
            crate::services::responses_plaintext_reasoning::validate(
                config.get(crate::services::responses_plaintext_reasoning::CONFIG_KEY),
            )?;
            crate::services::request_compression::validate(
                config.get(crate::services::request_compression::CONFIG_KEY),
            )?;
            crate::services::responses_cross_resource_strip::validate(
                config.get(crate::services::responses_cross_resource_strip::CONFIG_KEY),
            )?;
            crate::services::request_content_rejection::validate(
                config.get(crate::services::request_content_rejection::CONFIG_KEY),
            )?;
            crate::services::request_image_limit::validate(
                config.get(crate::services::request_image_limit::CONFIG_KEY),
            )?;
            crate::services::account_proxy::validate_config(&config).map_err(|message| {
                AppError::Validation {
                    code: "validation.route_credential_proxy_url",
                    message,
                    details: None,
                    recoverable: true,
                }
            })?;
        }
        let mut input = input;
        let current = RouteCredentialRepository::get(pool, &id).await?;
        if let Some(provider) = input.provider.as_deref() {
            let normalized = provider.trim().to_ascii_lowercase();
            if current.kind == "official" {
                if normalized != current.provider {
                    return Err(AppError::Validation {
                        code: "validation.official_provider_immutable",
                        message: "An official subscription's provider cannot be reassigned".to_string(),
                        details: None,
                        recoverable: true,
                    });
                }
                input.provider = Some(normalized);
            } else {
                input.provider = Some(validate_api_choice(catalog, provider, Some(&current.provider))?);
            }
        }
        // 模态账号禁 fallback 也覆盖**更新**路径：前端编辑抽屉保存的是整个
        // `config_json`，不在这里拦就绕过了创建时的那道关。
        if let Ok(config) = serde_json::from_str::<Value>(&input.config_json) {
            if let Some(mappings) = config.get("model_mappings") {
                let encoded = mappings.to_string();
                validate_model_mappings(
                    &encoded,
                    declares_modality_capability(&encoded),
                )?;
            }
        }
        // A client that was handed a masked payload instead of the real secret
        // must not be able to write the mask back: the paired phone loads the same
        // edit drawer, and saving it would otherwise destroy the stored api_key.
        // Masking a read has to be safe on its own.
        if is_masked_secret_payload(&input.secret_payload_json) {
            input.secret_payload_json = RouteCredentialRepository::get(pool, &id)
                .await?
                .secret_payload_json;
        }
        provider_account::prepare_update(&mut input, &current, draft.as_ref(), catalog)?;
        // The snapshot and provider options restored by prepare_update must
        // still belong to the same row revision when the editor commits.
        let expected = (current.kind == "api" || draft.is_some()).then_some(&current);
        let updated = RouteCredentialRepository::update_checked(pool, &id, &input, expected).await?;
        if let Ok(platform) = RouteCredentialRepository::platform_of(pool, &id).await {
            best_effort_sync(pool, &platform).await;
        }
        Ok(updated)
    }

    pub async fn copy(pool: &SqlitePool, id: String) -> Result<RouteCredential, AppError> {
        Self::copy_with_options(pool, id, CopyRouteCredentialInput::default()).await
    }

    pub async fn copy_with_options(
        pool: &SqlitePool,
        id: String,
        input: CopyRouteCredentialInput,
    ) -> Result<RouteCredential, AppError> {
        let source = RouteCredentialRepository::get(pool, &id).await?;
        let source_platform = PlatformId::parse(&source.platform)?;
        let target_platform = input
            .target_platform
            .as_deref()
            .map(PlatformId::parse)
            .transpose()?
            .unwrap_or(source_platform);
        PlatformCapabilityService::require(target_platform, PlatformOperation::RouteCredentials)?;
        // 统一账号池（G-P8 P4a）：存储平台恒为 codex，「跨平台」改按协议判定——
        // 源账号的 interface_format 决定它属于哪个协议族。
        let source_dialect = serde_json::from_str::<Value>(&source.config_json)
            .ok()
            .and_then(|value| {
                value
                    .get("interface_format")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let source_protocol_platform = match source_dialect.as_str() {
            "anthropic" => PlatformId::Claude,
            "gemini" => PlatformId::Gemini,
            _ => PlatformId::Codex,
        };
        let cross_platform = target_platform != source_protocol_platform;
        let api_key_override = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        if source.kind != "api" && cross_platform {
            return Err(AppError::Validation {
                code: "validation.official_cross_platform_copy",
                message: "Official accounts can only be copied within the same platform"
                    .to_string(),
                details: Some(format!(
                    "{} -> {}",
                    source_platform.as_str(),
                    target_platform.as_str()
                )),
                recoverable: true,
            });
        }
        if source.kind != "api" && api_key_override.is_some() {
            return Err(AppError::Validation {
                code: "validation.copy_api_key_unsupported",
                message: "API Key override is only supported for API accounts".to_string(),
                details: Some(source.kind.clone()),
                recoverable: true,
            });
        }

        let (secret_payload_json, config_json, preview_json) = if source.kind == "api" {
            copied_api_payload(&source, target_platform, cross_platform, api_key_override)?
        } else {
            (
                source.secret_payload_json.clone(),
                source.config_json.clone(),
                source.preview_json.clone(),
            )
        };
        let config_json = if source.kind == "api" {
            provider_account::copy_config(&config_json, cross_platform)
        } else {
            config_json
        };
        let display_name = duplicated_display_name(&source.display_name);
        let created = RouteCredentialRepository::create_with_routing_settings(
            pool,
            target_platform.as_str(),
            &source.kind,
            &display_name,
            (!cross_platform).then_some(source.email.clone()).flatten(),
            "ok",
            (!cross_platform)
                .then_some(source.batch_id.clone())
                .flatten(),
            &secret_payload_json,
            &config_json,
            &preview_json,
            source.route_priority,
            source.max_concurrency,
            // A copy is a new local account: leaving the external-source pair
            // unset keeps the unique index free for the original, so a later
            // re-import overwrites that row rather than this copy.
            None,
            Some(&source.provider),
        )
        .await?;

        // Preserve the source's compute-pool membership: a copy made from the
        // "算力池" view should stay in the pool rather than dropping to "未入池".
        let source_in_pool = RoutePoolRepository::pool_membership_map(
            pool,
            &source.platform,
            std::slice::from_ref(&source.id),
        )
        .await?
        .contains(&source.id);
        if source_in_pool {
            RoutePoolRepository::append_members(
                pool,
                target_platform.as_str(),
                std::slice::from_ref(&created.id),
            )
            .await?;
        }

        best_effort_sync(pool, target_platform.as_str()).await;
        Ok(created)
    }

    pub async fn delete(pool: &SqlitePool, id: String) -> Result<(), AppError> {
        let platform = RouteCredentialRepository::platform_of(pool, &id).await?;
        RouteCredentialRepository::delete(pool, &id).await?;
        best_effort_sync(pool, &platform).await;
        Ok(())
    }

    /// Archiving is now a shortcut for "move into the platform's `<platform>-archived`
    /// group". Group membership is the single source of truth for routing and
    /// billing, so the account leaves whatever group it was in and lands in the
    /// reserved archived group. `archived_at` is still stamped as an audit marker
    /// but no longer gates any candidate query.
    pub async fn archive(pool: &SqlitePool, ids: Vec<String>) -> Result<(), AppError> {
        Self::move_to_reserved_group(pool, ids, "archived", true).await
    }

    /// Restoring is the inverse shortcut: move the account into the platform's
    /// `<platform>-out` (未入池) group and clear the audit marker. The user can then
    /// move it into an active group when they want it routed again.
    pub async fn restore(pool: &SqlitePool, ids: Vec<String>) -> Result<(), AppError> {
        Self::move_to_reserved_group(pool, ids, "out", false).await
    }

    /// Shared implementation for archive/restore. Groups the ids by platform,
    /// moves each batch into the platform-specific reserved group (`archived` or
    /// `out`), then updates the `archived_at` audit marker to match.
    async fn move_to_reserved_group(
        pool: &SqlitePool,
        ids: Vec<String>,
        slug: &str,
        archived: bool,
    ) -> Result<(), AppError> {
        let mut by_platform: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        for id in &ids {
            if let Ok(platform) = RouteCredentialRepository::platform_of(pool, id).await {
                by_platform.entry(platform).or_default().push(id.clone());
            }
        }

        // Stamp/clear the audit marker first so history views stay consistent even
        // if a platform has no reserved group to move into.
        RouteCredentialRepository::set_archived(pool, &ids, archived).await?;

        for (platform, platform_ids) in &by_platform {
            let group_id = format!("{platform}-{slug}");
            // 保留组可能被备份分组清理删掉；落点缺失时按固定 ID 重建。
            let name = match slug {
                "out" => "未入池",
                "archived" => "已归档",
                _ => slug,
            };
            RoutePoolRepository::ensure_reserved_group(pool, platform, &group_id, name).await?;
            RoutePoolRepository::move_group_members(pool, platform, &group_id, platform_ids)
                .await?;
        }

        for platform in by_platform.keys() {
            best_effort_sync(pool, platform).await;
        }
        Ok(())
    }

    pub async fn set_statuses(
        pool: &SqlitePool,
        ids: Vec<String>,
        status: String,
    ) -> Result<(), AppError> {
        let platforms = platforms_of(pool, &ids).await;
        RouteCredentialRepository::set_statuses(pool, &ids, &status).await?;
        for platform in platforms {
            best_effort_sync(pool, &platform).await;
        }
        Ok(())
    }

    pub async fn set_model_status(
        pool: &SqlitePool,
        id: String,
        model_key: String,
        status: String,
    ) -> Result<RouteCredential, AppError> {
        // `error` is reached only through a semantic failure streak, so accepting
        // it here would let the UI fake a verdict the system never reached.
        if status != MODEL_STATUS_OK && status != MODEL_STATUS_PAUSED {
            return Err(AppError::Validation {
                code: "validation.route_credential_model_status",
                message: "Model status must be 'ok' or 'paused'".to_string(),
                details: Some(status),
                recoverable: true,
            });
        }
        RouteCredentialModelRepository::set_status(pool, &id, &model_key, &status).await?;
        Self::get(pool, id).await
    }

    pub async fn clear_model_state(
        pool: &SqlitePool,
        id: String,
        model_key: String,
    ) -> Result<RouteCredential, AppError> {
        RouteCredentialModelRepository::clear(pool, &id, &model_key).await?;
        Self::get(pool, id).await
    }

    /// Persist the account-level "force reasoning content" self-heal flag.
    ///
    /// A thinking upstream (DeepSeek/MiMo behind new-api) rejects a replayed
    /// assistant turn when it lacks `reasoning_content` (code 11155 /
    /// `reasoning_content_missing`). The proxy already self-heals the in-flight
    /// request by force-adding the field once; enabling the flag here means every
    /// later request from this account carries `reasoning_content` proactively, so
    /// it never hits that error — and the one-shot in-flight retry — again.
    ///
    /// Idempotent: an account that already opts in is left untouched, and a config
    /// that cannot be parsed is skipped rather than clobbered.
    pub async fn enable_force_reasoning_content(
        pool: &SqlitePool,
        id: &str,
    ) -> Result<(), AppError> {
        let credential = RouteCredentialRepository::get(pool, id).await?;
        let platform = credential.platform.clone();
        let mut config = match serde_json::from_str::<Value>(&credential.config_json) {
            Ok(Value::Object(map)) => map,
            Ok(_) => serde_json::Map::new(),
            Err(_) => return Ok(()),
        };
        if config
            .get("force_reasoning_content")
            .and_then(Value::as_bool)
            == Some(true)
        {
            return Ok(());
        }
        config.insert("force_reasoning_content".to_string(), json!(true));
        let config_json = Value::Object(config).to_string();
        RouteCredentialRepository::update_config_json(pool, id, &config_json).await?;
        best_effort_sync(pool, &platform).await;
        Ok(())
    }

    /// Persist the account-level image-count compatibility switch.
    ///
    /// The upstream answered `Exceeded maximum number of images (N) allowed in
    /// the request.` — a verdict on the conversation the client sent, not on the
    /// account. The proxy already recovers this turn by dropping the older images
    /// and re-asking; enabling the switch here means every later request from this
    /// account sends only its newest images up front, so the turn never has to be
    /// paid for twice.
    ///
    /// Idempotent: an account that already opts in is left untouched, and a config
    /// that cannot be parsed is skipped rather than clobbered.
    pub async fn enable_image_limit_compat(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
        let credential = RouteCredentialRepository::get(pool, id).await?;
        let platform = credential.platform.clone();
        let mut config = match serde_json::from_str::<Value>(&credential.config_json) {
            Ok(Value::Object(map)) => map,
            Ok(_) => serde_json::Map::new(),
            Err(_) => return Ok(()),
        };
        if config
            .get(crate::services::request_image_limit::CONFIG_KEY)
            .and_then(Value::as_str)
            == Some(crate::services::request_image_limit::TRIM_OLD_IMAGES)
        {
            return Ok(());
        }
        config.insert(
            crate::services::request_image_limit::CONFIG_KEY.to_string(),
            json!(crate::services::request_image_limit::TRIM_OLD_IMAGES),
        );
        let config_json = Value::Object(config).to_string();
        RouteCredentialRepository::update_config_json(pool, id, &config_json).await?;
        best_effort_sync(pool, &platform).await;
        Ok(())
    }

    /// Move the account-level cooldown deadline to `seconds` from now, or lift it
    /// when `seconds` is `0`.
    ///
    /// Only the deadline changes — see `set_cooldown_until`. The user is telling
    /// the scheduler how long to keep waiting, which is a different claim from
    /// "this account is fine now"; that one is `clear_failure_state`.
    pub async fn set_cooldown(
        pool: &SqlitePool,
        id: String,
        seconds: i64,
    ) -> Result<RouteCredential, AppError> {
        // The ceiling matches `cooldown_seconds` so a hand-set window can never
        // outlast what the policy itself is allowed to write.
        if seconds < 0 || seconds > i64::from(MAX_ROUTE_CREDENTIAL_COOLDOWN_SECONDS) {
            return Err(AppError::Validation {
                code: "validation.route_credential_cooldown_seconds",
                message: format!(
                    "Cooldown seconds must be between 0 and {MAX_ROUTE_CREDENTIAL_COOLDOWN_SECONDS}"
                ),
                details: Some(seconds.to_string()),
                recoverable: true,
            });
        }
        let cooldown_until =
            (seconds > 0).then(|| (Utc::now() + chrono::Duration::seconds(seconds)).to_rfc3339());
        RouteCredentialRepository::set_cooldown_until(pool, &id, cooldown_until.as_deref()).await?;
        Self::get(pool, id).await
    }

    /// Forget the account's automatic failure bookkeeping: the cooldown, the
    /// failure count behind `错误 N 次`, the semantic streak and the last-failure
    /// details. Same reset a successful request performs, which is what makes it
    /// the account-level twin of the per-model `解除`.
    ///
    /// Per-model rows are deliberately untouched: they have their own 解除, and a
    /// user clearing the account's backoff is not claiming a model that answered
    /// 429 an hour ago is healthy again.
    pub async fn clear_failure_state(
        pool: &SqlitePool,
        id: String,
    ) -> Result<RouteCredential, AppError> {
        RouteCredentialRepository::clear_transient_failure(pool, &id, None).await?;
        Self::get(pool, id).await
    }
}

/// Attach per-model state to each account: every known model gets an entry, with
/// healthy ones synthesised so the UI can pause a model that has never failed.
async fn attach_model_states(
    pool: &SqlitePool,
    mut credentials: Vec<RouteCredential>,
) -> Result<Vec<RouteCredential>, AppError> {
    if credentials.is_empty() {
        return Ok(credentials);
    }
    let ids: Vec<String> = credentials
        .iter()
        .map(|credential| credential.id.clone())
        .collect();
    let mut rows = RouteCredentialModelRepository::list_for_credentials(pool, &ids).await?;
    let codex_baseline_models = if credentials
        .iter()
        .any(|credential| credential.platform.eq_ignore_ascii_case("codex"))
    {
        RoutePoolRepository::baseline_models(pool, "codex")
            .await
            .ok()
    } else {
        None
    };

    for credential in &mut credentials {
        let capability = parse_model_capability(&credential.config_json);
        let baseline_models = credential
            .platform
            .eq_ignore_ascii_case("codex")
            .then_some(codex_baseline_models.as_deref())
            .flatten();
        let known = known_upstream_models_with_baseline(
            &credential.platform,
            &capability,
            &credential.kind,
            baseline_models,
        );
        let mut states: Vec<RouteCredentialModelState> = Vec::new();

        let (mine, rest): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .partition(|row| row.route_credential_id == credential.id);
        rows = rest;

        for mut row in mine {
            row.aliases = aliases_for_model_key(&capability, &row.model_key);
            states.push(row);
        }
        for model_key in known {
            if states.iter().any(|state| state.model_key == model_key) {
                continue;
            }
            states.push(RouteCredentialModelState {
                route_credential_id: credential.id.clone(),
                aliases: aliases_for_model_key(&capability, &model_key),
                model_key,
                status: MODEL_STATUS_OK.to_string(),
                transient_failure_count: 0,
                cooldown_until: None,
                semantic_failure_streak_count: 0,
                semantic_failure_streak_fingerprint: None,
                last_failure_kind: None,
                last_failure_message: None,
                last_failure_response_json: None,
                created_at: credential.created_at.clone(),
                updated_at: credential.updated_at.clone(),
            });
        }
        states.sort_by(|left, right| left.model_key.cmp(&right.model_key));
        credential.model_states = states;
    }
    Ok(credentials)
}

fn duplicated_display_name(name: &str) -> String {
    let base = name.trim();
    let stamp = Utc::now().format("%Y-%m-%d").to_string();
    if base.is_empty() {
        format!("copy {stamp}")
    } else {
        format!("{base} {stamp}")
    }
}

fn copied_api_payload(
    source: &RouteCredential,
    target_platform: PlatformId,
    cross_platform: bool,
    api_key_override: Option<&str>,
) -> Result<(String, String, String), AppError> {
    if !cross_platform && api_key_override.is_none() {
        return Ok((
            source.secret_payload_json.clone(),
            source.config_json.clone(),
            source.preview_json.clone(),
        ));
    }

    let source_secret = parse_copy_object(&source.secret_payload_json, "secret_payload_json")?;
    let api_key = api_key_override
        .or_else(|| source_secret.get("api_key").and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| copy_source_error("api_key", "API account has no API Key"))?;

    if !cross_platform {
        let mut secret = source_secret;
        secret.insert("api_key".to_string(), json!(&api_key));
        let secret_payload_json = Value::Object(secret).to_string();
        let preview_json = RoutePreviewService::generate(
            target_platform.as_str(),
            "api",
            &secret_payload_json,
            &source.config_json,
        );
        return Ok((
            secret_payload_json,
            source.config_json.clone(),
            preview_json,
        ));
    }

    let source_config = parse_copy_object(&source.config_json, "config_json")?;
    let source_interface_format = source_config
        .get("interface_format")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            copy_source_error("interface_format", "API account has no interface format")
        })?;
    // 账号的 `interface_format` 有两种：文本线协议（`ApiDialect`）与**模态方言**
    // （视频的 kling / ark / …）。后者不是「平台」的区别 —— 模态住在**账号**上，
    // 所以这里按「方言认不认得出来」判断，与账号住在哪个池无关。
    //
    // 顺序很关键：文本的 `openai` 与音频方言的 `openai` **同名**。先试文本那边，
    // 命中就走文本的逻辑（按平台推导默认方言、必要时改写 Base URL）；只有文本
    // 解析不出来时，才当成模态方言原样搬运（不改写 Base URL —— 那是文本侧换线
    // 协议时才需要的事）。
    let (target_interface_format, target_default_dialect) =
        match ApiDialect::parse(source_interface_format) {
            Ok(source_dialect) => {
                let default = target_platform.default_api_credential_dialect();
                (
                    default.unwrap_or(source_dialect).as_str().to_string(),
                    default,
                )
            }
            Err(_) => {
                let known = crate::videogen::protocol::dialect_from_interface_format(
                    source_interface_format,
                )
                .is_some()
                    || crate::audiogen::protocol::dialect_from_interface_format(
                        source_interface_format,
                    )
                    .is_some();
                if !known {
                    return Err(copy_source_error(
                        "interface_format",
                        "Account has an unsupported upstream dialect",
                    ));
                }
                (source_interface_format.to_string(), None)
            }
        };
    let source_base_url = source_config
        .get("base_url")
        .and_then(Value::as_str)
        .ok_or_else(|| copy_source_error("base_url", "API account has no Base URL"))?;
    let base_url = match target_default_dialect {
        Some(dialect) => convert_copy_base_url(source_base_url, dialect)?,
        None => source_base_url.trim().to_string(),
    };

    let mut config = Map::from_iter([
        ("base_url".to_string(), json!(base_url)),
        (
            "interface_format".to_string(),
            json!(target_interface_format),
        ),
    ]);
    for key in [
        "headers",
        "failure_policy",
        "recovery",
        crate::services::account_proxy::PROXY_URL_CONFIG_KEY,
        RELAY_BALANCE_CONFIG_KEY,
    ] {
        if let Some(value) = source_config.get(key) {
            config.insert(key.to_string(), value.clone());
        }
    }

    let mut secret = Map::from_iter([("api_key".to_string(), json!(api_key))]);
    for key in [
        RELAY_BALANCE_ACCESS_TOKEN_KEY,
        RELAY_BALANCE_ACCESS_TOKEN_USER_ID_KEY,
    ] {
        if let Some(value) = source_secret.get(key) {
            secret.insert(key.to_string(), value.clone());
        }
    }
    let secret_payload_json = Value::Object(secret).to_string();
    let config_json = Value::Object(config).to_string();
    let preview_json = RoutePreviewService::generate(
        target_platform.as_str(),
        "api",
        &secret_payload_json,
        &config_json,
    );
    Ok((secret_payload_json, config_json, preview_json))
}

fn parse_copy_object(value: &str, field: &'static str) -> Result<Map<String, Value>, AppError> {
    serde_json::from_str::<Value>(value)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .ok_or_else(|| copy_source_error(field, "Account data is not a JSON object"))
}

fn copy_source_error(field: &'static str, message: &'static str) -> AppError {
    AppError::Validation {
        code: "validation.copy_source",
        message: message.to_string(),
        details: Some(field.to_string()),
        recoverable: true,
    }
}

fn convert_copy_base_url(value: &str, target_dialect: ApiDialect) -> Result<String, AppError> {
    let trimmed = value.trim();
    if matches!(target_dialect, ApiDialect::Gemini) {
        return Ok(trimmed.to_string());
    }

    let mut url = Url::parse(trimmed).map_err(|error| AppError::Validation {
        code: "validation.copy_base_url",
        message: "Base URL cannot be converted for the target platform".to_string(),
        details: Some(error.to_string()),
        recoverable: true,
    })?;
    let current_path = url.path().trim_end_matches('/');
    let path = match target_dialect {
        ApiDialect::Anthropic => {
            if current_path
                .rsplit('/')
                .next()
                .is_some_and(|segment| segment.eq_ignore_ascii_case("v1"))
            {
                current_path[..current_path.len() - "/v1".len()].to_string()
            } else {
                current_path.to_string()
            }
        }
        ApiDialect::OpenAi | ApiDialect::OpenAiResponses => {
            if current_path
                .rsplit('/')
                .next()
                .is_some_and(|segment| segment.eq_ignore_ascii_case("v1"))
            {
                current_path.to_string()
            } else if current_path.is_empty() {
                "/v1".to_string()
            } else {
                format!("{current_path}/v1")
            }
        }
        ApiDialect::Gemini => unreachable!(),
    };
    url.set_path(if path.is_empty() { "/" } else { &path });
    let rendered = url.to_string();
    if path.is_empty() && url.query().is_none() && url.fragment().is_none() {
        Ok(rendered.trim_end_matches('/').to_string())
    } else {
        Ok(rendered)
    }
}

async fn ensure_optional_batch(
    pool: &SqlitePool,
    batch_name: Option<String>,
) -> Result<Option<String>, AppError> {
    let Some(name) = batch_name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };

    let batch = BatchRepository::create(
        pool,
        NewBatch {
            name,
            source: "route_credential_import".to_string(),
            notes: None,
        },
    )
    .await?;

    Ok(Some(batch.id))
}

fn validate_required(field: &'static str, value: &str) -> Result<(), AppError> {
    if value.trim().is_empty() {
        return Err(AppError::Validation {
            code: "validation.required",
            message: format!("{field} is required"),
            details: Some(field.to_string()),
            recoverable: true,
        });
    }
    Ok(())
}

fn apply_activity_counts(
    credentials: Vec<RouteCredential>,
    activity: &RouteCredentialActivityRegistry,
) -> Vec<RouteCredential> {
    credentials
        .into_iter()
        .map(|mut credential| {
            credential.active_request_count = activity.snapshot(&credential.id);
            credential
        })
        .collect()
}

fn validate_route_credential_status(value: &str) -> Result<(), AppError> {
    match value {
        "ok" | "warning" | "error" | "revoked" | "paused" => Ok(()),
        _ => Err(AppError::Validation {
            code: "validation.route_credential_status",
            message: "Route credential status is not supported".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        }),
    }
}

fn validate_route_priority(value: i64) -> Result<i64, AppError> {
    if (1..=5).contains(&value) {
        Ok(value)
    } else {
        Err(AppError::Validation {
            code: "validation.route_credential_priority",
            message: "Route priority must be between 1 and 5".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        })
    }
}

fn validate_max_concurrency(value: i64) -> Result<i64, AppError> {
    if value >= 1 {
        Ok(value)
    } else {
        Err(AppError::Validation {
            code: "validation.route_credential_concurrency",
            message: "Max concurrency must be at least 1".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        })
    }
}

fn validate_failure_policy_config(config_json: &str) -> Result<(), AppError> {
    let Ok(config) = serde_json::from_str::<Value>(config_json) else {
        return Ok(());
    };
    if let Some(raw) = config
        .get("pipeline")
        .filter(|p| p["version"].as_u64() == Some(2))
    {
        let pipeline =
            serde_json::from_value(raw.clone()).map_err(|error| AppError::Validation {
                code: "validation.pipeline",
                message: "中间件配置无效".into(),
                details: Some(error.to_string()),
                recoverable: true,
            })?;
        crate::services::builtin_plugins::validate(&pipeline)?;
    }
    if config.get("failure_policy").is_none() {
        return Ok(());
    }
    RouteCredentialFailurePolicy::from_config_value(&config).map_err(|message| {
        AppError::Validation {
            code: "validation.route_credential_failure_policy",
            message: "Route credential failure policy is invalid".to_string(),
            details: Some(message),
            recoverable: true,
        }
    })?;
    Ok(())
}

/// `interface_format` 的合法取值 = 文本线协议 ∪ 视频方言。
///
/// **不再按平台分派。** 模态不是平台 —— 视频账号住在某个池身份下（通常是
/// `codex`），所以「平台是 codex 就只认 openai」这条规则会把 `kling` 拒掉，
/// 而那正是视频账号该有的值。
///
/// 放宽的代价很小：一个 claude 账号配 `kling` 是用户的配置错误，但不会造成
/// 「静默选错账号」—— 候选过滤同时要求能力声明与模型名精确匹配（见
/// `push_capability_predicate` 与 `model_matches`）。
///
/// 音频方言只有 `openai`，与文本的 `openai` **同名**，所以不需要单独一条。
fn validate_interface_format(_platform: PlatformId, value: &str) -> Result<(), AppError> {
    if matches!(value, "openai" | "openai-responses" | "anthropic" | "gemini")
        || crate::videogen::protocol::dialect_from_interface_format(value).is_some()
    {
        return Ok(());
    }
    Err(AppError::Validation {
        code: "validation.interface_format",
        message: "Interface format is not supported".to_string(),
        details: Some(format!(
            "{value} (expected openai / openai-responses / anthropic / gemini, or a video dialect: kling / ark / minimax / zhipu / sora)"
        )),
        recoverable: true,
    })
}

fn validate_api_key_field(
    value: Option<&str>,
    interface_format: &str,
) -> Result<Option<&'static str>, AppError> {
    let Some(value) = value.map(str::trim).filter(|item| !item.is_empty()) else {
        return Ok(None);
    };
    if !is_anthropic_interface_format(interface_format) {
        return Err(AppError::Validation {
            code: "validation.api_key_field",
            message: "api_key_field is only supported for Anthropic interface formats".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    normalize_anthropic_api_key_field(Some(value))
        .map(Some)
        .map_err(|err| AppError::Validation {
            code: "validation.api_key_field",
            message: err,
            details: Some(value.to_string()),
            recoverable: true,
        })
}

fn is_anthropic_interface_format(value: &str) -> bool {
    value == "anthropic"
}

/// Turns the create form's provider name into a balance query config.
///
/// The legacy scalar accepts the three panel protocols. Custom's complete
/// settings are accepted through the reviewed provider draft, not this field.
fn parse_relay_balance_provider(
    value: Option<&str>,
) -> Result<Option<RelayBalanceConfig>, AppError> {
    let Some(value) = value.map(str::trim).filter(|item| !item.is_empty()) else {
        return Ok(None);
    };
    if value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let provider = RelayBalanceProvider::parse(value).ok_or_else(|| {
        AppError::Validation {
            code: "validation.relay_balance_provider",
            message: "relay_balance_provider must be new_api, sub2api, ai-switch-saas or none".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        }
    })?;
    if provider == RelayBalanceProvider::Custom {
        return Err(AppError::Validation {
            code: "validation.relay_balance_provider",
            message: "自定义余额查询要在编辑账号里填写请求 URL 与取值路径".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    Ok(Some(RelayBalanceConfig::new(provider)))
}

fn parse_official_credentials_text(text: &str) -> Result<Vec<ParsedOfficialCredential>, AppError> {
    match parse_sub2api_text(text) {
        Ok(credentials) => Ok(credentials),
        Err(err) if is_sub2api_shape_error(&err) => parse_cpa_text(text),
        Err(err) => Err(err),
    }
}

fn parse_batch_credentials_text(text: &str) -> Result<ParsedBatchImport, AppError> {
    validate_batch_source_size(text.len())?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if value.get("type").and_then(Value::as_str) == Some("sub2api-data") {
        if value.get("version").and_then(Value::as_u64) != Some(1) {
            return Err(AppError::Validation {
                code: "external_import.export_version_unsupported",
                message: "不支持此 Sub2API 导出版本，请使用版本 1 的账号 JSON。".to_string(),
                details: None,
                recoverable: true,
            });
        }
        let accounts = value.get("accounts").and_then(Value::as_array).ok_or_else(|| AppError::Validation {
            code: "external_import.export_invalid",
            message: "Sub2API 导出必须包含 accounts 数组。".to_string(),
            details: None,
            recoverable: true,
        })?;
        if accounts.len() > EXTERNAL_CLIENT_MAX_ITEMS {
            return Err(batch_items_limit());
        }
        if accounts.is_empty() {
            return Err(AppError::Validation {
                code: "external_import.export_empty",
                message: "此 Sub2API 导出中没有账号条目。".to_string(),
                details: None,
                recoverable: true,
            });
        }
        let mut parsed = ParsedBatchImport::default();
        for (index, item) in accounts.iter().enumerate() {
            match parse_legacy_batch_value(item.clone(), &item.to_string()) {
                Ok(credentials) => {
                    if parsed.credentials.len() + credentials.len() > EXTERNAL_CLIENT_MAX_ITEMS {
                        return Err(batch_items_limit());
                    }
                    parsed.credentials.extend(credentials);
                }
                Err(_) => parsed.failed.push(RouteCredentialImportFailure {
                    label: format!("条目 {}", index + 1),
                    error: "Sub2API 账号凭据无效，请检查厂商及访问令牌。".to_string(),
                }),
            }
        }
        return Ok(parsed);
    }
    if let Some(entries) = external_client_json_import_service::prepare_json(&value) {
        let entries = entries?;
        let mut parsed = ParsedBatchImport::default();
        for (index, entry) in entries.into_iter().enumerate() {
            let issue = match entry.body {
                PreparedBody::Api(api) => {
                    parsed.credentials.push(ParsedBatchCredential::PreparedApi(api));
                    continue;
                }
                PreparedBody::Official(official) => {
                    parsed.credentials.push(ParsedBatchCredential::Official(official));
                    continue;
                }
                PreparedBody::Broken { issue_code, .. } => issue_code,
                PreparedBody::Skipped(_) => "external_import.entry_unsupported",
            };
            parsed.failed.push(RouteCredentialImportFailure {
                label: format!("条目 {}", index + 1),
                error: external_entry_issue_message(issue),
            });
        }
        return Ok(parsed);
    }
    let credentials = parse_legacy_batch_value(value, text)?;
    if credentials.len() > EXTERNAL_CLIENT_MAX_ITEMS {
        return Err(batch_items_limit());
    }
    Ok(ParsedBatchImport { credentials, failed: Vec::new() })
}

fn validate_batch_source_size(bytes: usize) -> Result<(), AppError> {
    if bytes > EXTERNAL_CLIENT_MAX_SOURCE_BYTES {
        return Err(AppError::Validation {
            code: "external_import.source_too_large",
            message: "账号 JSON 超过 8 MiB，请分批导入。".to_string(),
            details: None,
            recoverable: true,
        });
    }
    Ok(())
}

fn batch_items_limit() -> AppError {
    AppError::Validation {
        code: "external_import.too_many_items",
        message: "单次最多导入 2000 个账号条目。".to_string(),
        details: None,
        recoverable: true,
    }
}

fn external_entry_issue_message(issue: &str) -> String {
    let reason = match issue {
        "external_import.api_key_missing" => "缺少可用 API Key",
        "external_import.upstream_missing" => "缺少真实上游地址",
        "external_import.official_snapshot_missing" => "导出中缺少官方账号快照",
        "external_import.official_snapshot_invalid" => "官方账号快照无效",
        "external_import.entry_unsupported" => "不支持此账号条目",
        _ => "客户端账号条目无效",
    };
    format!("{reason}（{issue}）")
}

fn parse_legacy_batch_value(value: Value, text: &str) -> Result<Vec<ParsedBatchCredential>, AppError> {
    let items = match value {
        Value::Object(object) if object.contains_key("accounts") => {
            return parse_official_credentials_text(text).map(|credentials| {
                credentials
                    .into_iter()
                    .map(ParsedBatchCredential::Official)
                    .collect()
            });
        }
        Value::Object(object) => vec![object],
        Value::Array(items) => items
            .into_iter()
            .map(|item| {
                item.as_object()
                    .cloned()
                    .ok_or_else(|| AppError::Validation {
                        code: "validation.cpa_entry_object",
                        message: "CPA array entries must be objects".to_string(),
                        details: None,
                        recoverable: true,
                    })
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => {
            return parse_official_credentials_text(text).map(|credentials| {
                credentials
                    .into_iter()
                    .map(ParsedBatchCredential::Official)
                    .collect()
            });
        }
    };

    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        if is_api_batch_item(&item) {
            parsed.push(ParsedBatchCredential::Api(normalize_api_batch_item(&item)?));
            continue;
        }

        let item_text = Value::Object(item).to_string();
        let credentials = parse_official_credentials_text(&item_text)?;
        parsed.extend(credentials.into_iter().map(ParsedBatchCredential::Official));
    }
    Ok(parsed)
}

fn parse_batch_credentials_file(
    path: &str,
    content: &str,
) -> Result<ParsedBatchImport, AppError> {
    parse_batch_credentials_text(content)
        .map(|mut parsed| {
            for failure in &mut parsed.failed {
                failure.label = format!("{path} · {}", failure.label);
            }
            parsed
        })
        .map_err(|error| match error {
        AppError::Validation {
            code,
            message,
            details,
            recoverable,
        } => AppError::Validation {
            code,
            message: format!("{path}: {message}"),
            details,
            recoverable,
        },
        other => other,
    })
}

async fn create_batch_credential(
    pool: &SqlitePool,
    batch_id: Option<String>,
    credential: ParsedBatchCredential,
) -> Result<RouteCredential, AppError> {
    // 每条凭据带着自己推断出的厂商 platform：official 由解析层从 type/provider 推断，
    // API 由 transfer 归一化从 cpa_section/endpoint 推断。统一池下 repository 会把
    // 存储平台强制为 codex，但用这个 platform 推导出正确的 provider。
    let (platform, kind, display_name, email, secret_payload_json, config_json, preview_json) =
        match credential {
            ParsedBatchCredential::Official(credential) => {
                let preview_json = RoutePreviewService::generate(
                    &credential.platform,
                    "official",
                    &credential.secret_payload_json,
                    &credential.config_json,
                );
                (
                    credential.platform,
                    "official",
                    credential.display_name,
                    credential.email,
                    credential.secret_payload_json,
                    credential.config_json,
                    preview_json,
                )
            }
            ParsedBatchCredential::PreparedApi(credential) => {
                let payload = build_payload(&credential);
                (
                    credential.platform.as_str().to_string(),
                    "api",
                    credential.display_name,
                    None,
                    payload.secret_payload_json,
                    payload.config_json,
                    payload.preview_json,
                )
            }
            ParsedBatchCredential::Api(credential) => (
                credential.platform,
                "api",
                credential.display_name,
                credential.email,
                credential.secret_payload_json,
                credential.config_json,
                credential.preview_json,
            ),
        };

    RouteCredentialRepository::create(
        pool,
        &platform,
        kind,
        &display_name,
        email,
        "ok",
        batch_id,
        &secret_payload_json,
        &config_json,
        &preview_json,
    )
    .await
}

fn is_api_batch_item(item: &Map<String, Value>) -> bool {
    if item
        .get("x-ai-switch")
        .and_then(Value::as_object)
        .and_then(|metadata| metadata.get("kind"))
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("api"))
    {
        return true;
    }

    ["api-key", "api_key", "api-key-entries", "api_key_entries"]
        .iter()
        .any(|field| item.get(*field).is_some_and(|value| !value.is_null()))
        || item
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|value| {
                matches!(
                    value
                        .trim()
                        .to_ascii_lowercase()
                        .replace([' ', '-'], "_")
                        .as_str(),
                    "api"
                        | "claude_api_key"
                        | "codex_api_key"
                        | "gemini_api_key"
                        | "xai_api_key"
                        | "openai_compatibility"
                )
            })
}

fn normalize_api_batch_item(
    item: &Map<String, Value>,
) -> Result<NormalizedImportItem, AppError> {
    let text = Value::Array(vec![Value::Object(item.clone())]).to_string();
    let normalized = normalize_transfer_items(&text, &[])?;
    let result = normalized.into_iter().next().expect("one transfer item");
    let result = match result {
        Ok(item) => Ok(item),
        Err(issue) if issue.code == "transfer.choice_required" => {
            // A bare `api-key` + `base-url` with no cpa_section/type carries no dialect.
            // Unified pool default is codex (openai-responses); entries that do declare a
            // section are resolved by the transfer engine from that section instead.
            let interface_format = default_api_interface_format(PlatformId::Codex).ok_or_else(
                || AppError::Validation {
                    code: "validation.cpa_api_interface_format",
                    message: "API Key CPA requires an explicit interface format".to_string(),
                    details: None,
                    recoverable: true,
                },
            )?;
            let choice = TransferPlatformChoice {
                item_index: 0,
                platform: PlatformId::Codex.as_str().to_string(),
                interface_format: Some(interface_format.to_string()),
            };
            normalize_transfer_items(&text, &[choice])?
                .into_iter()
                .next()
                .expect("one transfer item")
        }
        Err(issue) => Err(issue),
    };
    let item = result.map_err(|issue| AppError::Validation {
        code: "validation.cpa_api_key_invalid",
        message: "API Key CPA credential is invalid".to_string(),
        details: Some(issue.code),
        recoverable: true,
    })?;
    Ok(item)
}

fn default_api_interface_format(platform: PlatformId) -> Option<&'static str> {
    match platform {
        PlatformId::Codex => Some("openai-responses"),
        PlatformId::Claude => Some("anthropic"),
        PlatformId::Gemini => Some("gemini"),
        PlatformId::Grok => Some("openai"),
        _ => None,
    }
}

/// 这个账号是不是「模态账号」—— `model_mappings` 里声明了 `video.generate` /
/// `audio.generate` / `image.generate` 中的任何一个。
///
/// **这是池不串味的关键判据。** 模态账号与文本账号住在同一个池里，而文本请求不做
/// 能力过滤，只靠模型名精确匹配排除异类；所以模态账号必须**显式列出模型**。
fn declares_modality_capability(value: &str) -> bool {
    const MODALITY_CAPABILITIES: [&str; 3] =
        ["video.generate", "audio.generate", "image.generate"];
    serde_json::from_str::<Vec<ModelMapping>>(value)
        .map(|mappings| {
            mappings.iter().any(|mapping| {
                mapping.capabilities.iter().any(|capability| {
                    MODALITY_CAPABILITIES
                        .iter()
                        .any(|known| capability.trim().eq_ignore_ascii_case(known))
                })
            })
        })
        .unwrap_or(false)
}

fn validate_model_mappings(value: &str, is_modality_account: bool) -> Result<(), AppError> {
    let mappings: Vec<ModelMapping> = serde_json::from_str(value)?;
    if mappings
        .iter()
        .any(|mapping| mapping.from.trim().is_empty() || mapping.to.trim().is_empty())
    {
        return Err(AppError::Validation {
            code: "validation.model_mapping",
            message: "Model mappings require from and to".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    if mappings.iter().any(|mapping| {
        mapping.from.trim() == "upstream-model" || mapping.to.trim() == "upstream-model"
    }) {
        return Err(AppError::Validation {
            code: "validation.model_mapping",
            message: "Model mapping uses the upstream-model placeholder".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    // **模态账号不得配 fallback 映射。**
    //
    // 它们与文本账号共用同一批候选，而文本请求的 `requested_capability` 是 `None`
    // （不过滤），只靠 `model_matches` 的模型名匹配排除异类；`model_matches` 的判据
    // 是「精确命中 **或** 存在 fallback」。所以一个配了 fallback 的模态账号会被
    // **任何**模型名的文本请求命中 —— 那会把文本请求发到可灵 / 火山上游。
    //
    // 这不是在求用户自觉：`mapping_from_matches` 只做精确匹配（没有前缀通配），
    // 禁掉 fallback 之后，文本请求命中模态账号的唯一方式就是模型名完全相同。
    if is_modality_account && mappings.iter().any(is_fallback_mapping) {
        return Err(AppError::Validation {
            code: "validation.model_mapping_no_fallback",
            message: "Video / audio / image accounts must list their models explicitly; \
                      a catch-all mapping would swallow text requests sent to the same pool"
                .to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    Ok(())
}

/// Replace only the Claude role rows of one account's `model_mappings`, leaving
/// every other mapping and every other config field untouched. Used by the
/// Claude config dialog's per-slot routing editor: the six fixed role slots are
/// stored in the account (the single source of truth shared with the account
/// form's ClaudeCode tab), while arbitrary general mappings live alongside them.
///
/// `slot_mappings_json` is the full desired set of role rows for this account;
/// role aliases absent from it are removed. Non-role rows in the account are
/// preserved.
pub async fn update_claude_account_slot_mappings(
    pool: &SqlitePool,
    account_id: &str,
    slot_mappings_json: &str,
) -> Result<RouteCredential, AppError> {
    let credential = RouteCredentialRepository::get(pool, account_id).await?;
    if credential.kind != "api" {
        return Err(AppError::Validation {
            code: "validation.claude_slot_account_not_api",
            message: "Only API accounts can hold Claude slot mappings".to_string(),
            details: Some(account_id.to_string()),
            recoverable: true,
        });
    }

    let slots: Vec<ModelMapping> = serde_json::from_str(slot_mappings_json)?;
    let role_aliases: std::collections::HashSet<&str> = CLAUDE_MODEL_SLOTS
        .iter()
        .map(|slot| slot.alias)
        .chain([CLAUDE_SUBAGENT_MODEL_ALIAS, FALLBACK_MODEL_ALIAS])
        .collect();
    if slots
        .iter()
        .any(|mapping| !role_aliases.contains(mapping.from.trim()))
    {
        return Err(AppError::Validation {
            code: "validation.claude_slot_alias_unsupported",
            message: "Only the six Claude role aliases may be saved here".to_string(),
            details: Some(slot_mappings_json.to_string()),
            recoverable: true,
        });
    }
    let merged_slots_json = serde_json::to_string(&slots)?;
    validate_model_mappings(&merged_slots_json, false)?;

    let mut config: Value = serde_json::from_str(&credential.config_json).map_err(|err| {
        AppError::Validation {
            code: "validation.claude_slot_config_invalid",
            message: "Account config could not be read".to_string(),
            details: Some(err.to_string()),
            recoverable: false,
        }
    })?;
    let existing: Vec<Value> = config
        .get("model_mappings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let kept = existing.into_iter().filter(|row| {
        row.get("from")
            .and_then(Value::as_str)
            .map(|from| !role_aliases.contains(from.trim()))
            .unwrap_or(true)
    });
    let mut merged: Vec<Value> = kept.collect();
    for slot in &slots {
        merged.push(serde_json::to_value(slot)?);
    }
    config["model_mappings"] = Value::Array(merged);
    let config_json = serde_json::to_string(&config)?;

    // Only config_json changes; write it directly and return the refreshed row.
    // Stale-config invalidation is driven by updated_at, which this updates.
    RouteCredentialRepository::update_config_json(pool, account_id, &config_json).await?;
    RouteCredentialRepository::get(pool, account_id).await
}

fn parse_fetched_models_json(value: Option<&str>) -> Result<Vec<FetchedRouteModel>, AppError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let mut models = serde_json::from_str::<Vec<FetchedRouteModel>>(value).map_err(|err| {
        AppError::Validation {
            code: "validation.fetched_models",
            message: "Fetched models must be a valid JSON array".to_string(),
            details: Some(err.to_string()),
            recoverable: true,
        }
    })?;
    if models.iter().any(|model| model.id.trim().is_empty()) {
        return Err(AppError::Validation {
            code: "validation.fetched_models",
            message: "Fetched models require a non-empty id".to_string(),
            details: Some(value.to_string()),
            recoverable: true,
        });
    }
    for model in &mut models {
        model.id = model.id.trim().to_string();
        model.owned_by = model
            .owned_by
            .take()
            .map(|owned_by| owned_by.trim().to_string())
            .filter(|owned_by| !owned_by.is_empty());
    }
    Ok(models)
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

async fn platforms_of(pool: &SqlitePool, ids: &[String]) -> Vec<String> {
    let mut platforms = Vec::new();
    for id in ids {
        if let Ok(platform) = RouteCredentialRepository::platform_of(pool, id).await {
            if !platforms.contains(&platform) {
                platforms.push(platform);
            }
        }
    }
    platforms
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::route_credential_model_repository::RouteCredentialModelRepository;
    use crate::database::{create_memory_pool, run_migrations};
    use crate::models::route_credential_model::MODEL_STATUS_ERROR;
    use chrono::DateTime;

    async fn dual_model_credential(pool: &SqlitePool) -> String {
        RouteCredentialRepository::create(
            pool,
            "codex",
            "api",
            "Dual",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            &serde_json::json!({
                "base_url": "https://example.com",
                "interface_format": "openai",
                "model_mappings": [
                    {"from": "gpt-5.6-sol", "to": "upstream-sol"},
                    {"from": "glm-5.3", "to": "upstream-glm"}
                ]
            })
            .to_string(),
            "{}",
        )
        .await
        .expect("create")
        .id
    }

    #[tokio::test]
    async fn account_v2_validation_rejects_invalid_updates_before_persistence() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;
        let row = RouteCredentialRepository::get(&pool, &id).await.unwrap();
        let mut config: Value = serde_json::from_str(&row.config_json).unwrap();
        config["pipeline"] = json!({
            "version": 2, "catalog_revision": 1,
            "request": {"mode":"process", "chain":[]},
            "response": {"mode":"process", "chain":[]},
            "recovery": {"mode":"process", "chain":[{
                "id":"builtin.recovery.retry", "enabled":true,
                "config":{"retry_class_limits":{"capacity":1001}}
            }]}
        });
        let mut update: UpdateRouteCredentialInput =
            serde_json::from_value(serde_json::to_value(&row).unwrap()).unwrap();
        update.config_json = config.to_string();
        let result = RouteCredentialService::update(&pool, id.clone(), update).await;
        assert_eq!(result.unwrap_err().code(), "validation.pipeline.config");
        let saved = RouteCredentialRepository::get(&pool, &id).await.unwrap();
        assert_eq!(saved.config_json, row.config_json);
    }

    #[test]
    fn account_v2_validation_checks_structure_lanes_headers_and_rules() {
        let config = |lane: &str, id: &str, settings: Value| {
            let mut pipeline = json!({
                "version":2, "request":{"mode":"process"},
                "response":{"mode":"process"}, "recovery":{"mode":"process"}
            });
            pipeline[lane]["chain"] = json!([{"id":id,"enabled":true,"config":settings}]);
            json!({"pipeline":pipeline}).to_string()
        };
        let rule = |action: &str| {
            json!({"rules":[{
                "id":"r1", "name":"rate", "action":action, "class":"rate_limit",
                "groups":[[{"field":"status", "op":"equals", "value":"429"}]]
            }]})
        };
        for (input, error) in [
            (
                r#"{"pipeline":{"version":2,"request":[]}}"#.into(),
                "validation.pipeline",
            ),
            (
                config("request", "builtin.recovery.retry", json!({})),
                "validation.pipeline.unknown_plugin",
            ),
            (
                config("recovery", "builtin.missing", json!({})),
                "validation.pipeline.unknown_plugin",
            ),
            (
                config(
                    "request",
                    "builtin.request.requestHeaders",
                    json!({"headers":[{"name":"x-tag","value":"a"},{"name":"X-Tag","value":"b"}]}),
                ),
                "validation.pipeline.config",
            ),
            (
                config(
                    "request",
                    "builtin.request.requestHeaders",
                    json!({"user_agent":"invalid\nheader"}),
                ),
                "validation.pipeline.config",
            ),
            (
                config(
                    "recovery",
                    "builtin.recovery.retry",
                    json!({"retry_count":11}),
                ),
                "validation.pipeline.config",
            ),
            (
                config("recovery", "builtin.recovery.accountHealth", rule("retry")),
                "validation.pipeline.rules",
            ),
            (
                config("recovery", "builtin.recovery.stream", rule("next_account")),
                "validation.pipeline.rules",
            ),
            (
                config("recovery", "builtin.recovery.retry", json!({"rules":[{}]})),
                "validation.pipeline.rules",
            ),
        ] {
            assert_eq!(
                validate_failure_policy_config(&input).unwrap_err().code(),
                error,
                "{input}"
            );
        }
        for input in [
            config("recovery", "builtin.recovery.retry", rule("next_account")),
            config("recovery", "builtin.recovery.accountHealth", rule("ignore")),
            config("request", "pack:local.demo", json!({"extra":true})),
            r#"{"pipeline":{"version":1},"failure_policy":{"retry_count":2}}"#.into(),
        ] {
            validate_failure_policy_config(&input).unwrap();
        }
    }

    #[tokio::test]
    async fn updating_claude_slot_mappings_keeps_general_mappings() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Claude Routing",
            None,
            "ok",
            None,
            r#"{"api_key":"sk-test"}"#,
            &serde_json::json!({
                "base_url": "https://example.com",
                "interface_format": "anthropic",
                "model_mappings": [
                    {"from": "gpt-5", "to": "upstream-gpt"},
                    {"from": "claude-opus-alias", "to": "old-opus"},
                    {"from": "claude-subagent", "to": "old-sub"}
                ]
            })
            .to_string(),
            "{}",
        )
        .await
        .expect("create")
        .id;

        let slots = r#"[
            {"from":"claude-opus-alias","to":"new-opus","label":"Opus","supports_1m":true},
            {"from":"claude-haiku-alias","to":"new-haiku"}
        ]"#;
        let updated = update_claude_account_slot_mappings(&pool, &id, slots)
            .await
            .expect("update slots");
        let config: Value = serde_json::from_str(&updated.config_json).expect("config");
        let mappings = config["model_mappings"].as_array().expect("mappings");

        // General mapping survives; the old subagent role row is removed.
        assert_eq!(mappings.len(), 3);
        assert!(mappings.iter().any(|m| m["from"] == "gpt-5" && m["to"] == "upstream-gpt"));
        assert!(!mappings.iter().any(|m| m["from"] == "claude-subagent"));
        let opus = mappings.iter().find(|m| m["from"] == "claude-opus-alias").expect("opus");
        assert_eq!(opus["to"], "new-opus");
        assert_eq!(opus["supports_1m"], true);
        assert!(mappings.iter().any(|m| m["from"] == "claude-haiku-alias" && m["to"] == "new-haiku"));
    }

    #[tokio::test]
    async fn listing_accounts_reports_every_known_model_including_healthy_ones() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;

        let mut conn = pool.acquire().await.expect("conn");
        RouteCredentialModelRepository::record_transient_failure(
            &mut conn,
            &id,
            "upstream-sol",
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

        let credentials = RouteCredentialService::list(&pool, "codex".to_string())
            .await
            .expect("list");
        let states = &credentials[0].model_states;
        // Healthy models must be listed too, otherwise the UI cannot offer to
        // pause a model that has never failed.
        assert_eq!(states.len(), 2);
        let parked = states
            .iter()
            .find(|state| state.model_key == "upstream-sol")
            .expect("parked model");
        assert!(parked.cooldown_until.is_some());
        let healthy = states
            .iter()
            .find(|state| state.model_key == "upstream-glm")
            .expect("healthy model");
        assert_eq!(healthy.status, MODEL_STATUS_OK);
        assert!(healthy.cooldown_until.is_none());
        assert_eq!(healthy.aliases, vec!["glm-5.3".to_string()]);
    }

    #[tokio::test]
    async fn an_orphan_row_survives_a_mapping_removal_with_no_aliases() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;

        RouteCredentialModelRepository::set_status(
            &pool,
            &id,
            "upstream-gone",
            MODEL_STATUS_PAUSED,
        )
        .await
        .expect("pause a model that is not mapped any more");

        let credentials = RouteCredentialService::list(&pool, "codex".to_string())
            .await
            .expect("list");
        let orphan = credentials[0]
            .model_states
            .iter()
            .find(|state| state.model_key == "upstream-gone")
            .expect("orphan row is still reported");
        // Silently dropping the user's pause would be worse than showing a row
        // they can explicitly clear.
        assert!(orphan.aliases.is_empty());
        assert_eq!(orphan.status, MODEL_STATUS_PAUSED);
    }

    #[tokio::test]
    async fn setting_a_model_back_to_ok_removes_its_row() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;

        RouteCredentialService::set_model_status(
            &pool,
            id.clone(),
            "upstream-sol".to_string(),
            MODEL_STATUS_PAUSED.to_string(),
        )
        .await
        .expect("pause");
        let paused = RouteCredentialModelRepository::list_for_credentials(&pool, &[id.clone()])
            .await
            .expect("rows");
        assert_eq!(paused.len(), 1);

        RouteCredentialService::set_model_status(
            &pool,
            id.clone(),
            "upstream-sol".to_string(),
            MODEL_STATUS_OK.to_string(),
        )
        .await
        .expect("resume");
        assert!(
            RouteCredentialModelRepository::list_for_credentials(&pool, &[id])
                .await
                .expect("rows")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn setting_a_model_to_error_is_rejected() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;

        // `error` is reached only through a semantic failure streak.
        let error = RouteCredentialService::set_model_status(
            &pool,
            id,
            "upstream-sol".to_string(),
            MODEL_STATUS_ERROR.to_string(),
        )
        .await
        .expect_err("error is not a user-settable status");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.route_credential_model_status",
                ..
            }
        ));
    }

    #[test]
    fn accepts_empty_model_mappings() {
        assert!(validate_model_mappings("[]", false).is_ok());
    }

    #[test]
    fn validates_route_priority_range() {
        assert_eq!(validate_route_priority(1).unwrap(), 1);
        assert_eq!(validate_route_priority(5).unwrap(), 5);
        assert!(validate_route_priority(0).is_err());
        assert!(validate_route_priority(6).is_err());
    }

    #[test]
    fn validates_max_concurrency_lower_bound() {
        assert_eq!(validate_max_concurrency(1).unwrap(), 1);
        assert!(validate_max_concurrency(0).is_err());
        assert!(validate_max_concurrency(-1).is_err());
    }

    #[test]
    fn rejects_placeholder_model_mapping() {
        let error =
            validate_model_mappings(r#"[{"from":"gpt-5","to":"upstream-model"}]"#, false)
                .expect_err("placeholder should be rejected");

        match error {
            AppError::Validation { code, message, .. } => {
                assert_eq!(code, "validation.model_mapping");
                assert!(message.contains("upstream-model"));
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    /// 模态账号（视频 / 音频 / 生图）**不得配 fallback 映射**。
    ///
    /// 这是池不串味的关键：它们与文本账号共用同一批候选，而文本请求不做能力过滤，
    /// 只靠模型名精确匹配排除异类 —— `model_matches` 的判据却是「精确命中 **或**
    /// 存在 fallback」。所以一个配了 fallback 的模态账号会被任何模型名的文本请求命中。
    #[test]
    fn modality_accounts_may_not_declare_a_catch_all_mapping() {
        let with_fallback = format!(
            r#"[{{"from":"{}","to":"kling-v1","capabilities":["video.generate"]}}]"#,
            crate::models::route_credential::FALLBACK_MODEL_ALIAS
        );
        let error = validate_model_mappings(&with_fallback, true)
            .expect_err("catch-all on a video account must be rejected");
        assert_eq!(error.code(), "validation.model_mapping_no_fallback");

        // 同样的映射放在**文本**账号上仍然合法 —— catch-all 对文本池是有用功能
        assert!(validate_model_mappings(&with_fallback, false).is_ok());

        // 模态账号只列显式模型时通过
        assert!(validate_model_mappings(
            r#"[{"from":"kling-v1","to":"kling-v1","capabilities":["video.generate"]}]"#,
            true,
        )
        .is_ok());
    }

    /// `declares_modality_capability` 是上面那条校验的判据，三种模态都要认，
    /// 且大小写不敏感（与后端 SQL 谓词的 `lower(...) = ?` 对齐）。
    #[test]
    fn detects_modality_accounts_from_their_capabilities() {
        for capability in ["video.generate", "audio.generate", "image.generate"] {
            let encoded = format!(r#"[{{"from":"m","to":"m","capabilities":["{capability}"]}}]"#);
            assert!(declares_modality_capability(&encoded), "{capability}");
        }
        // 纯文本账号与脏配置都不算
        assert!(!declares_modality_capability(
            r#"[{"from":"gpt-5","to":"gpt-5"}]"#
        ));
        assert!(!declares_modality_capability("not json"));
        assert!(!declares_modality_capability("[]"));
    }

    #[test]
    fn validates_anthropic_api_key_field() {
        assert_eq!(
            validate_api_key_field(Some("ANTHROPIC_AUTH_TOKEN"), "anthropic").unwrap(),
            Some("ANTHROPIC_AUTH_TOKEN")
        );
        assert!(validate_api_key_field(Some("ANTHROPIC_AUTH_TOKEN"), "openai").is_err());
        assert!(validate_api_key_field(Some("bad"), "anthropic").is_err());
    }

    #[test]
    fn validate_interface_format_rejects_legacy_anthropic_alias() {
        let legacy = ["anthropic", "messages"].join("-");
        assert!(validate_interface_format(PlatformId::Claude, "anthropic").is_ok());
        assert!(validate_interface_format(PlatformId::Claude, &legacy).is_err());
    }

    #[test]
    fn official_import_parser_accepts_sub2api_k12_codex() {
        let text = r#"{
          "name": "tallisbisaccia737@hotmail.com",
          "type": "oauth",
          "platform": "openai",
          "credentials": {
            "type": "oauth",
            "email": "tallisbisaccia737@hotmail.com",
            "id_token": "id-token",
            "auth_mode": "agentIdentity",
            "plan_type": "k12",
            "account_id": "7fbe4da7-1fab-4f6d-8210-a1eba367f805",
            "workspace_id": "7fbe4da7-1fab-4f6d-8210-a1eba367f805",
            "agent_private_key": "private-key"
          }
        }"#;

        let parsed = parse_official_credentials_text(text).unwrap();

        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].email.as_deref(),
            Some("tallisbisaccia737@hotmail.com")
        );
        assert!(parsed[0].secret_payload_json.contains("private-key"));
        assert!(parsed[0]
            .config_json
            .contains("\"subscription_type\":\"k12\""));
    }

    #[test]
    fn official_import_parser_falls_back_to_cpa() {
        let text = r#"{"type":"codex","access_token":"at","refresh_token":"rt"}"#;

        let parsed = parse_official_credentials_text(text).unwrap();

        assert_eq!(parsed.len(), 1);
        assert!(parsed[0]
            .secret_payload_json
            .contains("\"access_token\":\"at\""));
        assert!(parsed[0].config_json.contains("\"raw_type\":\"codex\""));
    }

    #[tokio::test]
    async fn official_import_batch_name_is_optional_for_text_and_files() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        for batch_name in [None, Some("  ".to_string())] {
            let result = RouteCredentialService::import_official_text(
                &pool,
                ImportOfficialTextInput {
                    text: r#"{"type":"codex","access_token":"synthetic-text"}"#.to_string(),
                    batch_name,
                },
            )
            .await
            .unwrap();
            assert_eq!(result.imported.len(), 1);
            assert_eq!(result.imported[0].batch_id, None);
        }
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("credentials.json");
        std::fs::write(
            &path,
            r#"{"type":"codex","access_token":"synthetic-file"}"#,
        )
        .unwrap();
        let result = RouteCredentialService::import_official_files(
            &pool,
            ImportOfficialFilesInput {
                file_paths: vec![path.to_string_lossy().into_owned()],
                batch_name: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(result.imported.len(), 1);
        assert_eq!(result.imported[0].batch_id, None);
        let batches: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM batches")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(batches, 0);
    }

    #[tokio::test]
    async fn cpa_claude_subscription_import_keeps_claude_provider() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        // CPA wrapper 用 provider:"anthropic" 标记 Claude 订阅。厂商逐条从数据推断，
        // 落库必须标记 provider=claude，不能退回 openai。
        let text = r#"{
          "accounts": [
            {
              "provider": "anthropic",
              "email": "claude-sub@example.com",
              "credentials": {
                "access_token": "sk-ant-oat01-xxx",
                "refresh_token": "sk-ant-ort01-yyy"
              }
            }
          ]
        }"#;

        let result = RouteCredentialService::import_official_text(
            &pool,
            ImportOfficialTextInput {
                text: text.to_string(),
                batch_name: Some("CPA Claude".to_string()),
            },
        )
        .await
        .expect("import");

        assert!(result.failed.is_empty());
        assert_eq!(result.imported.len(), 1);
        let imported = &result.imported[0];
        assert_eq!(imported.kind, "official");
        assert_eq!(imported.platform, "codex", "统一池落库平台恒为 codex");
        assert_eq!(
            imported.provider, "claude",
            "CPA 导入的 Claude 订阅必须保留 claude 厂商，不能被当成 openai"
        );
        assert_eq!(imported.email.as_deref(), Some("claude-sub@example.com"));
        assert!(imported.secret_payload_json.contains("sk-ant-oat01-xxx"));
    }

    #[tokio::test]
    async fn official_text_import_accepts_sub2api_through_existing_entry() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let text = r#"{
          "name": "tallisbisaccia737@hotmail.com",
          "type": "oauth",
          "platform": "openai",
          "credentials": {
            "type": "oauth",
            "email": "tallisbisaccia737@hotmail.com",
            "id_token": "id-token",
            "auth_mode": "agentIdentity",
            "plan_type": "k12",
            "account_id": "7fbe4da7-1fab-4f6d-8210-a1eba367f805",
            "workspace_id": "7fbe4da7-1fab-4f6d-8210-a1eba367f805",
            "agent_private_key": "private-key"
          }
        }"#;

        let result = RouteCredentialService::import_official_text(
            &pool,
            ImportOfficialTextInput {
                text: text.to_string(),
                batch_name: Some("Sub2API K12".to_string()),
            },
        )
        .await
        .expect("import");

        assert!(result.failed.is_empty());
        assert_eq!(result.imported.len(), 1);
        let imported = &result.imported[0];
        assert_eq!(imported.platform, "codex");
        assert_eq!(imported.kind, "official");
        assert_eq!(
            imported.email.as_deref(),
            Some("tallisbisaccia737@hotmail.com")
        );
        assert_eq!(imported.subscription_type.as_deref(), Some("k12"));
        assert_eq!(imported.batch_name.as_deref(), Some("Sub2API K12"));
        assert!(imported.secret_payload_json.contains("private-key"));
        assert!(imported
            .config_json
            .contains("\"import_format\":\"sub2api\""));
    }

    #[tokio::test]
    async fn batch_import_accepts_mixed_oauth_and_api_key_cpa_items() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let text = r#"[
          {
            "type": "codex",
            "access_token": "oauth-access",
            "refresh_token": "oauth-refresh"
          },
          {
            "api-key": "sk-exported",
            "base-url": "https://api.example.invalid/v1",
            "x-ai-switch": {
              "format": "ai-switch.route-credential",
              "schema_version": 1,
              "platform": "codex",
              "kind": "api",
              "cpa_section": "codex-api-key",
              "display_name": "Exported API",
              "interface_format": "openai-responses"
            }
          },
          {
            "type": "codex-api-key",
            "api_key": "sk-legacy",
            "base_url": "https://api.example.invalid/v1"
          }
        ]"#;

        let result = RouteCredentialService::import_official_text(
            &pool,
            ImportOfficialTextInput {
                text: text.to_string(),
                batch_name: Some("Mixed CPA".to_string()),
            },
        )
        .await
        .expect("import");

        assert!(result.failed.is_empty());
        assert_eq!(result.imported.len(), 3);
        assert_eq!(
            result
                .imported
                .iter()
                .map(|credential| credential.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["official", "api", "api"]
        );
        assert_eq!(result.imported[1].display_name, "Exported API");
        assert!(result.imported[1]
            .secret_payload_json
            .contains("sk-exported"));
        assert!(result.imported[2].secret_payload_json.contains("sk-legacy"));
        assert!(result.imported[1].config_json.contains("openai-responses"));
        assert!(result
            .imported
            .iter()
            .all(|credential| credential.batch_name.as_deref() == Some("Mixed CPA")));
    }

    #[tokio::test]
    async fn mixed_vendor_cpa_list_imports_each_with_its_own_provider() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        // 用户场景：一个 CPA 列表同时含 Claude / OpenAI / Grok 订阅，无需选平台。
        let text = r#"{"accounts":[
          {"provider":"anthropic","email":"c@example.com","credentials":{"access_token":"sk-ant-oat01-c","refresh_token":"sk-ant-ort01-c"}},
          {"provider":"openai","email":"o@example.com","credentials":{"access_token":"at","refresh_token":"rt"}},
          {"provider":"xai","email":"g@example.com","credentials":{"access_token":"at","refresh_token":"rt"}}
        ]}"#;

        let result = RouteCredentialService::import_official_text(
            &pool,
            ImportOfficialTextInput {
                text: text.to_string(),
                batch_name: Some("Mixed vendors".to_string()),
            },
        )
        .await
        .expect("import");

        assert!(result.failed.is_empty());
        assert_eq!(result.imported.len(), 3);
        assert!(result
            .imported
            .iter()
            .all(|credential| credential.platform == "codex"));
        assert_eq!(
            result
                .imported
                .iter()
                .map(|credential| credential.provider.as_str())
                .collect::<Vec<_>>(),
            vec!["claude", "openai", "grok"],
            "each account keeps its own vendor provider"
        );
    }

    pub async fn page(
        pool: &SqlitePool,
        request: RouteCredentialPageRequest,
    ) -> Result<RouteCredentialPage, AppError> {
        let platform = PlatformId::parse(&request.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        RouteCredentialRepository::page(
            pool,
            RouteCredentialPageRequest {
                platform: platform.as_str().to_string(),
                ..request
            },
        )
        .await
    }

    pub async fn reorder(
        pool: &SqlitePool,
        input: ReorderRouteCredentialInput,
    ) -> Result<RouteCredentialPage, AppError> {
        let platform = PlatformId::parse(&input.platform)?;
        PlatformCapabilityService::require(platform, PlatformOperation::RouteCredentials)?;
        RouteCredentialRepository::reorder(
            pool,
            ReorderRouteCredentialInput {
                platform: platform.as_str().to_string(),
                ..input
            },
        )
        .await
    }

    #[tokio::test]
    async fn explicit_api_provider_survives_create_and_update_without_protocol_changes() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let input: CreateApiRouteCredentialInput = serde_json::from_value(json!({
            "platform": "codex", "display_name": "Relay", "api_key": "sk-test",
            "base_url": "https://relay.example/v1", "interface_format": "openai",
            "model_mappings_json": "[]", "provider": "packycode"
        })).unwrap();
        let created = RouteCredentialService::create_api(&pool, input).await.unwrap();
        assert_eq!(created.provider, "packycode");
        let update: UpdateRouteCredentialInput = serde_json::from_value(json!({
            "display_name": "Renamed relay", "email": null, "status": "ok",
            "route_priority": 3, "max_concurrency": 5,
            "secret_payload_json": created.secret_payload_json,
            "config_json": created.config_json, "preview_json": created.preview_json
        })).unwrap();
        let renamed = RouteCredentialService::update(&pool, created.id.clone(), update.clone()).await.unwrap();
        assert_eq!(renamed.provider, "packycode", "omitted provider must not erase source");
        let mut value = serde_json::to_value(update).unwrap();
        value["provider"] = json!("custom");
        let changed = RouteCredentialService::update(&pool, created.id, serde_json::from_value(value).unwrap()).await.unwrap();
        assert_eq!(changed.provider, "custom");
        assert_eq!(serde_json::from_str::<Value>(&changed.config_json).unwrap()["interface_format"], "openai");
    }

    #[tokio::test]
    async fn official_copy_preserves_vendor_and_rejects_provider_reassignment() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let official = RouteCredentialRepository::create(&pool, "claude", "official", "Subscription", None, "ok", None, "{}", "{}", "{}").await.unwrap();
        let copied = RouteCredentialService::copy(&pool, official.id.clone()).await.unwrap();
        assert_eq!(copied.provider, "claude");
        let update: UpdateRouteCredentialInput = serde_json::from_value(json!({
            "display_name": "Subscription", "email": null, "status": "ok", "route_priority": 3,
            "max_concurrency": 5, "secret_payload_json": "{}", "config_json": "{}", "preview_json": "{}",
            "provider": "openai"
        })).unwrap();
        assert!(RouteCredentialService::update(&pool, official.id, update).await.is_err(), "official source changes would invalidate authentication");
    }

    #[tokio::test]
    async fn create_api_credential_persists_fetched_models() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Cached models".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: Some(
                    r#"[{"id":" gpt-5 ","owned_by":" openai ","supports_1m":true}]"#.into(),
                ),
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config: serde_json::Value = serde_json::from_str(&created.config_json).expect("config");
        assert_eq!(
            config["fetched_models"],
            serde_json::json!([{
                "id": "gpt-5",
                "owned_by": "openai",
                "supports_1m": true
            }])
        );
    }

    #[tokio::test]
    async fn create_api_credential_rejects_invalid_fetched_models() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let error = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Invalid cache".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: Some(r#"[{"id":"   "}]"#.into()),
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect_err("invalid cache must fail");

        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.fetched_models",
                ..
            }
        ));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .expect("credential count");
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn copy_route_credential_appends_date_to_display_name() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Team Account".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: Some(r#"[{"id":"gpt-5","owned_by":"openai"}]"#.into()),
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let copied = RouteCredentialService::copy(&pool, created.id.clone())
            .await
            .expect("copy");

        assert_ne!(copied.id, created.id);
        assert_eq!(copied.platform, created.platform);
        assert_eq!(copied.kind, created.kind);
        assert_eq!(copied.secret_payload_json, created.secret_payload_json);
        assert_eq!(copied.config_json, created.config_json);
        assert!(
            copied.display_name.starts_with("Team Account "),
            "unexpected display name: {}",
            copied.display_name
        );
        assert_eq!(copied.display_name.len(), "Team Account YYYY-MM-DD".len());
    }

    #[tokio::test]
    async fn copy_api_credential_within_platform_without_options_preserves_legacy_payloads() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Legacy API",
            None,
            "ok",
            None,
            r#"{"key":"legacy-secret"}"#,
            r#"not-json"#,
            r#"legacy-preview"#,
        )
        .await
        .expect("create legacy credential");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput::default(),
        )
        .await
        .expect("legacy copy");

        assert_eq!(copied.secret_payload_json, "{\"key\":\"legacy-secret\"}");
        assert_eq!(copied.config_json, "not-json");
        assert_eq!(copied.preview_json, "legacy-preview");
    }

    #[tokio::test]
    async fn copy_api_credential_to_claude_converts_compatible_fields() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Cross-platform API".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com/v1/".into(),
                interface_format: "openai".into(),
                model_mappings_json: r#"[{"from":"gpt-5","to":"vendor-gpt-5"}]"#.into(),
                fetched_models_json: Some(r#"[{"id":"gpt-5"}]"#.into()),
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: Some(true),
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: Some("shared-client/1.0".into()),
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");
        let mut source_config: Value =
            serde_json::from_str(&source.config_json).expect("source config");
        source_config["failure_policy"] = json!({
            "retry_count": 4,
            "retry_interval_ms": 500,
            "semantic_error_threshold": 20,
        });
        source_config["recovery"] = json!({
            "mode": "scheduled",
            "times": ["08:00"],
        });
        source_config["turn_reminder"] = json!(true);
        sqlx::query("UPDATE route_credentials SET config_json = ? WHERE id = ?")
            .bind(source_config.to_string())
            .bind(&source.id)
            .execute(&pool)
            .await
            .expect("seed source config");
        RoutePoolRepository::replace_members(&pool, "codex", std::slice::from_ref(&source.id))
            .await
            .expect("seed source pool");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("claude".into()),
                api_key: Some("sk-override".into()),
            },
        )
        .await
        .expect("cross-platform copy");

        // 统一账号池（G-P8 P4a）：复制的账号也落在唯一池；跨平台语义只剩
        // 接口协议转换（interface_format → anthropic）。
        assert_eq!(copied.platform, "codex");
        assert_eq!(copied.kind, "api");
        assert_eq!(
            serde_json::from_str::<Value>(&copied.secret_payload_json).expect("copied secret"),
            json!({ "api_key": "sk-override" })
        );
        let config: Value = serde_json::from_str(&copied.config_json).expect("copied config");
        assert_eq!(config["base_url"], "https://api.example.com");
        assert_eq!(config["interface_format"], "anthropic");
        assert_eq!(config["headers"], source_config["headers"]);
        assert_eq!(config["failure_policy"], source_config["failure_policy"]);
        assert_eq!(config["recovery"], source_config["recovery"]);
        assert!(config.get("model_mappings").is_none());
        assert!(config.get("fetched_models").is_none());
        assert!(config.get("responses_custom_tool_compat").is_none());
        assert!(config.get("turn_reminder").is_none());
        assert!(RoutePoolRepository::list_member_ids(&pool, "claude")
            .await
            .expect("target pool")
            .contains(&copied.id));
    }

    #[tokio::test]
    async fn copy_api_credential_to_codex_adds_v1_and_keeps_original_key() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "claude".into(),
                display_name: "Claude API".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com".into(),
                interface_format: "anthropic".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: Some("ANTHROPIC_AUTH_TOKEN".into()),
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("codex".into()),
                api_key: Some("   ".into()),
            },
        )
        .await
        .expect("cross-platform copy");

        let secret: Value =
            serde_json::from_str(&copied.secret_payload_json).expect("copied secret");
        let config: Value = serde_json::from_str(&copied.config_json).expect("copied config");
        assert_eq!(secret["api_key"], "sk-source");
        assert_eq!(config["base_url"], "https://api.example.com/v1");
        assert_eq!(config["interface_format"], "openai");
        assert!(config.get("api_key_field").is_none());
    }

    #[tokio::test]
    async fn copy_api_credential_within_platform_can_override_api_key() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Same-platform API".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: r#"[{"from":"gpt-5","to":"vendor-gpt-5"}]"#.into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("codex".into()),
                api_key: Some("sk-override".into()),
            },
        )
        .await
        .expect("same-platform copy");

        let secret: Value =
            serde_json::from_str(&copied.secret_payload_json).expect("copied secret");
        assert_eq!(secret["api_key"], "sk-override");
        assert_eq!(copied.config_json, source.config_json);
        assert!(copied.preview_json.contains("sk-override"));
    }

    #[tokio::test]
    async fn copy_route_credential_preserves_compatible_routing_settings() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Configured API".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");
        sqlx::query(
            "UPDATE route_credentials
             SET route_priority = ?, max_concurrency = ?
             WHERE id = ?",
        )
        .bind(1_i64)
        .bind(7_i64)
        .bind(&source.id)
        .execute(&pool)
        .await
        .expect("configure routing settings");

        let copied = RouteCredentialService::copy(&pool, source.id)
            .await
            .expect("copy");

        assert_eq!(copied.route_priority, 1);
        assert_eq!(copied.max_concurrency, 7);
    }

    #[tokio::test]
    async fn copy_api_credential_to_platform_without_default_dialect_keeps_source_shape() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Custom API".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com/custom".into(),
                interface_format: "openai-responses".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: Some(true),
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("opencode".into()),
                api_key: None,
            },
        )
        .await
        .expect("cross-platform copy");

        let config: Value = serde_json::from_str(&copied.config_json).expect("copied config");
        assert_eq!(config["base_url"], "https://api.example.com/custom");
        assert_eq!(config["interface_format"], "openai-responses");
    }

    #[tokio::test]
    async fn copy_api_credential_to_another_platform_preserves_balance_query_settings() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Configured Balance".into(),
                api_key: "sk-source".into(),
                base_url: "https://api.example.com/custom".into(),
                interface_format: "openai-responses".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: Some("new_api".into()),
                relay_balance_access_token: Some("pat-panel-token".into()),
                relay_balance_access_token_user_id: Some("42".into()),
                provider: None,
            },
        )
        .await
        .expect("create");

        let mut source_config: Value =
            serde_json::from_str(&source.config_json).expect("source config");
        source_config[RELAY_BALANCE_CONFIG_KEY] = json!({
            "provider": "custom",
            "endpoint": "https://panel.example.com/usage",
            "remaining_path": "data.remaining",
            "used_path": "data.used",
            "limit_path": "data.limit",
            "plan_path": "data.plan",
            "unit": "USD",
            "divisor": 1000.0
        });
        sqlx::query("UPDATE route_credentials SET config_json = ? WHERE id = ?")
            .bind(source_config.to_string())
            .bind(&source.id)
            .execute(&pool)
            .await
            .expect("configure balance query");

        let copied = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("opencode".into()),
                api_key: Some("sk-copy".into()),
            },
        )
        .await
        .expect("cross-platform copy");

        let copied_config: Value =
            serde_json::from_str(&copied.config_json).expect("copied config");
        let copied_secret: Value =
            serde_json::from_str(&copied.secret_payload_json).expect("copied secret");

        assert_eq!(
            copied_config[RELAY_BALANCE_CONFIG_KEY],
            source_config[RELAY_BALANCE_CONFIG_KEY]
        );
        assert_eq!(
            copied_secret[RELAY_BALANCE_ACCESS_TOKEN_KEY],
            "pat-panel-token"
        );
        assert_eq!(copied_secret[RELAY_BALANCE_ACCESS_TOKEN_USER_ID_KEY], "42");
    }

    #[tokio::test]
    async fn copy_official_credential_to_another_platform_is_rejected() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let source = RouteCredentialRepository::create(
            &pool,
            "codex",
            "official",
            "Official Account",
            Some("team@example.com".into()),
            "ok",
            None,
            r#"{"access_token":"at"}"#,
            r#"{"type":"codex"}"#,
            "{}",
        )
        .await
        .expect("create official");

        let error = RouteCredentialService::copy_with_options(
            &pool,
            source.id,
            CopyRouteCredentialInput {
                target_platform: Some("claude".into()),
                api_key: None,
            },
        )
        .await
        .expect_err("official cross-platform copy must fail");

        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.official_cross_platform_copy",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn copy_route_credential_inherits_pool_membership() {
        use crate::database::repositories::route_pool_repository::RoutePoolRepository;

        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Pooled Account".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        RoutePoolRepository::replace_members(&pool, "codex", std::slice::from_ref(&source.id))
            .await
            .expect("seed pool member");

        let copied = RouteCredentialService::copy(&pool, source.id.clone())
            .await
            .expect("copy");

        let members = RoutePoolRepository::list_member_ids(&pool, "codex")
            .await
            .expect("members");
        assert!(
            members.contains(&copied.id),
            "copy of a pool member should also be in the pool: {members:?}"
        );
    }

    #[tokio::test]
    async fn copy_route_credential_stays_out_of_pool_when_source_is_out() {
        use crate::database::repositories::route_pool_repository::RoutePoolRepository;

        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let source = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Solo Account".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let copied = RouteCredentialService::copy(&pool, source.id.clone())
            .await
            .expect("copy");

        let members = RoutePoolRepository::list_member_ids(&pool, "codex")
            .await
            .expect("members");
        assert!(
            !members.contains(&copied.id),
            "copy of a non-pool source should remain out of the pool: {members:?}"
        );
    }

    #[tokio::test]
    async fn create_api_credential_persists_responses_encrypted_content_cleanup() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        for enabled in [None, Some(false), Some(true)] {
            let mut input = json!({
                "platform": "codex", "display_name": "Cleanup Relay", "api_key": "sk-test",
                "base_url": "https://api.example.com/v1", "interface_format": "openai-responses",
                "model_mappings_json": "[]"
            });
            if let Some(enabled) = enabled {
                input["responses_encrypted_content_cleanup"] = json!(enabled);
            }
            let created = RouteCredentialService::create_api(
                &pool,
                serde_json::from_value(input).expect("input"),
            )
            .await
            .expect("create");
            let config: Value = serde_json::from_str(&created.config_json).expect("config");
            assert_eq!(
                config["responses_encrypted_content_cleanup"],
                json!(enabled.unwrap_or(false))
            );
        }
    }

    #[tokio::test]
    async fn create_api_credential_persists_responses_encrypted_content_aggressive_strip() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        for aggressive in [None, Some(false), Some(true)] {
            let mut input = json!({
                "platform": "codex", "display_name": "Aggressive Cleanup Relay",
                "api_key": "sk-test", "base_url": "https://api.example.com/v1",
                "interface_format": "openai-responses", "model_mappings_json": "[]"
            });
            if let Some(aggressive) = aggressive {
                input["responses_encrypted_content_aggressive_strip"] = json!(aggressive);
            }
            let created = RouteCredentialService::create_api(
                &pool,
                serde_json::from_value(input).expect("input"),
            )
            .await
            .expect("create");
            let config: Value = serde_json::from_str(&created.config_json).expect("config");
            assert_eq!(
                config["responses_encrypted_content_aggressive_strip"],
                json!(aggressive.unwrap_or(false))
            );
        }
    }

    #[tokio::test]
    async fn create_api_credential_persists_responses_custom_tool_compat() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Xiaomi Relay".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.xiaomi.example/v1".into(),
                interface_format: "openai-responses".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: Some(true),
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config: serde_json::Value = serde_json::from_str(&created.config_json).expect("config");
        assert_eq!(
            config["responses_custom_tool_compat"],
            serde_json::json!(true)
        );
    }

    #[tokio::test]
    async fn create_api_credential_defaults_responses_custom_tool_compat_off() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Default Relay".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai-responses".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config: serde_json::Value = serde_json::from_str(&created.config_json).expect("config");
        assert_eq!(
            config["responses_custom_tool_compat"],
            serde_json::json!(false)
        );
    }

    #[tokio::test]
    async fn create_api_credential_persists_user_agent_header() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "grok".into(),
                display_name: "Grok UA".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.x.ai/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: Some("  MyGrokClient/9.9.9  ".into()),
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config: serde_json::Value = serde_json::from_str(&created.config_json).expect("config");
        assert_eq!(
            config["headers"]["User-Agent"],
            serde_json::json!("MyGrokClient/9.9.9")
        );
    }

    #[tokio::test]
    async fn create_api_credential_omits_user_agent_when_empty() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "No UA".into(),
                api_key: "sk-test".into(),
                base_url: "https://api.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: Some("   ".into()),
                relay_balance_provider: None,
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config: serde_json::Value = serde_json::from_str(&created.config_json).expect("config");
        assert!(config.get("headers").is_none());
    }

    #[tokio::test]
    async fn archive_and_restore_batch_preserves_pool_membership() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");
        let first = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "First",
            None,
            "ok",
            None,
            r#"{"api_key":"first"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[]}"#,
            "{}",
        )
        .await
        .expect("first");
        let second = RouteCredentialRepository::create(
            &pool,
            "codex",
            "api",
            "Second",
            None,
            "ok",
            None,
            r#"{"api_key":"second"}"#,
            r#"{"base_url":"https://example.com","interface_format":"openai","model_mappings":[]}"#,
            "{}",
        )
        .await
        .expect("second");
        crate::database::repositories::route_pool_repository::RoutePoolRepository::replace_members(
            &pool,
            "codex",
            std::slice::from_ref(&first.id),
        )
        .await
        .expect("pool membership");

        RouteCredentialService::archive(&pool, vec![first.id.clone(), second.id.clone()])
            .await
            .expect("archive");
        // Archiving now stamps the audit marker AND moves the account into the
        // reserved `codex-archived` group, so it leaves the active group.
        assert!(RouteCredentialRepository::get(&pool, &first.id)
            .await
            .expect("first archived")
            .archived_at
            .is_some());
        assert!(
            crate::database::repositories::route_pool_repository::RoutePoolRepository::list_member_ids(
                &pool,
                "codex",
            )
            .await
            .expect("members")
            .is_empty(),
            "archived accounts leave the active group",
        );
        for id in [&first.id, &second.id] {
            assert_eq!(
                crate::database::repositories::route_pool_repository::RoutePoolRepository::group_id_for_account(
                    &pool, "codex", id,
                )
                .await
                .expect("group id")
                .as_deref(),
                Some("codex-archived"),
            );
        }

        RouteCredentialService::restore(&pool, vec![first.id.clone(), second.id.clone()])
            .await
            .expect("restore");
        // Restoring clears the marker AND moves the account into `codex-out`
        // (未入池), ready for the user to reassign it to an active group.
        assert!(RouteCredentialRepository::get(&pool, &first.id)
            .await
            .expect("first restored")
            .archived_at
            .is_none());
        for id in [&first.id, &second.id] {
            assert_eq!(
                crate::database::repositories::route_pool_repository::RoutePoolRepository::group_id_for_account(
                    &pool, "codex", id,
                )
                .await
                .expect("group id")
                .as_deref(),
                Some("codex-out"),
            );
        }
    }

    #[tokio::test]
    async fn create_api_credential_stores_the_relay_balance_provider() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Relay".into(),
                api_key: "sk-test".into(),
                base_url: "https://panel.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: Some("new_api".into()),
                relay_balance_access_token: None,
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let config = serde_json::from_str::<Value>(&created.config_json).expect("config");
        assert_eq!(
            config["relay_balance"]["provider"].as_str(),
            Some("new_api")
        );
    }

    /// The panel access token is a credential, so it lands in the secret payload
    /// next to the api_key rather than in the config block — that is what earns it
    /// the masking a paired phone gets on its way to a non-primary client.
    #[tokio::test]
    async fn create_api_credential_stores_the_panel_access_token_as_a_secret() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        let created = RouteCredentialService::create_api(
            &pool,
            CreateApiRouteCredentialInput {
                platform: "codex".into(),
                display_name: "Relay".into(),
                api_key: "sk-test".into(),
                base_url: "https://panel.example.com/v1".into(),
                interface_format: "openai".into(),
                model_mappings_json: "[]".into(),
                fetched_models_json: None,
                api_key_field: None,
                preview_json: None,
                batch_id: None,
                responses_custom_tool_compat: None,
                responses_plaintext_reasoning_compat: None,
                request_brotli_compression: None,
                responses_encrypted_content_cleanup: None,
                responses_cross_resource_strip: None,
                responses_encrypted_content_aggressive_strip: None,
                force_reasoning_content: None,
                content_rejection_compat: None,
                user_agent: None,
                relay_balance_provider: Some("new_api".into()),
                relay_balance_access_token: Some("  pat-panel-token  ".into()),
                relay_balance_access_token_user_id: None,
                provider: None,
            },
        )
        .await
        .expect("create");

        let secret = serde_json::from_str::<Value>(&created.secret_payload_json).expect("secret");
        assert_eq!(secret["api_key"].as_str(), Some("sk-test"));
        assert_eq!(
            secret["relay_balance_access_token"].as_str(),
            Some("pat-panel-token"),
            "trimmed, like every other pasted credential"
        );
        assert!(
            !created.config_json.contains("pat-panel-token"),
            "a secret must not ride along in the config: {}",
            created.config_json
        );
    }

    #[tokio::test]
    async fn create_api_credential_omits_a_blank_panel_access_token() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        for token in [None, Some(String::new()), Some("   ".to_string())] {
            let created = RouteCredentialService::create_api(
                &pool,
                CreateApiRouteCredentialInput {
                    platform: "codex".into(),
                    display_name: "Relay".into(),
                    api_key: "sk-test".into(),
                    base_url: "https://panel.example.com/v1".into(),
                    interface_format: "openai".into(),
                    model_mappings_json: "[]".into(),
                    fetched_models_json: None,
                    api_key_field: None,
                    preview_json: None,
                    batch_id: None,
                    responses_custom_tool_compat: None,
                    responses_plaintext_reasoning_compat: None,
                    request_brotli_compression: None,
                    responses_encrypted_content_cleanup: None,
                    responses_cross_resource_strip: None,
                    responses_encrypted_content_aggressive_strip: None,
                    force_reasoning_content: None,
                    content_rejection_compat: None,
                    user_agent: None,
                    relay_balance_provider: Some("new_api".into()),
                    relay_balance_access_token: token.clone(),
                    relay_balance_access_token_user_id: None,
                provider: None,
                },
            )
            .await
            .expect("create");

            let secret =
                serde_json::from_str::<Value>(&created.secret_payload_json).expect("secret");
            assert!(
                secret.get("relay_balance_access_token").is_none(),
                "an empty box must not leave a key behind ({token:?})"
            );
        }
    }

    #[tokio::test]
    async fn create_api_credential_leaves_balance_querying_off_by_default() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        for provider in [None, Some("none".to_string()), Some("  ".to_string())] {
            let created = RouteCredentialService::create_api(
                &pool,
                CreateApiRouteCredentialInput {
                    platform: "codex".into(),
                    display_name: "Relay".into(),
                    api_key: "sk-test".into(),
                    base_url: "https://panel.example.com/v1".into(),
                    interface_format: "openai".into(),
                    model_mappings_json: "[]".into(),
                    fetched_models_json: None,
                    api_key_field: None,
                    preview_json: None,
                    batch_id: None,
                    responses_custom_tool_compat: None,
                    responses_plaintext_reasoning_compat: None,
                    request_brotli_compression: None,
                    responses_encrypted_content_cleanup: None,
                    responses_cross_resource_strip: None,
                    responses_encrypted_content_aggressive_strip: None,
                    force_reasoning_content: None,
                    content_rejection_compat: None,
                    user_agent: None,
                    relay_balance_provider: provider.clone(),
                    relay_balance_access_token: None,
                    relay_balance_access_token_user_id: None,
                provider: None,
                },
            )
            .await
            .expect("create");

            let config = serde_json::from_str::<Value>(&created.config_json).expect("config");
            assert!(
                config.get("relay_balance").is_none(),
                "provider {provider:?} must not write the block"
            );
        }
    }

    #[tokio::test]
    async fn create_api_credential_rejects_an_unconfigurable_custom_provider() {
        let pool = crate::database::create_memory_pool().await.expect("pool");
        crate::database::run_migrations(&pool)
            .await
            .expect("migrations");

        for provider in ["custom", "nope"] {
            let error = RouteCredentialService::create_api(
                &pool,
                CreateApiRouteCredentialInput {
                    platform: "codex".into(),
                    display_name: "Relay".into(),
                    api_key: "sk-test".into(),
                    base_url: "https://panel.example.com/v1".into(),
                    interface_format: "openai".into(),
                    model_mappings_json: "[]".into(),
                    fetched_models_json: None,
                    api_key_field: None,
                    preview_json: None,
                    batch_id: None,
                    responses_custom_tool_compat: None,
                    responses_plaintext_reasoning_compat: None,
                    request_brotli_compression: None,
                    responses_encrypted_content_cleanup: None,
                    responses_cross_resource_strip: None,
                    responses_encrypted_content_aggressive_strip: None,
                    force_reasoning_content: None,
                    content_rejection_compat: None,
                    user_agent: None,
                    relay_balance_provider: Some(provider.into()),
                    relay_balance_access_token: None,
                    relay_balance_access_token_user_id: None,
                provider: None,
                },
            )
            .await
            .expect_err("must be rejected");
            assert!(matches!(
                error,
                AppError::Validation {
                    code: "validation.relay_balance_provider",
                    ..
                }
            ));
        }
    }

    async fn cooling_credential(pool: &SqlitePool) -> String {
        let id = dual_model_credential(pool).await;
        RouteCredentialRepository::record_transient_failure(
            pool,
            &id,
            "transport",
            "connection reset",
            None,
            crate::models::route_credential_model::FailureScope::Account,
        )
        .await
        .expect("record failure");
        RouteCredentialRepository::set_cooldown_until(pool, &id, Some("2099-01-01T00:00:00+00:00"))
            .await
            .expect("park");
        id
    }

    #[tokio::test]
    async fn setting_a_shorter_cooldown_keeps_the_failure_count_visible() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = cooling_credential(&pool).await;

        let updated = RouteCredentialService::set_cooldown(&pool, id, 60)
            .await
            .expect("set cooldown");

        let deadline = DateTime::parse_from_rfc3339(
            updated
                .cooldown_until
                .as_deref()
                .expect("cooldown deadline"),
        )
        .expect("rfc3339");
        let remaining = deadline.with_timezone(&Utc) - Utc::now();
        assert!(
            remaining.num_seconds() > 50 && remaining.num_seconds() <= 60,
            "expected ~60s left, got {remaining}"
        );
        assert_eq!(updated.next_retry_at, updated.cooldown_until);
        assert_eq!(updated.transient_failure_count, 1);
    }

    #[tokio::test]
    async fn a_zero_second_cooldown_lifts_the_wait_but_keeps_the_record() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = cooling_credential(&pool).await;

        let updated = RouteCredentialService::set_cooldown(&pool, id, 0)
            .await
            .expect("lift cooldown");

        assert!(updated.cooldown_until.is_none());
        assert!(updated.next_retry_at.is_none());
        // The row still reports 错误 1 次 — the account is selectable again, but
        // nothing has proved it healthy.
        assert_eq!(updated.transient_failure_count, 1);
        assert_eq!(updated.last_failure_kind.as_deref(), Some("transport"));
    }

    #[tokio::test]
    async fn out_of_range_cooldown_seconds_are_rejected() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;

        for seconds in [-1, i64::from(MAX_ROUTE_CREDENTIAL_COOLDOWN_SECONDS) + 1] {
            let error = RouteCredentialService::set_cooldown(&pool, id.clone(), seconds)
                .await
                .expect_err("out of range");
            assert!(matches!(
                error,
                AppError::Validation {
                    code: "validation.route_credential_cooldown_seconds",
                    ..
                }
            ));
        }
    }

    #[tokio::test]
    async fn clearing_the_failure_state_resets_the_account_but_not_its_models() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = cooling_credential(&pool).await;
        let mut conn = pool.acquire().await.expect("conn");
        RouteCredentialModelRepository::record_transient_failure(
            &mut conn,
            &id,
            "upstream-sol",
            "upstream_status",
            "rate limited",
            None,
            Some(600),
            Some(429),
            10,
            true,
        )
        .await
        .expect("park model");
        drop(conn);

        let updated = RouteCredentialService::clear_failure_state(&pool, id)
            .await
            .expect("clear");

        assert!(updated.cooldown_until.is_none());
        assert!(updated.next_retry_at.is_none());
        assert_eq!(updated.transient_failure_count, 0);
        assert!(updated.last_failure_kind.is_none());
        assert!(updated.last_failure_message.is_none());
        // The per-model row has its own 解除; the account button must not reach
        // across and vouch for a model that failed on its own.
        let parked = updated
            .model_states
            .iter()
            .find(|state| state.model_key == "upstream-sol")
            .expect("model row");
        assert!(parked.cooldown_until.is_some());
    }

    #[tokio::test]
    async fn updating_a_claude_mapping_refreshes_the_saas_catalog() {
        let pool = crate::saas::repository::test_pool().await;
        crate::saas::repository::insert_claude_sync_fixture(&pool).await;
        // Keep a single account so the mapping change is unambiguous.
        sqlx::query("DELETE FROM route_pool_members WHERE route_credential_id='claude-sync-opus'")
            .execute(&pool)
            .await
            .expect("drop second member");
        sqlx::query("DELETE FROM route_credentials WHERE id='claude-sync-opus'")
            .execute(&pool)
            .await
            .expect("drop second credential");

        // Seed an enabled, priced provider-sonnet row via the sync service.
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

        let current = RouteCredentialRepository::get(&pool, "claude-sync-sonnet")
            .await
            .expect("credential");
        RouteCredentialService::update(
            &pool,
            current.id.clone(),
            UpdateRouteCredentialInput {
                provider: None,
                display_name: current.display_name.clone(),
                email: current.email.clone(),
                status: current.status.clone(),
                route_priority: current.route_priority,
                max_concurrency: current.max_concurrency,
                secret_payload_json: current.secret_payload_json.clone(),
                config_json: serde_json::json!({
                    "model_mappings": [
                        {"from": "claude-sonnet-alias", "to": "provider-opus", "supports_1m": true}
                    ]
                })
                .to_string(),
                preview_json: current.preview_json.clone(),
            },
        )
        .await
        .expect("update");

        let stale: String = sqlx::query_scalar(
            "SELECT sync_state FROM saas_group_models
             WHERE group_id='claude-saas' AND model='provider-sonnet'",
        )
        .fetch_one(&pool)
        .await
        .expect("stale row");
        assert_eq!(stale, "stale");

        let pending: String = sqlx::query_scalar(
            "SELECT sync_state FROM saas_group_models
             WHERE group_id='claude-saas' AND model='provider-opus'",
        )
        .fetch_one(&pool)
        .await
        .expect("new row");
        assert_eq!(pending, "pending_pricing");
    }

    /// 备份分组一键清理会删掉 `<platform>-out` / `<platform>-archived`；这两个
    /// 保留组是 archive/restore 的固定落点，组缺失时必须按固定 ID 自动重建，
    /// 否则清理后再点归档/恢复就是 `route_pool_group_not_found`。
    /// 主迁移默认建好 `codex-*` 保留组；模拟"清理后"的状态：软删/删掉指定组。
    async fn remove_reserved_group(pool: &SqlitePool, id: &str, soft_only: bool) {
        if soft_only {
            let now = chrono::Utc::now().to_rfc3339();
            sqlx::query("UPDATE route_pool_groups SET deleted_at = ? WHERE id = ?")
                .bind(&now)
                .bind(id)
                .execute(pool)
                .await
                .expect("soft-delete reserved group");
        } else {
            sqlx::query("DELETE FROM route_pool_groups WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await
                .expect("drop reserved group");
        }
    }

    async fn group_exists(pool: &SqlitePool, id: &str) -> bool {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM route_pool_groups WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("group exists")
        == 1
    }

    #[tokio::test]
    async fn archiving_after_cleanup_rebuilds_the_reserved_group() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;
        remove_reserved_group(&pool, "codex-archived", false).await;
        assert!(!group_exists(&pool, "codex-archived").await);

        RouteCredentialService::archive(&pool, vec![id.clone()]).await.unwrap();

        assert!(group_exists(&pool, "codex-archived").await);
        let members: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM route_pool_members WHERE group_id = 'codex-archived'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(members, 1, "the archived account lands in the rebuilt group");
        let archived: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM route_credentials WHERE id = ? AND archived_at IS NOT NULL",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(archived, 1);
    }

    #[tokio::test]
    async fn restoring_after_cleanup_rebuilds_the_out_group() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let id = dual_model_credential(&pool).await;
        RouteCredentialService::archive(&pool, vec![id.clone()]).await.unwrap();
        sqlx::query("DELETE FROM route_pool_groups WHERE id = 'codex-out'")
            .execute(&pool)
            .await
            .unwrap();

        RouteCredentialService::restore(&pool, vec![id.clone()]).await.unwrap();

        assert!(group_exists(&pool, "codex-out").await);
        let members: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM route_pool_members WHERE group_id = 'codex-out'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(members, 1);
    }

    #[tokio::test]
    async fn resurrects_a_soft_deleted_reserved_group() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        remove_reserved_group(&pool, "codex-archived", true).await;
        let id = dual_model_credential(&pool).await;

        RouteCredentialService::archive(&pool, vec![id.clone()]).await.unwrap();

        assert!(group_exists(&pool, "codex-archived").await);
        let members: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM route_pool_members WHERE group_id = 'codex-archived'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(members, 1);
    }
}

#[cfg(test)]
mod plaintext_reasoning_setting_tests {
    use super::*;
    use crate::database::{create_memory_pool, run_migrations};

    #[tokio::test]
    async fn plaintext_reasoning_modes_round_trip_and_old_clients_remain_auto() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        for mode in [None, Some("on"), Some("off"), Some("auto")] {
            let mut input = json!({"platform":"codex","display_name":"fixture","api_key":"sk-test","base_url":"https://anyrouter.top/v1","interface_format":"openai-responses","model_mappings_json":"[]"});
            if let Some(mode) = mode {
                input["responses_plaintext_reasoning_compat"] = json!(mode);
            }
            let row =
                RouteCredentialService::create_api(&pool, serde_json::from_value(input).unwrap())
                    .await
                    .unwrap();
            let config: Value = serde_json::from_str(&row.config_json).unwrap();
            assert_eq!(
                config
                    .get("responses_plaintext_reasoning_compat")
                    .and_then(Value::as_str),
                mode
            );
        }
        // 更新入口也必须拒绝非法值，且失败不能覆盖已保存设置。
        let input = json!({"platform":"codex","display_name":"fixture","api_key":"sk-test","base_url":"https://anyrouter.top/v1","interface_format":"openai-responses","model_mappings_json":"[]","responses_plaintext_reasoning_compat":"off"});
        let row = RouteCredentialService::create_api(&pool, serde_json::from_value(input).unwrap())
            .await
            .unwrap();
        let mut update = json!({"display_name":row.display_name,"email":row.email,"status":row.status,"route_priority":row.route_priority,"max_concurrency":row.max_concurrency,"secret_payload_json":row.secret_payload_json,"config_json":r#"{"responses_plaintext_reasoning_compat":"on","keep":"yes"}"#,"preview_json":row.preview_json});
        let changed = RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update.clone()).unwrap(),
        )
        .await
        .unwrap();
        let stored: Value = serde_json::from_str(&changed.config_json).unwrap();
        assert_eq!(stored["responses_plaintext_reasoning_compat"], "on");
        update["config_json"] = json!(r#"{"responses_plaintext_reasoning_compat":true}"#);
        assert!(RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update).unwrap()
        )
        .await
        .is_err());
        assert_eq!(
            RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
            changed.config_json
        );
        let input = json!({"platform":"codex","display_name":"fixture","api_key":"sk-test","base_url":"https://anyrouter.top/v1","interface_format":"openai-responses","model_mappings_json":"[]","responses_plaintext_reasoning_compat":"bogus"});
        let input = serde_json::from_value(input).unwrap();
        assert!(RouteCredentialService::create_api(&pool, input)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn enable_force_reasoning_content_persists_flag_and_is_idempotent() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let input = json!({
            "platform": "codex",
            "display_name": "fixture",
            "api_key": "sk-test",
            "base_url": "https://anyrouter.top/v1",
            "interface_format": "openai-responses",
            "model_mappings_json": "[]"
        });
        let row = RouteCredentialService::create_api(&pool, serde_json::from_value(input).unwrap())
            .await
            .unwrap();
        let config0: Value = serde_json::from_str(&row.config_json).unwrap();
        assert!(config0.get("force_reasoning_content").is_none());

        RouteCredentialService::enable_force_reasoning_content(&pool, &row.id)
            .await
            .unwrap();
        let stored: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert_eq!(stored["force_reasoning_content"], true);

        // 幂等：重复调用不报错，且既有 config 不被覆盖。
        RouteCredentialService::enable_force_reasoning_content(&pool, &row.id)
            .await
            .unwrap();
        let stored2: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert_eq!(stored2["force_reasoning_content"], true);
        assert!(stored2["base_url"].as_str().unwrap().contains("anyrouter"));
    }

    /// 图片超限的自愈开关与推理自愈同一套：一次写入，之后每次请求都生效。
    #[tokio::test]
    async fn enable_image_limit_compat_persists_the_switch_and_is_idempotent() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let input = json!({
            "platform": "codex",
            "display_name": "fixture",
            "api_key": "sk-test",
            "base_url": "https://anyrouter.top/v1",
            "interface_format": "openai-responses",
            "model_mappings_json": "[]"
        });
        let row = RouteCredentialService::create_api(&pool, serde_json::from_value(input).unwrap())
            .await
            .unwrap();
        let config0: Value = serde_json::from_str(&row.config_json).unwrap();
        assert!(config0
            .get(crate::services::request_image_limit::CONFIG_KEY)
            .is_none());

        RouteCredentialService::enable_image_limit_compat(&pool, &row.id)
            .await
            .unwrap();
        let stored: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert_eq!(
            stored[crate::services::request_image_limit::CONFIG_KEY],
            crate::services::request_image_limit::TRIM_OLD_IMAGES
        );

        // 幂等：重复调用不报错，也不覆盖同一份 config 里的其它字段。
        RouteCredentialService::enable_image_limit_compat(&pool, &row.id)
            .await
            .unwrap();
        let stored2: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert_eq!(
            stored2[crate::services::request_image_limit::CONFIG_KEY],
            crate::services::request_image_limit::TRIM_OLD_IMAGES
        );
        assert!(stored2["base_url"].as_str().unwrap().contains("anyrouter"));
    }

    /// 非法取值必须在持久化前被拒；合法值原样保存。
    #[tokio::test]
    async fn image_limit_compat_mode_is_validated_on_update() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let row = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(json!({
                "platform": "codex",
                "display_name": "fixture",
                "api_key": "sk-test",
                "base_url": "https://anyrouter.top/v1",
                "interface_format": "openai-responses",
                "model_mappings_json": "[]"
            }))
            .unwrap(),
        )
        .await
        .unwrap();

        let update = |config_json: &str| {
            json!({
                "display_name": row.display_name,
                "email": row.email,
                "status": row.status,
                "route_priority": row.route_priority,
                "max_concurrency": row.max_concurrency,
                "secret_payload_json": row.secret_payload_json,
                "config_json": config_json,
                "preview_json": row.preview_json,
            })
        };

        let error = RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update(r#"{"image_limit_compat":"trim_all"}"#)).unwrap(),
        )
        .await
        .expect_err("illegal mode must be refused");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.image_limit_compat",
                ..
            }
        ));
        let stored: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert!(stored
            .get(crate::services::request_image_limit::CONFIG_KEY)
            .is_none());

        RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update(
                r#"{"image_limit_compat":"trim_old_images","keep":"yes"}"#,
            ))
            .unwrap(),
        )
        .await
        .expect("legal mode must save");
        let stored: Value = serde_json::from_str(
            &RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
        )
        .unwrap();
        assert_eq!(
            stored[crate::services::request_image_limit::CONFIG_KEY],
            "trim_old_images"
        );
        assert_eq!(stored["keep"], "yes");
    }
}

#[cfg(test)]
mod request_compression_setting_tests {
    use super::*;
    use crate::database::{create_memory_pool, run_migrations};

    fn input(mode: Option<&str>) -> Value {
        let mut input = json!({"platform":"codex","display_name":"Brotli fixture","api_key":"sk-test","base_url":"https://ps.air-outer.com/v1","interface_format":"openai-responses","model_mappings_json":"[]"});
        if let Some(mode) = mode {
            input["request_brotli_compression"] = json!(mode);
        }
        input
    }

    #[tokio::test]
    async fn request_compression_modes_survive_creation_and_legacy_clients_stay_auto() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        for mode in [None, Some("on"), Some("off"), Some("auto")] {
            let row = RouteCredentialService::create_api(
                &pool,
                serde_json::from_value(input(mode)).unwrap(),
            )
            .await
            .unwrap();
            let config: Value = serde_json::from_str(&row.config_json).unwrap();
            assert_eq!(
                config
                    .get("request_brotli_compression")
                    .and_then(Value::as_str),
                mode
            );
        }
    }

    #[tokio::test]
    async fn request_compression_invalid_creation_is_rejected_before_persistence() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let result = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(input(Some("invalid"))).unwrap(),
        )
        .await;
        assert!(result.is_err());
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn request_compression_invalid_update_preserves_the_saved_mode() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let row = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(input(Some("off"))).unwrap(),
        )
        .await
        .unwrap();
        let mut update = json!({"display_name":row.display_name,"email":row.email,"status":row.status,"route_priority":row.route_priority,"max_concurrency":row.max_concurrency,"secret_payload_json":row.secret_payload_json,"config_json":r#"{"request_brotli_compression":"on","keep":"yes"}"#,"preview_json":row.preview_json});
        let changed = RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update.clone()).unwrap(),
        )
        .await
        .unwrap();
        update["config_json"] = json!(r#"{"request_brotli_compression":true}"#);
        assert!(RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update).unwrap()
        )
        .await
        .is_err());
        assert_eq!(
            RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
            changed.config_json
        );
    }
}

#[cfg(test)]
mod content_rejection_setting_tests {
    use super::*;
    use crate::database::{create_memory_pool, run_migrations};

    fn input(mode: Option<&str>) -> Value {
        let mut input = json!({
            "platform":"codex",
            "display_name":"Content rejection fixture",
            "api_key":"sk-test",
            "base_url":"https://example.com/v1",
            "interface_format":"openai",
            "model_mappings_json":"[]"
        });
        if let Some(mode) = mode {
            input["content_rejection_compat"] = json!(mode);
        }
        input
    }

    #[tokio::test]
    async fn content_rejection_compat_is_written_only_when_enabled() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        for (mode, expected) in [
            (None, None),
            (Some("off"), None),
            (Some("trim_old_tool_outputs"), Some("trim_old_tool_outputs")),
        ] {
            let row = RouteCredentialService::create_api(
                &pool,
                serde_json::from_value(input(mode)).unwrap(),
            )
            .await
            .unwrap();
            let config: Value = serde_json::from_str(&row.config_json).unwrap();
            assert_eq!(
                config
                    .get(crate::services::request_content_rejection::CONFIG_KEY)
                    .and_then(Value::as_str),
                expected
            );
        }
    }

    #[tokio::test]
    async fn invalid_content_rejection_compat_creation_is_rejected_before_persistence() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let error = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(input(Some("trim_all"))).unwrap(),
        )
        .await
        .expect_err("invalid mode");
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.content_rejection_compat",
                ..
            }
        ));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM route_credentials")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn invalid_content_rejection_compat_update_preserves_saved_value() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let row = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(input(Some("trim_old_tool_outputs"))).unwrap(),
        )
        .await
        .unwrap();
        let invalid = json!({
            "display_name": row.display_name,
            "email": row.email,
            "status": row.status,
            "route_priority": row.route_priority,
            "max_concurrency": row.max_concurrency,
            "secret_payload_json": row.secret_payload_json,
            "config_json": r#"{"content_rejection_compat":"trim_all","keep":"yes"}"#,
            "preview_json": row.preview_json
        });
        assert!(RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(invalid).unwrap()
        )
        .await
        .is_err());
        let stored = RouteCredentialRepository::get(&pool, &row.id)
            .await
            .unwrap();
        let config: Value = serde_json::from_str(&stored.config_json).unwrap();
        assert_eq!(config["content_rejection_compat"], "trim_old_tool_outputs");
    }

    #[tokio::test]
    async fn turning_the_setting_off_removes_it_from_config() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let row = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(input(Some("trim_old_tool_outputs"))).unwrap(),
        )
        .await
        .unwrap();
        let update = json!({
            "display_name": row.display_name,
            "email": row.email,
            "status": row.status,
            "route_priority": row.route_priority,
            "max_concurrency": row.max_concurrency,
            "secret_payload_json": row.secret_payload_json,
            "config_json": r#"{"keep":"yes"}"#,
            "preview_json": row.preview_json
        });
        let updated =
            RouteCredentialService::update(&pool, row.id, serde_json::from_value(update).unwrap())
                .await
                .unwrap();
        let config: Value = serde_json::from_str(&updated.config_json).unwrap();
        assert!(config.get("content_rejection_compat").is_none());
        assert_eq!(config["keep"], "yes");
    }
}

#[cfg(test)]
mod proxy_setting_tests {
    use super::*;
    use crate::database::{create_memory_pool, run_migrations};

    fn create_input() -> Value {
        json!({
            "platform": "codex",
            "display_name": "proxy fixture",
            "api_key": "sk-test",
            "base_url": "https://anyrouter.top/v1",
            "interface_format": "openai-responses",
            "model_mappings_json": "[]"
        })
    }

    #[tokio::test]
    async fn account_proxy_round_trips_and_rejects_invalid_addresses() {
        let pool = create_memory_pool().await.unwrap();
        run_migrations(&pool).await.unwrap();
        let row = RouteCredentialService::create_api(
            &pool,
            serde_json::from_value(create_input()).unwrap(),
        )
        .await
        .unwrap();
        let base_update = json!({
            "display_name": row.display_name,
            "email": row.email,
            "status": row.status,
            "route_priority": row.route_priority,
            "max_concurrency": row.max_concurrency,
            "secret_payload_json": row.secret_payload_json,
            "preview_json": row.preview_json
        });

        let mut update = base_update.clone();
        update["config_json"] =
            json!(r#"{"keep":"yes","proxy_url":"socks5://user:pass@10.0.0.1:1080"}"#);
        let updated = RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(update).unwrap(),
        )
        .await
        .unwrap();
        let config: Value = serde_json::from_str(&updated.config_json).unwrap();
        assert_eq!(config["proxy_url"], "socks5://user:pass@10.0.0.1:1080");
        assert_eq!(config["keep"], "yes");

        // A rejected update must not overwrite what is already stored.
        let mut invalid = base_update.clone();
        invalid["config_json"] = json!(r#"{"proxy_url":"ftp://10.0.0.1"}"#);
        assert!(RouteCredentialService::update(
            &pool,
            row.id.clone(),
            serde_json::from_value(invalid).unwrap(),
        )
        .await
        .is_err());
        assert_eq!(
            RouteCredentialRepository::get(&pool, &row.id)
                .await
                .unwrap()
                .config_json,
            updated.config_json
        );

        // Clearing the field turns the account back to the app-wide proxy.
        let mut cleared = base_update;
        cleared["config_json"] = json!(r#"{"keep":"yes"}"#);
        let cleared = RouteCredentialService::update(
            &pool,
            row.id,
            serde_json::from_value(cleared).unwrap(),
        )
        .await
        .unwrap();
        let config: Value = serde_json::from_str(&cleared.config_json).unwrap();
        assert!(config.get("proxy_url").is_none());
    }


}
