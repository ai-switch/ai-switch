//! 原生客户端直连与路由互切。按客户端加锁，模式状态只在全部写入成功后提交。
mod storage;
use crate::adapters::route_config::{
    ClientModel, RouteConfigInput, TargetAdapterRegistry,
    clear_gemini_env_values,
};
#[cfg(test)]
use crate::adapters::route_config::RouteConfigPathContext;
use crate::config_writer::{ConfigWriter, FileState, hash_bytes};
use crate::database::repositories::route_credential_repository::RouteCredentialRepository;
use crate::error::AppError;
use crate::models::config_snapshot::ConfigWriteOutcome;
use crate::models::direct_mode::{DirectModeStatus, DirectModeTarget};
use crate::models::platform::PlatformId;
use crate::paths::AppPaths;
use crate::services::config_write_service::{
    ConfigWriteCoordinator, ConfigWriteRequest, ConfigWriteRuntimeState, normalized_absolute_path,
};
use crate::services::direct_mode_auth::{self, failure};
use crate::services::route_proxy_service::SelectedCredential;
use crate::services::direct_mode_targets::{targets_for, validate_target};
use serde_json::{Value, json};
use sqlx::{FromRow, SqlitePool};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use storage::{Change, Location, apply_changes};
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

// 客户端读写锁只将切换与认证读取隔离；不同账号刷新并行，同账号串行。
fn client_lock(platform: &str) -> Arc<RwLock<()>> {
    static LOCKS: OnceLock<std::sync::Mutex<HashMap<String, Weak<RwLock<()>>>>> = OnceLock::new();
    let key = if platform == "claude_code" {
        "claude"
    } else {
        platform
    };
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .expect("client lock map");
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(key).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(RwLock::new(()));
    locks.insert(key.into(), Arc::downgrade(&lock));
    lock
}
fn account_lock(platform: &str, id: &str) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<std::sync::Mutex<HashMap<(String, String), Weak<Mutex<()>>>>> =
        OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .expect("account lock map");
    locks.retain(|_, lock| lock.strong_count() > 0);
    let key = (platform.to_string(), id.to_string());
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    lock
}

#[derive(Clone, FromRow)]
struct Record {
    client_key: String,
    credential_id: String,
    platform: String,
    credential_kind: String,
    config_path: String,
    auth_location: String,
    config_fingerprint: String,
    config_backup_path: Option<String>,
    auth_backup_path: Option<String>,
    auth_slot: Option<String>,
    updated_at: String,
}

fn direct_config_fingerprint(
    client_key: &str,
    bytes: &[u8],
    companion: Option<&[u8]>,
) -> Result<String, AppError> {
    if matches!(client_key, "codex" | "claude_code" | "claude") {
        direct_mode_auth::fingerprint(client_key, bytes)
    } else if client_key == "gemini_cli" {
        let projection = json!({
            "settings": hash_bytes(bytes),
            "env": companion.map(hash_bytes),
        });
        Ok(hash_bytes(
            &serde_json::to_vec(&projection).expect("hash projection"),
        ))
    } else {
        Ok(hash_bytes(bytes))
    }
}

fn is_claude_client(platform: &str) -> bool {
    matches!(platform, "claude" | "claude_code")
}

fn is_generic_api_client(row: &Record) -> bool {
    row.credential_kind == "api" && !matches!(row.client_key.as_str(), "codex" | "claude_code")
}

fn is_no_auth_api_client(row: &Record) -> bool {
    is_generic_api_client(row)
}

fn direct_api_input(
    secret_json: &str,
    config_json: &str,
    requires_models: bool,
) -> Result<RouteConfigInput, AppError> {
    let secret: Value = serde_json::from_str(secret_json)
        .map_err(|_| failure("direct_mode.invalid_config", "账号凭据格式无效。"))?;
    let config: Value = serde_json::from_str(config_json)
        .map_err(|_| failure("direct_mode.invalid_config", "账号配置格式无效。"))?;
    let api_key = secret
        .get("api_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            failure(
                "direct_mode.missing_credentials",
                "该 API 账号缺少 API Key，未修改客户端配置。",
            )
        })?;
    let base_url = config
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            failure(
                "direct_mode.missing_credentials",
                "该 API 账号缺少上游地址，未修改客户端配置。",
            )
        })?;
    let mut model_ids = Vec::<String>::new();
    if let Some(rows) = config.get("model_mappings").and_then(Value::as_array) {
        for row in rows {
            if row.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            if let Some(model) = row
                .get("to")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|model| !model.is_empty() && *model != "*")
            {
                if !model_ids.iter().any(|existing| existing == model) {
                    model_ids.push(model.to_string());
                }
            }
        }
    }
    if model_ids.is_empty() {
        if let Some(models) = config.get("fetched_models").and_then(Value::as_array) {
            for model in models
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
            {
                let model = model.trim();
                if !model.is_empty() && !model_ids.iter().any(|existing| existing == model) {
                    model_ids.push(model.to_string());
                }
            }
        }
    }
    if requires_models && model_ids.is_empty() {
        return Err(failure(
            "direct_mode.model_required",
            "该原生客户端需要至少一个具体上游模型 ID，未修改客户端配置。",
        ));
    }
    Ok(RouteConfigInput {
        base_url: base_url.to_string(),
        route_proxy_key: api_key.to_string(),
        route_proxy_key_aliases: Vec::new(),
        claude_env: Default::default(),
        client_models: model_ids
            .into_iter()
            .map(|id| ClientModel {
                id,
                context_window: 128_000,
                max_output_tokens: 8_192,
                reasoning_levels: Vec::new(),
                supports_image_input: false,
            })
            .collect(),
        codex_keep_login_state: false,
        codex_default_model: None,
    })
}

fn config_path(home: &Path, client: &str) -> PathBuf {
    home.join(match client {
        "codex" => ".codex/config.toml",
        "claude" | "claude_code" => ".claude/settings.json",
        "gemini_cli" => ".gemini/settings.json",
        "grok" => ".grok/settings.json",
        _ => ".claude/settings.json",
    })
}
fn state_error() -> AppError {
    failure(
        "direct_mode.state_failed",
        "无法保存或读取直连状态，未确认切换成功。",
    )
}
async fn record(pool: &SqlitePool, client: &str) -> Result<Option<Record>, AppError> {
    sqlx::query_as("SELECT * FROM client_direct_modes WHERE client_key = ?")
        .bind(client)
        .fetch_optional(pool)
        .await
        .map_err(|_| state_error())
}
fn location(r: &Record) -> Result<Location, AppError> {
    serde_json::from_str(&r.auth_location).map_err(|_| state_error())
}

struct CredentialSync {
    id: String,
    secret: String,
    config: String,
    before_secret: String,
    before_config: String,
}

pub struct DirectModeService;
impl DirectModeService {
    pub(crate) async fn authentication_guard(platform: &str) -> OwnedRwLockWriteGuard<()> {
        client_lock(platform).write_owned().await
    }
    pub(crate) async fn status_guard(platform: &str) -> OwnedRwLockReadGuard<()> {
        client_lock(platform).read_owned().await
    }
    pub(crate) async fn refresh_guard(
        platform: &str,
        id: &str,
    ) -> (OwnedMutexGuard<()>, OwnedRwLockReadGuard<()>) {
        let account = account_lock(platform, id).lock_owned().await;
        let client = Self::status_guard(platform).await;
        (account, client)
    }
    /// Only the local desktop command may enable direct mode. Client selectors
    /// are checked against the credential's current protocol before any writes.
    pub async fn enable(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        id: &str,
        client_key: &str,
        platform: &str,
    ) -> Result<DirectModeStatus, AppError> {
        let home = directories::BaseDirs::new()
            .ok_or_else(state_error)?
            .home_dir()
            .to_path_buf();
        let allowed = Self::targets(pool, id).await?;
        if !allowed
            .iter()
            .any(|target| target.client_key == client_key && target.platform == platform)
        {
            return Err(failure(
                "direct_mode.target_invalid",
                "所选客户端与账号协议不匹配，未修改客户端文件。",
            ));
        }
        ensure_environment(client_key, &home)?;
        Self::enable_for_home_target(paths, pool, runtime, &home, id, client_key, platform).await
    }

    pub async fn targets(
        pool: &SqlitePool,
        credential_id: &str,
    ) -> Result<Vec<DirectModeTarget>, AppError> {
        let credential = RouteCredentialRepository::get(pool, credential_id).await?;
        Ok(targets_for(&credential.kind, &credential.provider, &credential.config_json))
    }

    #[cfg(test)]
    pub(crate) async fn enable_for_home(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        home: &Path,
        id: &str,
    ) -> Result<DirectModeStatus, AppError> {
        let target = Self::targets(pool, id)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| failure("direct_mode.unsupported", "该账号没有可用的原生直连目标。"))?;
        Self::enable_for_home_target(
            paths,
            pool,
            runtime,
            home,
            id,
            &target.client_key,
            &target.platform,
        )
        .await
    }

    pub(crate) async fn enable_for_home_target(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        home: &Path,
        id: &str,
        client_key: &str,
        platform: &str,
    ) -> Result<DirectModeStatus, AppError> {
        let target_platform = PlatformId::parse(platform).map_err(|_| {
            failure(
                "direct_mode.target_invalid",
                "所选直连目标无效，请刷新后重试。",
            )
        })?;
        let _switch = Self::authentication_guard(client_key).await;
        let credential = RouteCredentialRepository::get(pool, id).await?;
        let allowed = targets_for(&credential.kind, &credential.provider, &credential.config_json);
        validate_target(&allowed, client_key, target_platform.as_str()).map_err(|_| {
            failure(
                "direct_mode.target_invalid",
                "所选客户端与账号协议不匹配，未修改客户端文件。",
            )
        })?;
        if credential.archived_at.is_some() {
            return Err(failure(
                "direct_mode.archived",
                "请先恢复已归档账号，再启用直连模式。",
            ));
        }
        if credential.kind == "api" && !matches!(client_key, "codex" | "claude_code") {
            return Self::enable_api_adapter_for_home(
                paths,
                pool,
                runtime,
                home,
                &credential,
                client_key,
                target_platform,
            )
            .await;
        }
        let client = client_key;
        let path = config_path(home, client);
        let mut switch_paths = vec![normalized_absolute_path(&path)?];
        let gemini_env_path = if client == "gemini_cli" {
            let companion = home.join(".gemini/.env");
            switch_paths.push(normalized_absolute_path(&companion)?);
            Some(companion)
        } else {
            None
        };
        switch_paths.sort();
        switch_paths.dedup();
        let mut switch_locks = Vec::with_capacity(switch_paths.len());
        for lock_path in switch_paths {
            switch_locks.push(runtime.lock_for_path(&lock_path).await?);
        }
        let mut _switch_guards = Vec::with_capacity(switch_locks.len());
        for lock in switch_locks {
            _switch_guards.push(lock.lock_owned().await);
        }
        let config_location = Location::file(path.clone());
        let auth_location = Location::auth(home, client)?;
        let existing = config_location.read().await?;
        let existing_auth = auth_location.read().await?;
        let gemini_env_before = match &gemini_env_path {
            Some(path) => Some(Location::file(path.clone()).read().await?),
            None => None,
        };
        let gemini_env_after = match gemini_env_before.as_ref() {
            Some(before) => {
                let cleared = clear_gemini_env_values(before.bytes.as_deref())?;
                Some(if before.existed { Some(cleared) } else { None })
            }
            None => None,
        };
        let old = record(pool, client).await?;
        if old
            .as_ref()
            .is_some_and(|r| Path::new(&r.config_path) != path)
        {
            return Err(state_error());
        }
        let sync = sync_before_switch(pool, old.as_ref()).await?;
        // 如果重启用的是同一官方账号，使用客户端已刷新的 token，不能写回过期副本。
        let (secret, config) = sync
            .as_ref()
            .filter(|saved| saved.id == id)
            .map(|saved| (saved.secret.as_str(), saved.config.as_str()))
            .unwrap_or((&credential.secret_payload_json, &credential.config_json));
        // 统一账号池（G-P8 P4a）：直连写哪个客户端由用户勾选的 client 决定；
        // 协议匹配按客户端与账号 interface_format 判定，与账号存储平台无关。
        let rendered = direct_mode_auth::render(
            client,
            &credential.kind,
            secret,
            config,
            existing.bytes.as_deref(),
            existing_auth.bytes.as_deref(),
        )?;
        let mut auth: Value = serde_json::from_slice(&rendered.auth).map_err(|_| state_error())?;
        if is_claude_client(client) && credential.kind == "official" {
            // Claude 的原生刷新会保留根对象其他项；完整替换认证会丢失该绑定。
            auth["aiSwitchDirectCredentialId"] = json!(id);
        } else if is_claude_client(client) {
            auth.as_object_mut()
                .expect("object")
                .remove("aiSwitchDirectCredentialId");
        }
        let operation = Uuid::new_v4().to_string();
        let backup_dir = paths.backups_dir.join("direct-mode").join(&operation);
        let config_backup = backup(&backup_dir, "config.previous", &existing).await?;
        let auth_backup = backup(&backup_dir, "auth.previous", &existing_auth).await?;
        if let Some(env_before) = gemini_env_before.as_ref() {
            backup(&backup_dir, "gemini-env.previous", env_before).await?;
        }
        let mut baseline_auth = old
            .as_ref()
            .map(|r| r.auth_backup_path.clone())
            .unwrap_or(auth_backup);
        if let Some(saved) = sync.as_ref() {
            let original = read_backup(baseline_auth.as_deref()).await?;
            if let Some(updated) = refreshed_baseline(
                client,
                old.as_ref().and_then(|row| row.auth_slot.as_deref()),
                original.as_deref(),
                saved,
            )? {
                let target = backup_dir.join("auth.baseline-refreshed");
                ConfigWriter::write_private_backup(&target, &updated).await?;
                baseline_auth = Some(target.to_string_lossy().into_owned());
            }
        }
        let row = Record {
            client_key: client.into(),
            credential_id: id.into(),
            platform: target_platform.as_str().to_string(),
            credential_kind: credential.kind.clone(),
            config_path: path.to_string_lossy().into_owned(),
            auth_location: serde_json::to_string(&auth_location).map_err(|_| state_error())?,
            config_fingerprint: direct_config_fingerprint(
                client,
                &rendered.config,
                gemini_env_after.as_ref().and_then(Option::as_deref),
            )?,
            config_backup_path: old
                .as_ref()
                .map(|r| r.config_backup_path.clone())
                .unwrap_or(config_backup),
            auth_backup_path: baseline_auth,
            auth_slot: if client == "grok" {
                let secret_value: Value =
                    serde_json::from_str(secret).map_err(|_| state_error())?;
                let config_value: Value =
                    serde_json::from_str(config).map_err(|_| state_error())?;
                Some(direct_mode_auth::grok_auth_scope(
                    &secret_value,
                    &config_value,
                )?)
            } else {
                None
            },
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let mut changes = vec![
            Change {
                location: auth_location,
                before: existing_auth,
                after: Some(serde_json::to_vec_pretty(&auth).expect("value")),
            },
            Change {
                location: config_location,
                before: existing,
                after: Some(rendered.config),
            },
        ];
        if let (Some(path), Some(before), Some(after)) =
            (gemini_env_path, gemini_env_before, gemini_env_after)
        {
            changes.push(Change {
                location: Location::file(path),
                before,
                after,
            });
        }
        apply_changes(&changes, persist(pool, Some(&row), client, sync.as_ref())).await?;
        Ok(public_status(&row, "active"))
    }

    async fn enable_api_adapter_for_home(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        home: &Path,
        credential: &crate::models::route_credential::RouteCredential,
        client: &str,
        platform: PlatformId,
    ) -> Result<DirectModeStatus, AppError> {
        let registry = TargetAdapterRegistry::new();
        let primary = registry
            .by_client_and_platform(client, platform)
            .ok_or_else(|| {
                failure(
                    "direct_mode.unsupported",
                    "该客户端没有可用的原生配置适配器。",
                )
            })?;
        let mut adapters = vec![primary.clone()];
        for companion in primary.companion_target_keys() {
            adapters.push(registry.by_target_key(companion).ok_or_else(state_error)?);
        }
        let input = direct_api_input(
            &credential.secret_payload_json,
            &credential.config_json,
            primary.requires_client_models(),
        )?;
        let context = crate::services::config_write_service::route_config_path_context(paths).await?;
        let resolved = adapters
            .into_iter()
            .map(|adapter| {
                let path = adapter.resolve_path_with_context(home, &context);
                (adapter, path)
            })
            .collect::<Vec<_>>();
        let mut lock_paths = resolved
            .iter()
            .map(|(_, path)| normalized_absolute_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        lock_paths.sort();
        lock_paths.dedup();
        let mut locks = Vec::with_capacity(lock_paths.len());
        for path in lock_paths {
            locks.push(runtime.lock_for_path(&path).await?);
        }
        let mut guards = Vec::with_capacity(locks.len());
        for lock in locks {
            guards.push(lock.lock_owned().await);
        }
        let mut before = Vec::with_capacity(resolved.len());
        let mut after = Vec::with_capacity(resolved.len());
        for (adapter, path) in &resolved {
            let location = Location::file(path.clone());
            let current = location.read().await?;
            let rendered = adapter.render(path, current.bytes.as_deref(), &input)?;
            before.push((location, current));
            after.push(rendered);
        }
        let old = record(pool, client).await?;
        if old
            .as_ref()
            .is_some_and(|row| Path::new(&row.config_path) != resolved[0].1)
        {
            return Err(state_error());
        }
        let sync = sync_before_switch(pool, old.as_ref()).await?;
        let operation = Uuid::new_v4().to_string();
        let backup_dir = paths.backups_dir.join("direct-mode").join(&operation);
        let mut changes = Vec::with_capacity(before.len());
        let config_fingerprint = direct_config_fingerprint(
            client,
            &after[0],
            if client == "gemini_cli" {
                after.get(1).map(Vec::as_slice)
            } else {
                None
            },
        )?;
        for (index, ((location, current), rendered)) in before.iter().zip(after.iter()).enumerate()
        {
            let _ = backup(&backup_dir, &format!("config-{index}.previous"), current).await?;
            changes.push(Change {
                location: location.clone(),
                before: current.clone(),
                after: Some(rendered.clone()),
            });
        }
        let config_backup = if let Some(row) = &old {
            row.config_backup_path.clone()
        } else {
            backup(&backup_dir, "config.previous", &before[0].1).await?
        };
        let mut auth_backup = old
            .as_ref()
            .and_then(|row| row.auth_backup_path.clone());
        if let Some(saved) = sync.as_ref() {
            let original = read_backup(auth_backup.as_deref()).await?;
            if let Some(updated) = refreshed_baseline(
                client,
                old.as_ref().and_then(|row| row.auth_slot.as_deref()),
                original.as_deref(),
                saved,
            )? {
                let target = backup_dir.join("auth.baseline-refreshed");
                ConfigWriter::write_private_backup(&target, &updated).await?;
                auth_backup = Some(target.to_string_lossy().into_owned());
            }
        }
        let row = Record {
            client_key: client.to_string(),
            credential_id: credential.id.clone(),
            platform: platform.as_str().to_string(),
            credential_kind: "api".to_string(),
            config_path: resolved[0].1.to_string_lossy().into_owned(),
            auth_location: old
                .as_ref()
                .map(|row| row.auth_location.clone())
                .unwrap_or(serde_json::to_string(&Location::no_auth()).map_err(|_| state_error())?),
            config_fingerprint,
            config_backup_path: config_backup,
            auth_backup_path: auth_backup,
            auth_slot: old.as_ref().and_then(|row| row.auth_slot.clone()),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        apply_changes(&changes, persist(pool, Some(&row), client, sync.as_ref())).await?;
        drop(guards);
        Ok(public_status(&row, "active"))
    }

    pub async fn statuses(pool: &SqlitePool) -> Result<Vec<DirectModeStatus>, AppError> {
        let rows: Vec<Record> =
            sqlx::query_as("SELECT * FROM client_direct_modes ORDER BY client_key")
                .fetch_all(pool)
                .await
                .map_err(|_| state_error())?;
        let mut results = Vec::new();
        for stale in rows {
            let _read = Self::status_guard(&stale.client_key).await;
            let Some(row) = record(pool, &stale.client_key).await? else {
                continue;
            };
            let current = ConfigWriter::inspect(Path::new(&row.config_path)).await;
            let companion = if row.client_key == "gemini_cli" {
                Some(
                    ConfigWriter::inspect(&Path::new(&row.config_path).with_file_name(".env"))
                        .await,
                )
            } else {
                None
            };
            let companion_unavailable = companion.as_ref().is_some_and(Result::is_err);
            let fingerprint_matches = current
                .as_ref()
                .ok()
                .and_then(|settings| {
                    let settings = settings.bytes.as_deref()?;
                    let env = match companion.as_ref() {
                        Some(Ok(state)) => state.bytes.as_deref(),
                        Some(Err(_)) => return None,
                        None => None,
                    };
                    direct_config_fingerprint(&row.client_key, settings, env)
                        .ok()
                        .map(|fingerprint| fingerprint == row.config_fingerprint)
                })
                .unwrap_or(false);
            let status = match current {
                Ok(_) if fingerprint_matches => {
                    if row.credential_kind == "official" {
                        match RouteCredentialRepository::get(pool, &row.credential_id).await {
                            Ok(c)
                                if native_credentials(
                                    &row,
                                    &c.secret_payload_json,
                                    &c.config_json,
                                )
                                .await
                                .is_ok() =>
                            {
                                "active"
                            }
                            _ => "changed",
                        }
                    } else if is_no_auth_api_client(&row)
                        || location(&row)?.read().await.is_ok_and(|s| {
                            s.bytes.as_ref().is_some_and(|b| {
                                serde_json::from_slice::<Value>(b).is_ok_and(|v| v.is_object())
                            })
                        })
                    {
                        "active"
                    } else {
                        "changed"
                    }
                }
                Ok(_) if companion_unavailable => "unavailable",
                Ok(_) => "changed",
                Err(_) => "unavailable",
            };
            results.push(public_status(&row, status));
        }
        Ok(results)
    }

    pub(crate) async fn has_direct(pool: &SqlitePool, client: &str) -> Result<bool, AppError> {
        Ok(record(pool, client).await?.is_some())
    }

    /// 调用方只传入本次选中的客户端。后台端点变更使用 preserve_direct=true。
    pub(crate) async fn write_route(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        request: ConfigWriteRequest,
        preserve_direct: bool,
    ) -> Result<Vec<ConfigWriteOutcome>, AppError> {
        let client = request.adapter.client_key();
        let _switch = Self::authentication_guard(client).await;
        let Some(old) = record(pool, client).await? else {
            return ConfigWriteCoordinator::write_group(paths, pool, runtime, vec![request]).await;
        };
        let path = request
            .adapter
            .resolve_path_with_context(&request.home, &request.path_context);
        if preserve_direct {
            return Ok(vec![outcome(
                &old,
                &Uuid::new_v4().to_string(),
                "skipped",
                Some("direct_mode.preserved"),
                None,
                None,
            )]);
        }
        if path != Path::new(&old.config_path) {
            return Err(state_error());
        }
        let lock = runtime.lock_for_path(&path).await?;
        let _guard = lock.lock().await;
        let config_location = Location::file(path.clone());
        let auth_location = location(&old)?;
        let current = config_location.read().await?;
        let current_auth = auth_location.read().await?;
        let sync = sync_before_switch(pool, Some(&old)).await?;
        let original_config = read_backup(old.config_backup_path.as_deref()).await?;
        let original_auth = read_backup(old.auth_backup_path.as_deref()).await?;
        let original_auth = match sync.as_ref() {
            Some(saved) => refreshed_baseline(
                &old.client_key,
                old.auth_slot.as_deref(),
                original_auth.as_deref(),
                saved,
            )?
            .or(original_auth),
            None => original_auth,
        };
        let cleaned = if is_generic_api_client(&old) {
            current.bytes.clone().unwrap_or_default()
        } else {
            clean_for_route(
                &old.client_key,
                current.bytes.as_deref(),
                original_config.as_deref(),
            )?
        };
        let rendered = request
            .adapter
            .render(&path, Some(&cleaned), &request.input)?;
        let restored_auth = restore_auth(
            &old,
            current_auth.bytes.as_deref(),
            original_auth.as_deref(),
        )?;
        let operation = Uuid::new_v4().to_string();
        let backup_dir = paths.backups_dir.join("direct-mode").join(&operation);
        backup(&backup_dir, "config.previous", &current).await?;
        backup(&backup_dir, "auth.previous", &current_auth).await?;
        let before_hash = current.hash.clone();
        let after_hash = Some(hash_bytes(&rendered));
        let changes = vec![
            Change {
                location: auth_location,
                before: current_auth,
                after: restored_auth,
            },
            Change {
                location: config_location,
                before: current,
                after: Some(rendered),
            },
        ];
        apply_changes(&changes, persist(pool, None, client, sync.as_ref())).await?;
        Ok(vec![outcome(
            &old,
            &operation,
            "succeeded",
            None,
            before_hash,
            after_hash,
        )])
    }

    /// Switch a client's route configuration as one unit when the config spans
    /// multiple files (Gemini CLI settings.json plus .env). The direct-mode
    /// snapshot still anchors to the primary settings file; all companion file
    /// replacements participate in the same filesystem rollback transaction.
    pub(crate) async fn write_route_group(
        paths: &AppPaths,
        pool: &SqlitePool,
        runtime: &ConfigWriteRuntimeState,
        requests: Vec<ConfigWriteRequest>,
        preserve_direct: bool,
    ) -> Result<Vec<ConfigWriteOutcome>, AppError> {
        if requests.len() <= 1 {
            return match requests.into_iter().next() {
                Some(request) => {
                    Self::write_route(paths, pool, runtime, request, preserve_direct).await
                }
                None => Ok(Vec::new()),
            };
        }
        let client = requests[0].adapter.client_key();
        if requests.iter().any(|request| {
            request.adapter.client_key() != client
                || request.adapter.platform() != requests[0].adapter.platform()
        }) {
            return Err(state_error());
        }
        let _switch = Self::authentication_guard(client).await;
        let Some(old) = record(pool, client).await? else {
            return ConfigWriteCoordinator::write_group(paths, pool, runtime, requests).await;
        };
        if preserve_direct {
            return Ok(vec![outcome(
                &old,
                &Uuid::new_v4().to_string(),
                "skipped",
                Some("direct_mode.preserved"),
                None,
                None,
            )]);
        }
        let primary_path = requests[0]
            .adapter
            .resolve_path_with_context(&requests[0].home, &requests[0].path_context);
        if primary_path != Path::new(&old.config_path) {
            return Err(state_error());
        }
        let mut lock_paths = requests
            .iter()
            .map(|request| {
                normalized_absolute_path(
                    &request
                        .adapter
                        .resolve_path_with_context(&request.home, &request.path_context),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        lock_paths.sort();
        lock_paths.dedup();
        let mut path_locks = Vec::with_capacity(lock_paths.len());
        for path in lock_paths {
            path_locks.push(runtime.lock_for_path(&path).await?);
        }
        let mut guards = Vec::with_capacity(path_locks.len());
        for lock in path_locks {
            guards.push(lock.lock_owned().await);
        }
        let auth_location = location(&old)?;
        let current_auth = auth_location.read().await?;
        let sync = sync_before_switch(pool, Some(&old)).await?;
        let original_config = read_backup(old.config_backup_path.as_deref()).await?;
        let original_auth = read_backup(old.auth_backup_path.as_deref()).await?;
        let original_auth = match sync.as_ref() {
            Some(saved) => refreshed_baseline(
                &old.client_key,
                old.auth_slot.as_deref(),
                original_auth.as_deref(),
                saved,
            )?
            .or(original_auth),
            None => original_auth,
        };
        let mut changes = Vec::with_capacity(requests.len() + 1);
        let mut seen_paths = Vec::<PathBuf>::new();
        let mut primary_before = None;
        let mut primary_after = None;
        let operation = Uuid::new_v4().to_string();
        let backup_dir = paths.backups_dir.join("direct-mode").join(&operation);
        let restored_auth = restore_auth(
            &old,
            current_auth.bytes.as_deref(),
            original_auth.as_deref(),
        )?;
        changes.push(Change {
            location: auth_location,
            before: current_auth,
            after: restored_auth,
        });
        for (index, request) in requests.iter().enumerate() {
            let path = request
                .adapter
                .resolve_path_with_context(&request.home, &request.path_context);
            if seen_paths.contains(&path) {
                return Err(state_error());
            }
            seen_paths.push(path.clone());
            let location = Location::file(path.clone());
            let current = location.read().await?;
            let source = if index == 0 {
                primary_before = current.hash.clone();
                if is_generic_api_client(&old) {
                    current.bytes.clone().unwrap_or_default()
                } else {
                    clean_for_route(
                        &old.client_key,
                        current.bytes.as_deref(),
                        original_config.as_deref(),
                    )?
                }
            } else {
                current.bytes.clone().unwrap_or_default()
            };
            let rendered = request
                .adapter
                .render(&path, Some(&source), &request.input)?;
            if index == 0 {
                primary_after = Some(hash_bytes(&rendered));
            }
            backup(&backup_dir, &format!("config-{index}.previous"), &current).await?;
            changes.push(Change {
                location,
                before: current,
                after: Some(rendered),
            });
        }
        backup(&backup_dir, "auth.previous", &changes[0].before).await?;
        apply_changes(&changes, persist(pool, None, client, sync.as_ref())).await?;
        drop(guards);
        Ok(vec![outcome(
            &old,
            &operation,
            "succeeded",
            None,
            primary_before,
            primary_after,
        )])
    }

    /// 原生客户端负责刷新；代理只读取当前认证，不再并发兑换同一个 refresh token。
    pub(crate) async fn official_for_proxy(
        pool: &SqlitePool,
        credential: &SelectedCredential,
    ) -> Result<Option<SelectedCredential>, String> {
        // 调用者持有 authentication_guard，覆盖整个代理刷新过程而非只保护文件读取。
        // Pool identity is not the login provider (the unified pool is named codex).
        let provider: Option<String> = sqlx::query_scalar("SELECT provider FROM route_credentials WHERE id = ?")
            .bind(&credential.id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "无法读取直连账号来源".to_string())?;
        let client = match provider.as_deref() {
            Some("openai") => "codex",
            Some("claude") => "claude_code",
            _ => return Ok(None),
        };
        let row = record(pool, client)
            .await
            .map_err(|_| "无法读取直连认证状态".to_string())?;
        let Some(row) =
            row.filter(|r| r.credential_id == credential.id && r.credential_kind == "official")
        else {
            return Ok(None);
        };
        let current = ConfigWriter::inspect(Path::new(&row.config_path))
            .await
            .map_err(|_| "无法读取直连配置".to_string())?;
        if current.bytes.as_ref().is_none_or(|b| {
            !direct_config_fingerprint(&row.client_key, b, None)
                .is_ok_and(|h| h == row.config_fingerprint)
        }) {
            return Err("直连配置已被修改，请重新启用直连或切回算力池。".to_string());
        }
        let (secret,config)=native_credentials(&row,&credential.secret_payload_json,&credential.config_json).await
            .map_err(|_|"官方账号处于直连模式，但原生登录已变化或不可读取，请在原生客户端重新登录并重新导入该账号。".to_string())?;
        Ok(Some(SelectedCredential {
            secret_payload_json: secret,
            config_json: config,
            ..credential.clone()
        }))
    }
}

fn public_status(r: &Record, status: &str) -> DirectModeStatus {
    let restart_required = TargetAdapterRegistry::new()
        .adapters()
        .iter()
        .find(|adapter| adapter.client_key() == r.client_key)
        .map(|adapter| adapter.restart_required())
        .unwrap_or(true);
    DirectModeStatus {
        client_key: r.client_key.clone(),
        credential_id: r.credential_id.clone(),
        platform: r.platform.clone(),
        credential_kind: r.credential_kind.clone(),
        status: status.into(),
        updated_at: r.updated_at.clone(),
        restart_required,
    }
}
fn outcome(
    r: &Record,
    operation: &str,
    status: &str,
    code: Option<&str>,
    before: Option<String>,
    after: Option<String>,
) -> ConfigWriteOutcome {
    ConfigWriteOutcome {
        operation_id: operation.into(),
        snapshot_id: None,
        target_app_id: None,
        target_key: r.client_key.clone(),
        platform: r.platform.clone(),
        path: r.config_path.clone(),
        status: status.into(),
        before_hash: before,
        after_hash: after,
        error_code: code.map(str::to_owned),
    }
}

async fn backup(dir: &Path, name: &str, state: &FileState) -> Result<Option<String>, AppError> {
    match &state.bytes {
        Some(bytes) => {
            let path = dir.join(name);
            ConfigWriter::write_private_backup(&path, bytes).await?;
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        None => Ok(None),
    }
}
async fn read_backup(path: Option<&str>) -> Result<Option<Vec<u8>>, AppError> {
    match path {
        Some(p) => ConfigWriter::inspect(Path::new(p))
            .await?
            .bytes
            .map(Some)
            .ok_or_else(|| {
                failure(
                    "direct_mode.backup_missing",
                    "直连前的认证备份缺失，未覆盖当前认证。",
                )
            }),
        None => Ok(None),
    }
}

async fn persist(
    pool: &SqlitePool,
    row: Option<&Record>,
    client: &str,
    sync: Option<&CredentialSync>,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await.map_err(|_| state_error())?;
    if let Some(saved) = sync {
        let updated=sqlx::query("UPDATE route_credentials SET secret_payload_json=?,config_json=? WHERE id=? AND secret_payload_json=? AND config_json=?")
            .bind(&saved.secret).bind(&saved.config).bind(&saved.id).bind(&saved.before_secret).bind(&saved.before_config)
            .execute(&mut *tx).await.map_err(|_|state_error())?;
        if updated.rows_affected() != 1 {
            return Err(failure(
                "direct_mode.concurrent_change",
                "账号在切换期间被编辑，未覆盖新的账号内容。",
            ));
        }
    }
    if let Some(r) = row {
        sqlx::query("INSERT INTO client_direct_modes(client_key,credential_id,platform,credential_kind,config_path,auth_location,config_fingerprint,config_backup_path,auth_backup_path,auth_slot,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(client_key) DO UPDATE SET credential_id=excluded.credential_id,platform=excluded.platform,credential_kind=excluded.credential_kind,config_path=excluded.config_path,auth_location=excluded.auth_location,config_fingerprint=excluded.config_fingerprint,config_backup_path=excluded.config_backup_path,auth_backup_path=excluded.auth_backup_path,auth_slot=excluded.auth_slot,updated_at=excluded.updated_at")
            .bind(&r.client_key).bind(&r.credential_id).bind(&r.platform).bind(&r.credential_kind).bind(&r.config_path).bind(&r.auth_location).bind(&r.config_fingerprint).bind(&r.config_backup_path).bind(&r.auth_backup_path).bind(&r.auth_slot).bind(&r.updated_at)
            .execute(&mut *tx).await.map_err(|_|state_error())?;
    } else {
        sqlx::query("DELETE FROM client_direct_modes WHERE client_key=?")
            .bind(client)
            .execute(&mut *tx)
            .await
            .map_err(|_| state_error())?;
    }
    tx.commit().await.map_err(|_| state_error())
}

async fn sync_before_switch(
    pool: &SqlitePool,
    old: Option<&Record>,
) -> Result<Option<CredentialSync>, AppError> {
    let Some(old) = old.filter(|r| r.credential_kind == "official") else {
        return Ok(None);
    };
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM route_credentials WHERE id=?)")
            .bind(&old.credential_id)
            .fetch_one(pool)
            .await
            .map_err(|_| state_error())?;
    // 用户删除账号不应阻止恢复原配置，但不再向已删除账号写回 token。
    if !exists {
        return Ok(None);
    }
    let credential = RouteCredentialRepository::get(pool, &old.credential_id).await?;
    let (secret, config) = match native_credentials(
        old,
        &credential.secret_payload_json,
        &credential.config_json,
    )
    .await
    {
        Ok(tokens) => tokens,
        // 显式切换仍可继续，但绝不能把另一个原生登录的 token 写回旧账号。
        Err(AppError::Validation {
            code: "direct_mode.auth_changed",
            ..
        }) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(Some(CredentialSync {
        id: old.credential_id.clone(),
        secret,
        config,
        before_secret: credential.secret_payload_json,
        before_config: credential.config_json,
    }))
}

fn auth_changed() -> AppError {
    failure(
        "direct_mode.auth_changed",
        "原生登录已退出或变更；不会将其认证写回原账号。",
    )
}

fn jwt_subject(token: Option<&str>) -> Option<String> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let payload = token?.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()
        .or_else(|| {
            base64::engine::general_purpose::URL_SAFE
                .decode(payload)
                .ok()
        })?;
    serde_json::from_slice::<Value>(&bytes)
        .ok()?
        .get("sub")?
        .as_str()
        .map(str::to_string)
}

fn same_gemini_account(native: &Value, secret: &Value) -> bool {
    let native_subject = jwt_subject(native.get("id_token").and_then(Value::as_str));
    let account_subject = jwt_subject(secret.get("id_token").and_then(Value::as_str));
    if let (Some(native), Some(account)) = (native_subject, account_subject) {
        return native == account;
    }
    let native_email = native.get("email").and_then(Value::as_str);
    let account_email = secret.get("email").and_then(Value::as_str);
    if let (Some(native), Some(account)) = (native_email, account_email) {
        return native.eq_ignore_ascii_case(account);
    }
    let matches_nonempty_token = |key: &str| match (
        native
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty()),
        secret
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty()),
    ) {
        (Some(native), Some(account)) => native == account,
        _ => false,
    };
    matches_nonempty_token("refresh_token") || matches_nonempty_token("access_token")
}

async fn native_credentials(
    row: &Record,
    secret: &str,
    config: &str,
) -> Result<(String, String), AppError> {
    let mut secret: Value = serde_json::from_str(secret).map_err(|_| state_error())?;
    let mut config: Value = serde_json::from_str(config).map_err(|_| state_error())?;
    if !secret.is_object() || !config.is_object() {
        return Err(state_error());
    }
    let auth_bytes = location(row)?
        .read()
        .await?
        .bytes
        .ok_or_else(auth_changed)?;
    let auth: Value = serde_json::from_slice(&auth_bytes).map_err(|_| state_error())?;
    match row.client_key.as_str() {
        "codex" => {
            if auth["auth_mode"]
                .as_str()
                .is_some_and(|mode| mode != "chatgpt")
                || auth["OPENAI_API_KEY"]
                    .as_str()
                    .is_some_and(|key| !key.is_empty())
            {
                return Err(auth_changed());
            }
            if auth["tokens"]["account_id"].as_str() != secret["account_id"].as_str()
                || secret["account_id"].as_str().is_none()
            {
                return Err(auth_changed());
            }
            for key in ["access_token", "refresh_token", "id_token"] {
                if let Some(value) = auth["tokens"]
                    .get(key)
                    .filter(|value| value.as_str().is_some_and(|text| !text.is_empty()))
                {
                    secret[key] = value.clone();
                } else if key != "id_token" {
                    return Err(auth_changed());
                }
            }
            if let Some(token) = auth["tokens"]["access_token"].as_str() {
                use base64::Engine;
                if let Some(payload) = token
                    .split('.')
                    .nth(1)
                    .and_then(|s| {
                        base64::engine::general_purpose::URL_SAFE_NO_PAD
                            .decode(s)
                            .ok()
                    })
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                {
                    if let Some(exp) = payload.get("exp") {
                        config["expired"] = exp.clone();
                    }
                }
            }
        }
        "claude" | "claude_code" => {
            if auth["aiSwitchDirectCredentialId"].as_str() != Some(row.credential_id.as_str()) {
                return Err(auth_changed());
            }
            let native = &auth["claudeAiOauth"];
            for (snake, camel) in [
                ("access_token", "accessToken"),
                ("refresh_token", "refreshToken"),
                ("id_token", "idToken"),
            ] {
                if let Some(value) = native
                    .get(camel)
                    .filter(|value| value.as_str().is_some_and(|text| !text.is_empty()))
                {
                    secret[snake] = value.clone();
                } else if snake != "id_token" {
                    return Err(auth_changed());
                }
            }
            if let Some(expiry) = native.get("expiresAt").and_then(Value::as_i64) {
                config["expired"] = json!(expiry / 1000);
            }
            config["scopes"] = native["scopes"].clone();
        }
        "gemini_cli" => {
            if !same_gemini_account(&auth, &secret) {
                return Err(auth_changed());
            }
            for key in [
                "access_token",
                "refresh_token",
                "id_token",
                "token_type",
                "scope",
            ] {
                if let Some(value) = auth
                    .get(key)
                    .filter(|value| value.as_str().is_some_and(|text| !text.is_empty()))
                {
                    secret[key] = value.clone();
                } else if matches!(key, "access_token" | "refresh_token") {
                    return Err(auth_changed());
                }
            }
            let expiry = auth["expiry_date"].as_i64().ok_or_else(auth_changed)?;
            secret["expiry_date"] = json!(expiry);
            config["expiry_date"] = json!(expiry);
            config["expired"] = json!(
                chrono::DateTime::from_timestamp_millis(expiry)
                    .ok_or_else(auth_changed)?
                    .to_rfc3339()
            );
        }
        "grok" => {
            let scope = row.auth_slot.as_deref().ok_or_else(auth_changed)?;
            let native = auth.get(scope).ok_or_else(auth_changed)?;
            if native["user_id"].as_str() != secret["account_id"].as_str()
                || secret["account_id"].as_str().is_none()
                || !matches!(
                    native["auth_mode"].as_str(),
                    Some("oidc" | "oauth2" | "oidc_login")
                )
            {
                return Err(auth_changed());
            }
            secret["access_token"] = json!(
                native["key"]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(auth_changed)?
            );
            secret["refresh_token"] = json!(
                native["refresh_token"]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(auth_changed)?
            );
            if let Some(expiry) = native.get("expires_at").and_then(Value::as_str) {
                config["expired"] = json!(expiry);
            }
        }
        _ => return Err(auth_changed()),
    }
    Ok((secret.to_string(), config.to_string()))
}

fn clean_for_route(
    platform: &str,
    // platform 是直连客户端 key（"codex" / "claude_code"）。
    current: Option<&[u8]>,
    original: Option<&[u8]>,
) -> Result<Vec<u8>, AppError> {
    if is_claude_client(platform) {
        return Ok(
            serde_json::to_vec_pretty(&direct_mode_auth::clean_claude_settings(current)?)
                .expect("value"),
        );
    }
    if matches!(platform, "gemini_cli" | "grok") {
        return Ok(
            serde_json::to_vec_pretty(&direct_mode_auth::clean_native_oauth_settings(
                platform, current,
            )?)
            .expect("value"),
        );
    }
    let parse = |b: Option<&[u8]>| -> Result<toml_edit::Document, AppError> {
        std::str::from_utf8(b.unwrap_or_default())
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| {
                failure(
                    "direct_mode.invalid_config",
                    "Codex 配置无法解析，未覆盖原文件。",
                )
            })
    };
    let mut doc = parse(current)?;
    let original = parse(original)?;
    if let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(toml_edit::Item::as_table_mut)
    {
        providers.remove("ai-switch-direct");
    }
    if let Some(store) = original.get("cli_auth_credentials_store") {
        doc["cli_auth_credentials_store"] = store.clone();
    } else {
        doc.remove("cli_auth_credentials_store");
    }
    Ok(doc.to_string().into_bytes())
}

/// 只在确认备份属于正在刷新的同一账号时更新认证；否则恢复原账号。
fn refreshed_baseline(
    platform: &str,
    auth_slot: Option<&str>,
    original: Option<&[u8]>,
    saved: &CredentialSync,
) -> Result<Option<Vec<u8>>, AppError> {
    let Some(original) = original else {
        return Ok(None);
    };
    let mut auth: Value = serde_json::from_slice(original).map_err(|_| state_error())?;
    let before: Value = serde_json::from_str(&saved.before_secret).map_err(|_| state_error())?;
    let latest: Value = serde_json::from_str(&saved.secret).map_err(|_| state_error())?;
    let config: Value = serde_json::from_str(&saved.config).map_err(|_| state_error())?;
    match platform {
        "codex" => {
            let same = auth["tokens"]["account_id"]
                .as_str()
                .filter(|value| !value.is_empty())
                .is_some_and(|id| Some(id) == before["account_id"].as_str());
            if !same {
                return Ok(None);
            }
            for key in ["access_token", "refresh_token", "id_token"] {
                if let Some(value) = latest.get(key).filter(|value| value.is_string()) {
                    auth["tokens"][key] = value.clone();
                }
            }
            if let Some(last_refresh) = config.get("last_refresh") {
                auth["last_refresh"] = last_refresh.clone();
            }
        }
        "claude" | "claude_code" => {
            let same = auth["claudeAiOauth"]["refreshToken"]
                .as_str()
                .filter(|value| !value.is_empty())
                .is_some_and(|refresh| Some(refresh) == before["refresh_token"].as_str());
            if !same {
                return Ok(None);
            }
            for (source, target) in [
                ("access_token", "accessToken"),
                ("refresh_token", "refreshToken"),
                ("id_token", "idToken"),
            ] {
                if let Some(value) = latest.get(source).filter(|value| value.is_string()) {
                    auth["claudeAiOauth"][target] = value.clone();
                }
            }
            if let Some(expiry) = config["expired"].as_i64() {
                let seconds = if expiry > 99_999_999_999 {
                    expiry / 1000
                } else {
                    expiry
                };
                auth["claudeAiOauth"]["expiresAt"] = json!(seconds * 1000);
            }
            if let Some(scopes) = config.get("scopes").filter(|value| value.is_array()) {
                auth["claudeAiOauth"]["scopes"] = scopes.clone();
            }
        }
        "gemini_cli" => {
            if !same_gemini_account(&auth, &before) {
                return Ok(None);
            }
            for key in [
                "access_token",
                "refresh_token",
                "id_token",
                "token_type",
                "scope",
            ] {
                if let Some(value) = latest.get(key).filter(|value| value.is_string()) {
                    auth[key] = value.clone();
                }
            }
            if let Some(expiry) = config.get("expiry_date").filter(|value| value.is_number()) {
                auth["expiry_date"] = expiry.clone();
            }
        }
        "grok" => {
            let Some(scope) = auth_slot else {
                return Ok(None);
            };
            if auth[scope]["user_id"]
                .as_str()
                .filter(|value| !value.is_empty())
                .is_none_or(|id| Some(id) != before["account_id"].as_str())
            {
                return Ok(None);
            }
            if let Some(value) = latest.get("access_token").filter(|value| value.is_string()) {
                auth[scope]["key"] = value.clone();
            }
            if let Some(value) = latest
                .get("refresh_token")
                .filter(|value| value.is_string())
            {
                auth[scope]["refresh_token"] = value.clone();
            }
            if let Some(expiry) = config.get("expired").filter(|value| value.is_string()) {
                auth[scope]["expires_at"] = expiry.clone();
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(
        serde_json::to_vec_pretty(&auth).map_err(|_| state_error())?,
    ))
}

fn restore_auth(
    row: &Record,
    current: Option<&[u8]>,
    original: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, AppError> {
    let parse = |bytes: Option<&[u8]>| -> Result<Value, AppError> {
        let value =
            serde_json::from_slice::<Value>(bytes.unwrap_or(b"{}")).map_err(|_| state_error())?;
        if !value.is_object() {
            return Err(state_error());
        }
        Ok(value)
    };
    let original_existed = original.is_some();
    let mut auth = parse(current)?;
    let original = parse(original)?;
    match row.client_key.as_str() {
        "codex" => {
            for key in ["auth_mode", "OPENAI_API_KEY", "tokens", "last_refresh"] {
                if let Some(value) = original.get(key) {
                    auth[key] = value.clone();
                } else {
                    auth.as_object_mut().expect("object").remove(key);
                }
            }
        }
        "claude" | "claude_code" => {
            for key in ["claudeAiOauth", "aiSwitchDirectCredentialId"] {
                if let Some(value) = original.get(key) {
                    auth[key] = value.clone();
                } else {
                    auth.as_object_mut().expect("object").remove(key);
                }
            }
        }
        "gemini_cli" => {
            for key in [
                "access_token",
                "refresh_token",
                "id_token",
                "token_type",
                "scope",
                "expiry_date",
                "expires_in",
                "type",
                "client_id",
                "email",
            ] {
                if let Some(value) = original.get(key) {
                    auth[key] = value.clone();
                } else {
                    auth.as_object_mut().expect("object").remove(key);
                }
            }
        }
        "grok" => {
            if let Some(scope) = row.auth_slot.as_deref() {
                if let Some(value) = original.get(scope) {
                    auth[scope] = value.clone();
                } else {
                    auth.as_object_mut().expect("object").remove(scope);
                }
            }
        }
        _ => return Ok(None),
    }
    if !original_existed && auth.as_object().is_some_and(|value| value.is_empty()) {
        Ok(None)
    } else {
        Ok(Some(serde_json::to_vec_pretty(&auth).expect("value")))
    }
}

fn ensure_environment(client: &str, home: &Path) -> Result<(), AppError> {
    let (home_key, expected, keys): (Option<&str>, Option<PathBuf>, Vec<&str>) = match client {
        "codex" => (
            Some("CODEX_HOME"),
            Some(home.join(".codex")),
            vec!["OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_API_KEY"],
        ),
        "claude_code" | "claude" => (
            Some("CLAUDE_CONFIG_DIR"),
            Some(home.join(".claude")),
            direct_mode_auth::claude_managed_env().collect(),
        ),
        "gemini_cli" => (
            None,
            None,
            vec![
                "GEMINI_API_KEY",
                "GOOGLE_GEMINI_BASE_URL",
                "GEMINI_API_BASE_URL",
            ],
        ),
        "grok" => (
            None,
            None,
            vec!["XAI_API_KEY", "XAI_API_BASE_URL", "GROK_API_BASE_URL"],
        ),
        _ => (None, None, Vec::new()),
    };
    if let (Some(home_key), Some(expected)) = (home_key, expected) {
        if std::env::var_os(home_key)
            .filter(|v| !v.is_empty())
            .is_some_and(|v| PathBuf::from(v) != expected)
        {
            return Err(failure(
                "direct_mode.environment_conflict",
                &format!(
                    "检测到自定义 {home_key}。为避免写错客户端目录，本次未修改；请先使用默认客户端目录。"
                ),
            ));
        }
    }
    for key in keys {
        if std::env::var_os(key).is_some_and(|v| !v.is_empty()) {
            return Err(failure(
                "direct_mode.environment_conflict",
                &format!(
                    "环境变量 {key} 可能覆盖客户端直连配置，请先移除该覆盖后重试；未修改系统环境变量。"
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
