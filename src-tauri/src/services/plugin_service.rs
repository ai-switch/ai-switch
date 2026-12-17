//! Route plugin packs: install, enable, disable, list presets. Separate from
//! the external Tauri application plugin registry.

use crate::error::AppError;
use crate::models::plugin::MANIFEST_MAX_BYTES;
use crate::models::plugin::{parse_manifest, validate_pack_id, PluginManifest, ProviderPreset};
use crate::paths::AppPaths;
use crate::services::builtin_plugins::BuiltinPluginDescriptor;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

mod runtime;
mod trust;
use super::plugin_actions::LIFECYCLE;
pub(super) use runtime::{loaded, Package};
pub(super) use trust::trusted_package;
use trust::{changed, has_pin, trust_file, InstalledPack};

static PACKAGE_LOCK: Mutex<()> = Mutex::new(());
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const MAX_PACK_DOWNLOAD_BYTES: u64 = 16 * 1024 * 1024;

/// Download a pack archive on the host with a hard size cap and short timeout.
pub async fn download_pack_bytes(url: &str) -> Result<Vec<u8>, AppError> {
    let parsed = url::Url::parse(url).map_err(|_| invalid("插件下载地址无效。"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(invalid("请提供不含凭据的 HTTP(S) 地址。"));
    }
    let client = crate::services::http_client::build_outbound_http_client(Some(
        std::time::Duration::from_secs(20),
    ))
    .map_err(|_| invalid("无法创建插件下载客户端。"))?;
    let response = client
        .get(parsed)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| invalid("插件下载失败，请检查网络与地址。"))?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_PACK_DOWNLOAD_BYTES)
    {
        return Err(AppError::Validation {
            code: "validation.plugin_pack_too_large",
            message: "Plugin pack exceeds the 16 MiB download limit".to_string(),
            details: None,
            recoverable: true,
        });
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = futures_util::StreamExt::next(&mut stream).await {
        let chunk = chunk.map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_download",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_PACK_DOWNLOAD_BYTES {
            return Err(AppError::Validation {
                code: "validation.plugin_pack_too_large",
                message: "Plugin pack exceeds the 16 MiB download limit".to_string(),
                details: None,
                recoverable: true,
            });
        }
    }
    Ok(bytes)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSummary {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub preset_count: usize,
    pub description: String,
    pub author: String,
    pub license: String,
    pub source: String,
    pub has_middleware: bool,
    pub middleware_descriptor: Option<BuiltinPluginDescriptor>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginDetail {
    pub summary: PluginSummary,
    pub manifest: PluginManifest,
    #[serde(default)]
    pub advisory_hash_mismatch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPreset {
    pub plugin_id: String,
    #[serde(flatten)]
    pub preset: ProviderPreset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstallInfo {
    #[serde(default)]
    installation: Option<String>,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    source: String,
    #[serde(default)]
    fingerprint: Option<String>,
    #[serde(default)]
    advisory_hash_mismatch: bool,
}

fn invalid(message: &str) -> AppError {
    AppError::Validation {
        code: "validation.plugin_pack_manifest",
        message: message.into(),
        details: None,
        recoverable: true,
    }
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn read_file(dir: &Path, name: &str, limit: usize) -> Result<Vec<u8>, AppError> {
    let path = dir.join(name);
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file()
        || linked(&meta)
        || linked(&fs::symlink_metadata(dir)?)
        || meta.len() > limit as u64
    {
        return Err(invalid("插件文件必须是大小合规的普通文件。"));
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit || linked(&fs::symlink_metadata(path)?) {
        return Err(invalid("插件文件无效。"));
    }
    Ok(bytes)
}

fn read_manifest(dir: &Path) -> Result<Vec<u8>, AppError> {
    // Existing standalone installations used manifest.json.
    let name = if dir.join("plugin.json").try_exists()? {
        "plugin.json"
    } else {
        "manifest.json"
    };
    read_file(dir, name, MANIFEST_MAX_BYTES)
}

pub(crate) fn packs_dir(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("plugin-packs")
}

fn pack_dir(paths: &AppPaths, id: &str) -> PathBuf {
    packs_dir(paths).join(id)
}

fn read_info(path: &Path) -> Result<InstallInfo, AppError> {
    Ok(serde_json::from_slice(&read_file(
        path,
        "install.json",
        4096,
    )?)?)
}

fn write_info(path: &Path, info: &InstallInfo) -> Result<(), AppError> {
    let staged = tempfile::NamedTempFile::new_in(path)?;
    serde_json::to_writer_pretty(staged.as_file(), info)?;
    staged
        .persist(path.join("install.json"))
        .map_err(|err| err.error)?;
    Ok(())
}

fn summary(manifest: &PluginManifest, info: &InstallInfo) -> PluginSummary {
    let middleware_descriptor = manifest.middleware_descriptor();
    PluginSummary {
        schema_version: manifest.schema_version,
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        author: manifest.author.clone(),
        license: manifest.license.clone(),
        source: if info.source.is_empty() {
            "local".into()
        } else {
            info.source.clone()
        },
        preset_count: preset_count(manifest),
        enabled: info.enabled,
        has_middleware: middleware_descriptor.is_some(),
        middleware_descriptor,
        warnings: vec![],
    }
}

fn preset_count(manifest: &PluginManifest) -> usize {
    manifest.contributes.provider_presets.len()
}

pub struct PluginService;

impl PluginService {
    /// Bind this process to the app data root, before starting desktop or server listeners.
    pub fn configure(paths: &AppPaths) {
        let _lock = PACKAGE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        runtime::configure(paths);
    }

    pub fn list(paths: &AppPaths) -> Result<Vec<PluginSummary>, AppError> {
        let root = packs_dir(paths);
        if !root.try_exists()? {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !entry.file_type()?.is_dir() || id.starts_with('.') {
                continue;
            }
            // A damaged package should not make unrelated installed packs inaccessible.
            if let Ok(detail) = Self::get_detail(paths, &id) {
                rows.push(detail.summary);
            }
        }
        rows.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(rows)
    }

    pub fn get_detail(paths: &AppPaths, id: &str) -> Result<PluginDetail, AppError> {
        let pack = InstalledPack::read(paths, id)?;
        let mut summary = summary(&pack.manifest, &pack.info);
        if pack.verify(paths, pack.info.enabled).is_err() {
            summary.enabled = false;
            summary
                .warnings
                .push("本地插件文件已变化，请核对后重新安装。".into());
        }
        Ok(PluginDetail {
            summary,
            manifest: pack.manifest,
            advisory_hash_mismatch: pack.info.advisory_hash_mismatch,
        })
    }

    /// Only an explicit local folder install may supply executable code.
    pub async fn install_folder(paths: &AppPaths, folder: &str) -> Result<PluginSummary, AppError> {
        let source = Path::new(folder);
        let bytes = read_manifest(source)?;
        Self::install(paths, &bytes, Some(source), false).await
    }

    async fn install(
        paths: &AppPaths,
        bytes: &[u8],
        source: Option<&Path>,
        mismatch: bool,
    ) -> Result<PluginSummary, AppError> {
        let manifest = parse_manifest(bytes)?;
        let v2 = manifest.schema_version == 2;
        if v2 && source.is_none() {
            return Err(invalid("V2 供应商插件请从本地文件夹安装。"));
        }
        let script = if manifest.middleware_descriptor().is_some() {
            let folder = source.ok_or_else(|| invalid("带脚本的插件只能从本地文件夹安装。"))?;
            let bytes = read_file(
                folder,
                "middleware.js",
                super::plugin_actions::MAX_SCRIPT_BYTES,
            )?;
            if v2 {
                std::str::from_utf8(&bytes).map_err(|_| changed())?;
            } else {
                super::plugin_js_host::validate_package(&bytes, false)
                    .map_err(|_| invalid("中间件脚本无效或超时。"))?;
            }
            Some(bytes)
        } else {
            None
        };
        let provider = if manifest.contributes.provider_script.is_some() {
            let data = read_file(
                source.ok_or_else(changed)?,
                "provider.js",
                super::plugin_actions::MAX_SCRIPT_BYTES,
            )?;
            std::str::from_utf8(&data).map_err(|_| invalid("provider.js 需要 UTF-8 编码。"))?;
            Some(data)
        } else {
            None
        };
        let info = InstallInfo {
            enabled: !v2,
            source: if source.is_some() { "local" } else { "url" }.into(),
            advisory_hash_mismatch: mismatch,
            installation: v2.then(|| uuid::Uuid::new_v4().to_string()),
            fingerprint: if v2 {
                Some(trust::fingerprint(
                    bytes,
                    script.as_deref(),
                    provider.as_deref(),
                ))
            } else {
                script.as_deref().map(|js| runtime::fingerprint(bytes, js))
            },
        };
        let mut lifecycle = LIFECYCLE.write().await;
        let _lock = PACKAGE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let root = packs_dir(paths);
        let destination = pack_dir(paths, &manifest.id);
        fs::create_dir_all(&root)?;
        if linked(&fs::symlink_metadata(&root)?) {
            return Err(changed());
        }
        let pin = trust_file(paths, &manifest.id);
        let pinned = has_pin(&pin)?;
        let replacing = destination.try_exists()?;
        if replacing
            && (source.is_none()
                || (!v2
                    && !pinned
                    && !read_info(&destination).is_ok_and(|i| i.installation.is_some())))
        {
            return Err(AppError::Validation {
                code: "validation.plugin_pack_duplicate",
                message: "插件已安装。".into(),
                details: None,
                recoverable: true,
            });
        }
        if replacing && linked(&fs::symlink_metadata(&destination)?) {
            return Err(changed());
        }
        let staging = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&root)?;
        let staged = staging.path().join("next");
        let backup = staging.path().join("previous");
        fs::create_dir(&staged)?;
        fs::write(staged.join("plugin.json"), bytes)?;
        if let Some(js) = script {
            fs::write(staged.join("middleware.js"), js)?;
        }
        if let Some(js) = provider {
            fs::write(staged.join("provider.js"), js)?;
        }
        write_info(&staged, &info)?;
        if replacing {
            fs::rename(&destination, &backup)?;
        }
        if let Err(error) = fs::rename(&staged, &destination).and_then(|_| {
            if pinned {
                fs::remove_file(&pin)
            } else {
                Ok(())
            }
        }) {
            if destination.exists()
                && !staged.exists()
                && fs::rename(&destination, &staged).is_err()
            {
                staging.keep();
                return Err(changed());
            }
            if replacing && fs::rename(&backup, &destination).is_err() {
                staging.keep();
                return Err(changed());
            }
            return Err(error.into());
        }
        lifecycle.remove(&destination);
        runtime::refresh(paths, &manifest.id);
        let mut row = summary(&manifest, &info);
        if mismatch {
            row.warnings
                .push("SHA-256 校验值无效或不匹配，请核对安装来源。".into());
        }
        Ok(row)
    }

    /// Accept the OT data-only JSON format and the existing standalone ZIP transport.
    /// Read just the manifest in memory: no archive path is ever extracted or executed.
    pub async fn install_download(
        paths: &AppPaths,
        bytes: &[u8],
        advisory_hash: Option<&str>,
    ) -> Result<PluginSummary, AppError> {
        if bytes.len() as u64 > MAX_PACK_DOWNLOAD_BYTES {
            return Err(invalid("插件下载超过上限。"));
        }
        let mismatch = advisory_hash
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some_and(|v| !v.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes))));
        if !bytes.starts_with(b"PK") {
            return Self::install(paths, bytes, None, mismatch).await;
        }
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|_| invalid("无效的插件压缩包。"))?;
        let mut manifest = None;
        for index in 0..zip.len() {
            let entry = zip
                .by_index(index)
                .map_err(|_| invalid("无法读取插件压缩包。"))?;
            let path = Self::safe_relative_path(entry.name())
                .ok_or_else(|| invalid("插件压缩包包含无效路径。"))?;
            if path == Path::new("plugin.json") || path == Path::new("manifest.json") {
                if manifest.is_some() {
                    return Err(invalid("插件压缩包应只包含一份清单。"));
                }
                let mut content = Vec::new();
                entry
                    .take(MANIFEST_MAX_BYTES as u64 + 1)
                    .read_to_end(&mut content)?;
                manifest = Some(content);
            }
        }
        Self::install(
            paths,
            &manifest.ok_or_else(|| invalid("未找到插件清单。"))?,
            None,
            mismatch,
        )
        .await
    }

    fn safe_relative_path(name: &str) -> Option<PathBuf> {
        let path = Path::new(name);
        if path.is_absolute() || name.contains('\\') {
            return None;
        }
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Normal(part) => out.push(part),
                Component::CurDir => {}
                _ => return None,
            }
        }
        (!out.as_os_str().is_empty()).then_some(out)
    }

    pub async fn uninstall(paths: &AppPaths, id: &str) -> Result<(), AppError> {
        validate_pack_id(id)?;
        let mut lifecycle = LIFECYCLE.write().await;
        let _lock = PACKAGE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let path = pack_dir(paths, id);
        if path.try_exists()? {
            if linked(&fs::symlink_metadata(&path)?) {
                return Err(invalid("插件目录不能是链接。"));
            }
            fs::remove_dir_all(&path)?;
        }
        lifecycle.remove(&path);
        runtime::refresh(paths, id);
        let pin = trust_file(paths, id);
        if has_pin(&pin)? {
            fs::remove_file(pin)?;
        }
        Ok(())
    }

    pub async fn set_enabled(paths: &AppPaths, id: &str, enabled: bool) -> Result<(), AppError> {
        validate_pack_id(id)?;
        let mut lifecycle = LIFECYCLE.write().await;
        let _lock = PACKAGE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let path = pack_dir(paths, id);
        let mut info = read_info(&path)?;
        if enabled {
            let pack = InstalledPack::read(paths, id)?;
            if let Some(package) = pack.verify(paths, false)? {
                if let Some(script) = &package.script {
                    super::provider_runtime::ProviderRuntime::validate(script)?;
                }
                if let Some(js) = &package.middleware {
                    super::plugin_js_host::validate_package(js, true)
                        .map_err(|_| invalid("中间件脚本无效或超时。"))?;
                }
                let pin = trust_file(paths, id);
                let parent = pin.parent().unwrap();
                fs::create_dir_all(parent)?;
                if linked(&fs::symlink_metadata(parent)?) {
                    return Err(changed());
                }
                let mut pending = tempfile::NamedTempFile::new_in(parent)?;
                std::io::Write::write_all(&mut pending, package.revision.as_bytes())?;
                pending.persist(pin).map_err(|err| err.error)?;
            }
        }
        info.enabled = enabled;
        write_info(&path, &info)?;
        if !enabled {
            lifecycle.insert(path, uuid::Uuid::new_v4());
        }
        runtime::refresh(paths, id);
        Ok(())
    }

    pub fn list_enabled_presets(paths: &AppPaths) -> Result<Vec<PluginPreset>, AppError> {
        let root = packs_dir(paths);
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut presets = Vec::new();
        for summary in Self::list(paths)? {
            if !summary.enabled {
                continue;
            }
            let detail = Self::get_detail(paths, &summary.id)?;
            if detail.summary.enabled {
                let contributes = detail.manifest.contributes;
                for mut preset in contributes.provider_presets {
                    preset.id = format!("{}:{}", summary.id, preset.id);
                    presets.push(PluginPreset {
                        plugin_id: summary.id.clone(),
                        preset,
                    });
                }
            }
        }
        Ok(presets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "id":"pack.example", "name":"Example", "version":"1.0",
        "contributes":{"provider_presets":[{
            "id":"p1", "label":"P1", "platform":"claude", "interface_format":"anthropic",
            "provider":"Sample", "default_name":"Example", "base_url":"https://example.test",
            "model_mappings":[]
        }]}
    }"#;

    fn fixture() -> (tempfile::TempDir, AppPaths) {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().join("data"));
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        (temp, paths)
    }

    #[tokio::test]
    async fn unified_mappings_expose_only_enabled_namespaced_provider_presets() {
        let (temp, paths) = fixture();
        for id in ["pack.alpha", "pack.beta"] {
            let folder = temp.path().join(id);
            std::fs::create_dir_all(&folder).unwrap();
            let manifest = serde_json::json!({
                "id":id, "name":"Sample", "version":"1.0.0", "schema_version":1,
                "contributes":{"provider_presets":[{
                    "id":"primary", "platform":"codex", "label":"Example", "provider":"Example",
                    "default_name":"Example API", "base_url":"https://example.test/v1",
                    "interface_format":"openai-responses", "model_mappings":[{"from":"local","to":"up"}]
                }]}
            });
            std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
            let summary = PluginService::install_folder(&paths, folder.to_str().unwrap())
                .await
                .unwrap();
            assert_eq!(summary.preset_count, 1);
        }
        let presets = PluginService::list_enabled_presets(&paths).unwrap();
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[0].preset.id, "pack.alpha:primary");
        assert_eq!(presets[1].preset.id, "pack.beta:primary");
        PluginService::set_enabled(&paths, "pack.alpha", false)
            .await
            .unwrap();
        let presets = PluginService::list_enabled_presets(&paths).unwrap();
        assert_eq!(
            serde_json::to_value(presets).unwrap(),
            serde_json::json!([{
                "id":"pack.beta:primary", "plugin_id":"pack.beta", "platform":"codex",
                "label":"Example", "provider":"Example", "default_name":"Example API",
                "base_url":"https://example.test/v1", "interface_format":"openai-responses",
                "model_mappings":[{"from":"local","to":"up"}]
            }])
        );
    }

    #[test]
    fn unified_mappings_reject_duplicate_or_invalid_provider_presets() {
        let valid = serde_json::json!({
            "id":"primary", "platform":"codex", "label":"Example", "provider":"Example",
            "default_name":"Example API", "base_url":"https://example.test/v1",
            "interface_format":"openai", "model_mappings":[{"from":"local","to":"up"}]
        });
        let mut cases = vec![vec![valid.clone(), valid.clone()]];
        for (key, value) in [
            ("base_url", serde_json::json!("file:///local")),
            ("interface_format", serde_json::json!("invalid")),
            ("platform", serde_json::json!("invalid")),
            (
                "model_mappings",
                serde_json::json!([{"from":"local","to":" "}]),
            ),
        ] {
            let mut preset = valid.clone();
            preset[key] = value;
            cases.push(vec![preset]);
        }
        for presets in cases {
            let manifest = serde_json::json!({"id":"demo", "name":"Test", "contributes":{"provider_presets":presets}});
            assert!(
                parse_manifest(manifest.to_string().as_bytes()).is_err(),
                "{manifest}"
            );
        }
    }

    #[tokio::test]
    async fn installed_pack_reads_ot_metadata_and_rejects_untrusted_script_sources() {
        let (temp, paths) = fixture();
        let sample = include_str!("../../../examples/middleware/response-transform/plugin.json");
        let source = temp.path().join("sample");
        fs::create_dir_all(&source).unwrap();
        let manifest = source.join("plugin.json");
        let script = source.join("middleware.js");
        for (needle, replacement) in [
            ("middleware.js", "other.js"),
            ("response.transform", "fs.read"),
            ("onResponse", "notAHook"),
            ("\"schema_version\": 1", "\"schema_version\": 2"),
        ] {
            let invalid = sample.replace(needle, replacement);
            assert_ne!(invalid, sample);
            assert!(parse_manifest(invalid.as_bytes()).is_err(), "{replacement}");
        }
        fs::write(&manifest, sample).unwrap();
        assert!(
            PluginService::install_folder(&paths, source.to_str().unwrap())
                .await
                .is_err()
        );
        for js in [
            "function onResponse( ".to_owned(),
            " ".repeat(256 * 1024 + 1),
        ] {
            fs::write(&script, js).unwrap();
            assert!(
                PluginService::install_folder(&paths, source.to_str().unwrap())
                    .await
                    .is_err()
            );
        }
        let archive = temp.path().join("remote.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for (name, contents) in [
            ("plugin.json", sample),
            ("middleware.js", "function onResponse(body){return body;}"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, contents.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        assert!(
            PluginService::install_download(&paths, &fs::read(&archive).unwrap(), None)
                .await
                .is_err()
        );
        assert!(PluginService::list(&paths).unwrap().is_empty());
        let data = br#"{"schema_version":1,"id":"pack.data","name":"Demo","version":"1.0","description":"Data only","author":"Test","license":"MIT","contributes":{}}"#;
        fs::write(&manifest, data).unwrap();
        let summary = PluginService::install_folder(&paths, source.to_str().unwrap())
            .await
            .unwrap();
        let row = serde_json::to_value(&summary).unwrap();
        assert_eq!(row["description"], "Data only");
        assert_eq!(row["has_middleware"], false);
        assert!(!pack_dir(&paths, &summary.id).join("middleware.js").exists());
        PluginService::uninstall(&paths, &summary.id).await.unwrap();
        fs::write(&archive, data).unwrap();
        let summary =
            PluginService::install_download(&paths, &fs::read(&archive).unwrap(), Some(""))
                .await
                .unwrap();
        assert_eq!(serde_json::to_value(&summary).unwrap()["source"], "url");
        assert!(
            !PluginService::get_detail(&paths, &summary.id)
                .unwrap()
                .advisory_hash_mismatch
        );
        fs::write(&archive, sample).unwrap();
        assert!(
            PluginService::install_download(&paths, &fs::read(&archive).unwrap(), None)
                .await
                .is_err()
        );
    }

    #[test]
    fn installed_pack_cannot_replace_a_missing_script_from_account_json() {
        let chain = crate::models::pipeline::resolve_pipeline(&serde_json::json!({"pipeline":{
            "version":2,"request":{"mode":"process","chain":[{"id":"pack:not-installed","enabled":true,
                "config":{"script":"function onRequest(){return {bad:true}}"}}]},
            "response":{"mode":"process","chain":[]}}}).to_string()).unwrap().unwrap();
        let outcome = crate::services::plugin_middleware::apply_chain(
            &chain,
            b"{}",
            "perAttempt",
            &serde_json::json!({}),
        );
        assert_eq!(outcome.bytes, b"{}");
    }

    #[tokio::test]
    async fn plugin_pack_install_lifecycle() {
        let (_temp, paths) = fixture();
        let source = std::env::temp_dir().join(format!("pack-source-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("manifest.json"), MANIFEST).unwrap();
        let summary = PluginService::install_folder(&paths, source.to_string_lossy().as_ref())
            .await
            .unwrap();
        assert_eq!(summary.id, "pack.example");
        assert_eq!(PluginService::list(&paths).unwrap().len(), 1);
        assert_eq!(
            PluginService::list_enabled_presets(&paths).unwrap().len(),
            1
        );
        PluginService::set_enabled(&paths, "pack.example", false)
            .await
            .unwrap();
        assert!(PluginService::list_enabled_presets(&paths)
            .unwrap()
            .is_empty());
        assert!(
            PluginService::install_folder(&paths, source.to_string_lossy().as_ref())
                .await
                .is_err()
        );
        PluginService::uninstall(&paths, "pack.example")
            .await
            .unwrap();
        assert!(PluginService::list(&paths).unwrap().is_empty());
        std::fs::remove_dir_all(source).unwrap();
    }

    #[tokio::test]
    async fn plugin_pack_advisory_hash_matches_source_policy() {
        use sha2::{Digest, Sha256};
        let (_temp, paths) = fixture();
        let archive = std::env::temp_dir().join(format!("pack-{}.zip", uuid::Uuid::new_v4()));
        {
            let file = std::fs::File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("manifest.json", options).unwrap();
            std::io::Write::write_all(&mut zip, MANIFEST.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let bytes = std::fs::read(&archive).unwrap();
        let correct = format!("{:x}", Sha256::digest(&bytes));
        let summary = PluginService::install_download(&paths, &bytes, Some(&correct))
            .await
            .unwrap();
        assert!(
            !PluginService::get_detail(&paths, &summary.id)
                .unwrap()
                .advisory_hash_mismatch
        );
        PluginService::uninstall(&paths, &summary.id).await.unwrap();
        // Advisory mismatch is recorded, not a hard install failure.
        let summary = PluginService::install_download(&paths, &bytes, Some("wrong"))
            .await
            .unwrap();
        assert!(
            PluginService::get_detail(&paths, &summary.id)
                .unwrap()
                .advisory_hash_mismatch
        );
        std::fs::remove_file(&archive).unwrap();
    }

    #[tokio::test]
    async fn plugin_pack_id_cannot_escape_root() {
        let (_temp, paths) = fixture();
        for id in ["..", ".", "../escape", ".hidden", "a..b"] {
            assert!(
                PluginService::uninstall(&paths, id).await.is_err(),
                "{id} must be rejected"
            );
            assert!(
                PluginService::set_enabled(&paths, id, true).await.is_err(),
                "{id} must be rejected"
            );
        }
    }

    #[test]
    fn plugin_pack_archive_cannot_escape_root() {
        assert!(PluginService::safe_relative_path("../escape").is_none());
        assert!(PluginService::safe_relative_path("/absolute").is_none());
        assert!(PluginService::safe_relative_path("nested/ok.js").is_some());
        assert!(parse_manifest(br#"{"id":"../escape","name":"bad"}"#).is_err());
    }
    #[tokio::test]
    async fn provider_pack_local_only_and_disabled_until_review() {
        let (_temp, paths) = fixture();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/providers/xingchi");
        let bytes = fs::read(source.join("plugin.json")).unwrap();
        assert!(PluginService::install_download(&paths, &bytes, None)
            .await
            .is_err());
        let row = PluginService::install_folder(&paths, source.to_str().unwrap())
            .await
            .unwrap();
        assert!(!row.enabled);
        assert!(PluginService::list_enabled_presets(&paths)
            .unwrap()
            .is_empty());
        PluginService::set_enabled(&paths, &row.id, true)
            .await
            .unwrap();
        assert!(!PluginService::list_enabled_presets(&paths)
            .unwrap()
            .is_empty());
        fs::write(pack_dir(&paths, &row.id).join("provider.js"), "changed").unwrap();
        assert!(
            !PluginService::get_detail(&paths, &row.id)
                .unwrap()
                .summary
                .enabled
        );
        assert!(PluginService::set_enabled(&paths, &row.id, true)
            .await
            .is_err());
        let installed = PluginService::install_folder(&paths, source.to_str().unwrap())
            .await
            .unwrap();
        assert!(!installed.enabled);
    }
}
