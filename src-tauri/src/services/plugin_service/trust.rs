//! Verified installation snapshots shared by the catalog, task runner and middleware loader.
use super::*;
use crate::models::account_provider::ProviderCatalog;
use std::collections::BTreeMap;

pub(super) fn fingerprint(
    manifest: &[u8],
    middleware: Option<&[u8]>,
    provider: Option<&[u8]>,
) -> String {
    let mut hash = Sha256::new();
    for bytes in [
        manifest,
        middleware.unwrap_or_default(),
        provider.unwrap_or_default(),
    ] {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    format!("{:x}", hash.finalize())
}

pub(crate) struct ProviderPackage {
    pub script: Option<String>,
    pub revision: String,
    pub(super) middleware: Option<Vec<u8>>,
}

pub(super) fn trust_file(paths: &AppPaths, id: &str) -> PathBuf {
    paths
        .data_dir
        .join("provider-trust")
        .join(format!("{id}.sha256"))
}

// An unreadable marker is never equivalent to there being no pin. Check the
// host directory as well: neither reading nor rotating a pin follows links.
pub(super) fn has_pin(pin: &Path) -> Result<bool, AppError> {
    match std::fs::symlink_metadata(pin.parent().unwrap()) {
        Ok(meta) if meta.is_dir() && !linked(&meta) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        _ => return Err(changed()),
    }
    match std::fs::symlink_metadata(pin) {
        Ok(meta) if meta.is_file() && !linked(&meta) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(changed()),
    }
}

pub(super) fn changed() -> AppError {
    AppError::Validation {
        code: "plugin.provider_changed",
        message: "插件内容已变化，请重新从本地文件夹安装并确认。".into(),
        details: None,
        recoverable: true,
    }
}

pub(super) struct InstalledPack {
    pub(super) dir: PathBuf,
    pub(super) bytes: Vec<u8>,
    pub(super) manifest: PluginManifest,
    pub(super) info: InstallInfo,
}

impl InstalledPack {
    pub(super) fn read(paths: &AppPaths, id: &str) -> Result<Self, AppError> {
        validate_pack_id(id)?;
        let dir = pack_dir(paths, id);
        if linked(&fs::symlink_metadata(packs_dir(paths))?) {
            return Err(changed());
        }
        let bytes = read_manifest(&dir)?;
        let manifest = parse_manifest(&bytes)?;
        if manifest.id != id {
            return Err(changed());
        }
        let info = read_info(&dir)?;
        Ok(Self {
            dir,
            bytes,
            manifest,
            info,
        })
    }

    // Pin even data-only V2 manifests: they can still affect provider suggestions and presets.
    pub(super) fn verify(
        &self,
        paths: &AppPaths,
        require_trust: bool,
    ) -> Result<Option<ProviderPackage>, AppError> {
        let pin = trust_file(paths, &self.manifest.id);
        let pinned = has_pin(&pin)?;
        if self.manifest.schema_version == 1 {
            if pinned || self.info.installation.is_some() {
                return Err(changed());
            }
            if self.manifest.middleware_descriptor().is_some() {
                runtime::verified(&self.dir, &self.bytes, &self.manifest, &self.info)?;
            }
            return Ok(None);
        }
        if self.info.source != "local" {
            return Err(changed());
        }
        let script = self
            .manifest
            .contributes
            .provider_script
            .as_ref()
            .map(|_| read_file(&self.dir, "provider.js", MANIFEST_MAX_BYTES))
            .transpose()?;
        let middleware = self
            .manifest
            .contributes
            .middleware
            .as_ref()
            .map(|_| read_file(&self.dir, "middleware.js", MANIFEST_MAX_BYTES))
            .transpose()?;
        let hash = fingerprint(&self.bytes, middleware.as_deref(), script.as_deref());
        if self.info.fingerprint.as_ref() != Some(&hash) {
            return Err(changed());
        }
        let installation = self.info.installation.as_deref().ok_or_else(changed)?;
        let revision = format!("{installation}:{hash}");
        if require_trust && !pinned {
            return Err(changed());
        }
        if pinned {
            let expected = read_file(
                pin.parent().unwrap(),
                pin.file_name().unwrap().to_str().unwrap(),
                4096,
            )?;
            if expected != revision.as_bytes() {
                return Err(changed());
            }
        }
        Ok(Some(ProviderPackage {
            revision,
            middleware,
            script: script
                .map(String::from_utf8)
                .transpose()
                .map_err(|_| changed())?,
        }))
    }
}

pub(crate) async fn trusted_package(
    paths: &AppPaths,
    id: &str,
) -> Result<(PluginManifest, ProviderPackage), AppError> {
    let pack = InstalledPack::read(paths, id)?;
    if !pack.info.enabled {
        return Err(AppError::Validation {
            code: "plugin.provider_disabled",
            message: "供应商插件未启用。".into(),
            details: None,
            recoverable: true,
        });
    }
    let provider = pack.verify(paths, true)?.ok_or_else(changed)?;
    Ok((pack.manifest, provider))
}

impl PluginService {
    pub async fn provider_catalog(paths: &AppPaths) -> Result<ProviderCatalog, AppError> {
        let _guard = LIFECYCLE.read().await;
        Self::catalog_under_lock(paths).await
    }

    pub(crate) async fn catalog_under_lock(paths: &AppPaths) -> Result<ProviderCatalog, AppError> {
        let mut revisions = BTreeMap::new();
        let mut packs = Vec::new();
        let mut warnings = Vec::new();
        let root = packs_dir(paths);
        if root.try_exists()? {
            for entry in fs::read_dir(&root)? {
                let entry = entry?;
                let id = entry.file_name().to_string_lossy().into_owned();
                if !entry.file_type()?.is_dir() || validate_pack_id(&id).is_err() {
                    continue;
                }
                match InstalledPack::read(paths, &id) {
                    Ok(pack) if pack.manifest.schema_version == 2 => {
                        let mut available = pack.info.enabled;
                        match pack.verify(paths, available) {
                            Ok(Some(provider)) => {
                                revisions.insert(id.clone(), provider.revision);
                            }
                            _ => {
                                available = false;
                                warnings.push(format!(
                                    "{id}: 供应商插件内容已变化或未确认，请重新安装。"
                                ));
                            }
                        }
                        packs.push((pack.manifest, available));
                    }
                    Ok(_) => (),
                    Err(_) => warnings.push(format!("{id}: 插件清单不可用。")),
                }
            }
        }
        let mut catalog = crate::services::provider_registry::catalog(packs, warnings);
        if !revisions.is_empty() {
            catalog.revision = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&(&catalog.revision, revisions))?)
            );
        }
        Ok(catalog)
    }
}
