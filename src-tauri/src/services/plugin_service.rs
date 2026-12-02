//! Route plugin packs: install, enable, disable, list presets. Separate from
//! the external Tauri application plugin registry.

use crate::error::AppError;
use crate::models::plugin::{parse_manifest, validate_pack_id, PluginManifest};
use crate::paths::AppPaths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const MAX_PACK_DOWNLOAD_BYTES: u64 = 16 * 1024 * 1024;

/// Download a pack archive on the host with a hard size cap and short timeout.
pub async fn download_pack_bytes(url: &str) -> Result<Vec<u8>, AppError> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_download",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_download",
            message: format!("Could not download plugin pack: {error}"),
            details: None,
            recoverable: true,
        })?;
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
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub preset_count: usize,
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
    pub id: String,
    pub pack_id: String,
    pub label: String,
    pub platform: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstallInfo {
    enabled: bool,
    #[serde(default)]
    advisory_hash_mismatch: bool,
}

fn hex_encode(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn packs_dir(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("plugin-packs")
}

fn pack_dir(paths: &AppPaths, id: &str) -> PathBuf {
    packs_dir(paths).join(id)
}

fn read_info(path: &Path) -> Result<InstallInfo, AppError> {
    let text = fs::read_to_string(path.join("install.json")).map_err(|error| AppError::Filesystem {
        code: "filesystem.plugin_pack_info",
        message: format!("Could not read plugin install info: {error}"),
        details: None,
        recoverable: true,
    })?;
    serde_json::from_str(&text).map_err(|error| AppError::Validation {
        code: "validation.plugin_pack_info",
        message: format!("Invalid plugin install info: {error}"),
        details: None,
        recoverable: true,
    })
}

fn write_info(path: &Path, info: &InstallInfo) -> Result<(), AppError> {
    fs::write(path.join("install.json"), serde_json::to_vec_pretty(info).unwrap())
        .map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_info",
            message: format!("Could not write plugin install info: {error}"),
            details: None,
            recoverable: true,
        })
}

fn manifest_of(path: &Path) -> Result<PluginManifest, AppError> {
    let bytes = fs::read(path.join("manifest.json")).map_err(|error| AppError::Filesystem {
        code: "filesystem.plugin_pack_manifest",
        message: format!("Could not read plugin manifest: {error}"),
        details: None,
        recoverable: true,
    })?;
    parse_manifest(&bytes)
}

fn preset_count(manifest: &PluginManifest) -> usize {
    manifest
        .contributes
        .as_ref()
        .map(|contributes| contributes.presets.len())
        .unwrap_or(0)
}

pub struct PluginService;

impl PluginService {
    pub fn list(paths: &AppPaths) -> Result<Vec<PluginSummary>, AppError> {
        let root = packs_dir(paths);
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for entry in fs::read_dir(&root).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_list",
            message: format!("Could not list plugin packs: {error}"),
            details: None,
            recoverable: true,
        })? {
            let path = entry.map_err(|error| AppError::Filesystem {
                code: "filesystem.plugin_pack_list",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
            if !path.path().is_dir() {
                continue;
            }
            let manifest = manifest_of(&path.path())?;
            let info = read_info(&path.path())?;
            let count = preset_count(&manifest);
            rows.push(PluginSummary {
                id: manifest.id,
                name: manifest.name,
                version: manifest.version,
                enabled: info.enabled,
                preset_count: count,
            });
        }
        rows.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(rows)
    }

    pub fn get_detail(paths: &AppPaths, id: &str) -> Result<PluginDetail, AppError> {
        validate_pack_id(id)?;
        let path = pack_dir(paths, id);
        let manifest = manifest_of(&path)?;
        let info = read_info(&path)?;
        Ok(PluginDetail {
            summary: PluginSummary {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                enabled: info.enabled,
                preset_count: preset_count(&manifest),
            },
            manifest,
            advisory_hash_mismatch: info.advisory_hash_mismatch,
        })
    }

    /// Install a pack from a host-visible folder. The folder must not be a
    /// parent-traversal path; on failure no existing pack is modified.
    pub fn install_folder(paths: &AppPaths, folder: &str) -> Result<PluginSummary, AppError> {
        let source = PathBuf::from(folder);
        if !source.exists() || !source.is_dir() {
            return Err(AppError::Validation {
                code: "validation.plugin_pack_folder",
                message: "Plugin pack folder does not exist on this host".to_string(),
                details: None,
                recoverable: true,
            });
        }
        let manifest = manifest_of(&source)?;
        validate_pack_id(&manifest.id)?;
        let destination = pack_dir(paths, &manifest.id);
        if destination.exists() {
            return Err(AppError::Validation {
                code: "validation.plugin_pack_duplicate",
                message: "Plugin pack id is already installed".to_string(),
                details: None,
                recoverable: true,
            });
        }
        let staged = packs_dir(paths).join(format!(".{}.staging", manifest.id));
        let _ = fs::remove_dir_all(&staged);
        fs::create_dir_all(&staged).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_install",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
        Self::copy_tree(&source, &staged)?;
        write_info(&staged, &InstallInfo { enabled: true, advisory_hash_mismatch: false })?;
        fs::rename(&staged, &destination).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_install",
            message: format!("Could not finalize plugin install: {error}"),
            details: None,
            recoverable: true,
        })?;
        let count = preset_count(&manifest);
        Ok(PluginSummary {
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            enabled: true,
            preset_count: count,
        })
    }

    /// Install from a zip archive. Entry paths are checked before extraction;
    /// advisory hashes are recorded but do not change the trust decision.
    pub fn install_zip(
        paths: &AppPaths,
        archive: &Path,
        advisory_hash: Option<&str>,
    ) -> Result<PluginSummary, AppError> {
        use sha2::{Digest, Sha256};
        let archive_bytes = fs::read(archive).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_archive",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
        let actual_hash = hex_encode(&Sha256::digest(&archive_bytes));
        let file = fs::File::open(archive).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_archive",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
        let mut zip = zip::ZipArchive::new(file).map_err(|error| AppError::Validation {
            code: "validation.plugin_pack_archive",
            message: format!("Invalid plugin archive: {error}"),
            details: None,
            recoverable: true,
        })?;
        let root = tempfile::tempdir().map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_archive",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|error| AppError::Validation {
                code: "validation.plugin_pack_archive",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
            let name = entry.name().to_string();
            let safe = Self::safe_relative_path(&name).ok_or_else(|| AppError::Validation {
                code: "validation.plugin_pack_escape",
                message: "Archive entry escapes the plugin root".to_string(),
                details: Some(name),
                recoverable: true,
            })?;
            let target = root.path().join(safe);
            if entry.is_dir() {
                fs::create_dir_all(&target).map_err(|error| AppError::Filesystem {
                    code: "filesystem.plugin_pack_archive",
                    message: error.to_string(),
                    details: None,
                    recoverable: true,
                })?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| AppError::Filesystem {
                    code: "filesystem.plugin_pack_archive",
                    message: error.to_string(),
                    details: None,
                    recoverable: true,
                })?;
            }
            let mut writer = fs::File::create(&target).map_err(|error| AppError::Filesystem {
                code: "filesystem.plugin_pack_archive",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
            std::io::copy(&mut entry, &mut writer).map_err(|error| AppError::Filesystem {
                code: "filesystem.plugin_pack_archive",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
        }
        let summary = Self::install_folder(paths, root.path().to_string_lossy().as_ref())?;
        if let Some(expected) = advisory_hash {
            let mismatch = expected.trim().to_ascii_lowercase() != actual_hash;
            let path = pack_dir(paths, &summary.id);
            let mut info = read_info(&path)?;
            info.advisory_hash_mismatch = mismatch;
            write_info(&path, &info)?;
        }
        Ok(summary)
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

    fn copy_tree(source: &Path, destination: &Path) -> Result<(), AppError> {
        for entry in fs::read_dir(source).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_install",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })? {
            let entry = entry.map_err(|error| AppError::Filesystem {
                code: "filesystem.plugin_pack_install",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
            let target = destination.join(entry.file_name());
            let metadata = entry.metadata().map_err(|error| AppError::Filesystem {
                code: "filesystem.plugin_pack_install",
                message: error.to_string(),
                details: None,
                recoverable: true,
            })?;
            if metadata.is_dir() {
                fs::create_dir_all(&target).map_err(|error| AppError::Filesystem {
                    code: "filesystem.plugin_pack_install",
                    message: error.to_string(),
                    details: None,
                    recoverable: true,
                })?;
                Self::copy_tree(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), &target).map_err(|error| AppError::Filesystem {
                    code: "filesystem.plugin_pack_install",
                    message: error.to_string(),
                    details: None,
                    recoverable: true,
                })?;
            }
        }
        Ok(())
    }

    pub fn uninstall(paths: &AppPaths, id: &str) -> Result<(), AppError> {
        validate_pack_id(id)?;
        let path = pack_dir(paths, id);
        if !path.exists() {
            return Ok(());
        }
        fs::remove_dir_all(&path).map_err(|error| AppError::Filesystem {
            code: "filesystem.plugin_pack_uninstall",
            message: error.to_string(),
            details: None,
            recoverable: true,
        })
    }

    pub fn set_enabled(paths: &AppPaths, id: &str, enabled: bool) -> Result<(), AppError> {
        validate_pack_id(id)?;
        let path = pack_dir(paths, id);
        let mut info = read_info(&path)?;
        info.enabled = enabled;
        write_info(&path, &info)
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
            for preset in detail.manifest.contributes.map(|c| c.presets).unwrap_or_default() {
                presets.push(PluginPreset {
                    id: preset.id,
                    pack_id: summary.id.clone(),
                    label: preset.label,
                    platform: preset.platform,
                });
            }
        }
        Ok(presets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{"id":"pack.example","name":"Example","version":"1.0","contributes":{"presets":[{"id":"p1","label":"P1","platform":"claude","interface_format":"anthropic"}],"middleware":[]}}"#;

    fn fixture() -> (tempfile::TempDir, AppPaths) {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().join("data"));
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        (temp, paths)
    }

    #[test]
    fn plugin_pack_install_lifecycle() {
        let (_temp, paths) = fixture();
        let source = std::env::temp_dir().join(format!("pack-source-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("manifest.json"), MANIFEST).unwrap();
        let summary = PluginService::install_folder(&paths, source.to_string_lossy().as_ref()).unwrap();
        assert_eq!(summary.id, "pack.example");
        assert_eq!(PluginService::list(&paths).unwrap().len(), 1);
        assert_eq!(PluginService::list_enabled_presets(&paths).unwrap().len(), 1);
        PluginService::set_enabled(&paths, "pack.example", false).unwrap();
        assert!(PluginService::list_enabled_presets(&paths).unwrap().is_empty());
        assert!(PluginService::install_folder(&paths, source.to_string_lossy().as_ref()).is_err());
        PluginService::uninstall(&paths, "pack.example").unwrap();
        assert!(PluginService::list(&paths).unwrap().is_empty());
        std::fs::remove_dir_all(source).unwrap();
    }

    #[test]
    fn plugin_pack_advisory_hash_matches_source_policy() {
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
        let correct = hex_encode(Sha256::digest(&bytes));
        let summary = PluginService::install_zip(&paths, &archive, Some(&correct)).unwrap();
        assert!(!PluginService::get_detail(&paths, &summary.id).unwrap().advisory_hash_mismatch);
        PluginService::uninstall(&paths, &summary.id).unwrap();
        // Advisory mismatch is recorded, not a hard install failure.
        let summary = PluginService::install_zip(&paths, &archive, Some("wrong")).unwrap();
        assert!(PluginService::get_detail(&paths, &summary.id).unwrap().advisory_hash_mismatch);
        std::fs::remove_file(&archive).unwrap();
    }

    #[test]
    fn plugin_pack_id_cannot_escape_root() {
        let (_temp, paths) = fixture();
        for id in ["..", ".", "../escape", ".hidden", "a..b"] {
            assert!(PluginService::uninstall(&paths, id).is_err(), "{id} must be rejected");
            assert!(PluginService::set_enabled(&paths, id, true).is_err(), "{id} must be rejected");
        }
    }

    #[test]
    fn plugin_pack_archive_cannot_escape_root() {
        assert!(PluginService::safe_relative_path("../escape").is_none());
        assert!(PluginService::safe_relative_path("/absolute").is_none());
        assert!(PluginService::safe_relative_path("nested/ok.js").is_some());
        assert!(parse_manifest(br#"{"id":"../escape","name":"bad"}"#).is_err());
    }
}
