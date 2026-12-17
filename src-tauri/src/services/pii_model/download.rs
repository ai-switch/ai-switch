//! On-demand, verified download of the optional PII model. Only complete files
//! whose size and SHA-256 match the pinned manifest are ever activated.

use super::manifest::{all_artifacts, resolve_url, Artifact};
use crate::error::AppError;
use crate::paths::AppPaths;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Idle,
    Downloading { bytes: u64, total: u64 },
    Failed(String),
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadProgress {
    pub state: DownloadState,
    pub installed: Vec<String>,
}

pub struct PiiDownloadManager {
    state: RwLock<DownloadState>,
    operation: tokio::sync::Mutex<()>,
    canceled: Arc<AtomicBool>,
    cancellation: tokio::sync::Notify,
}

impl Default for PiiDownloadManager {
    fn default() -> Self {
        Self {
            state: RwLock::new(DownloadState::Idle),
            operation: tokio::sync::Mutex::new(()),
            canceled: Arc::new(AtomicBool::new(false)),
            cancellation: tokio::sync::Notify::new(),
        }
    }
}

impl PiiDownloadManager {
    pub async fn state(&self) -> DownloadState {
        self.state.read().await.clone()
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        self.cancellation.notify_waiters();
    }

    fn model_dir(paths: &AppPaths) -> PathBuf {
        paths.data_dir.join("pii-model")
    }

    pub fn artifact_path(paths: &AppPaths, artifact: &Artifact) -> PathBuf {
        Self::model_dir(paths).join(artifact.name)
    }

    pub fn installed(paths: &AppPaths) -> bool {
        all_artifacts().iter().all(|artifact| {
            crate::services::pii_model::manifest::verify_file(
                &Self::artifact_path(paths, artifact),
                artifact,
            )
            .is_ok()
        })
    }

    pub async fn delete(&self, paths: &AppPaths) -> Result<(), AppError> {
        self.cancel();
        let _operation = self.operation.lock().await;
        let dir = Self::model_dir(paths);
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir)
                .await
                .map_err(|error| AppError::Filesystem {
                    code: "filesystem.pii_model_delete",
                    message: format!("Could not delete PII model: {error}"),
                    details: None,
                    recoverable: true,
                })?;
        }
        *self.state.write().await = DownloadState::Idle;
        Ok(())
    }

    /// Download and verify every artifact; a partial file is removed and never
    /// replaces an installed model. `fetch` returns one chunk and is injectable
    /// so cancellation and hash failures can be tested without network.
    pub(crate) async fn install_with_fetch<F, Fut>(
        &self,
        paths: &AppPaths,
        fetch: F,
    ) -> Result<(), AppError>
    where
        F: Fn(&Artifact, u64) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<u8>, String>>,
    {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| AppError::Validation {
                code: "validation.pii_model_busy",
                message: "模型下载或删除正在进行".into(),
                details: None,
                recoverable: true,
            })?;
        self.canceled.store(false, Ordering::SeqCst);
        let dir = Self::model_dir(paths);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|error| AppError::Filesystem {
                code: "filesystem.pii_model_dir",
                message: format!("Could not create PII model directory: {error}"),
                details: None,
                recoverable: true,
            })?;
        let total = all_artifacts().iter().map(|artifact| artifact.size).sum();
        let mut completed = 0u64;
        *self.state.write().await = DownloadState::Downloading { bytes: 0, total };
        for artifact in all_artifacts() {
            let destination = Self::artifact_path(paths, &artifact);
            if super::manifest::verify_file(&destination, &artifact).is_ok() {
                completed += artifact.size;
                *self.state.write().await = DownloadState::Downloading {
                    bytes: completed,
                    total,
                };
                continue;
            }
            let temporary = destination.with_extension(format!("{}.partial", artifact.name));
            let mut written = 0u64;
            let result = async {
                let mut file = tokio::fs::File::create(&temporary)
                    .await
                    .map_err(|e| e.to_string())?;
                while written < artifact.size {
                    if self.canceled.load(Ordering::SeqCst) {
                        return Err("cancelled".to_string());
                    }
                    let cancelled = self.cancellation.notified();
                    tokio::pin!(cancelled);
                    cancelled.as_mut().enable();
                    if self.canceled.load(Ordering::SeqCst) {
                        return Err("cancelled".into());
                    }
                    let chunk = tokio::select! {
                        biased;
                        _ = cancelled => return Err("cancelled".into()),
                        result = fetch(&artifact, written) => result?,
                    };
                    if self.canceled.load(Ordering::SeqCst) {
                        return Err("cancelled".into());
                    }
                    if chunk.len() as u64 > artifact.size - written {
                        return Err("artifact exceeded pinned size".into());
                    }
                    if chunk.is_empty() {
                        return Err("transport ended early".to_string());
                    }
                    use tokio::io::AsyncWriteExt;
                    file.write_all(&chunk).await.map_err(|e| e.to_string())?;
                    written += chunk.len() as u64;
                    *self.state.write().await = DownloadState::Downloading {
                        bytes: completed + written.min(artifact.size),
                        total,
                    };
                }
                use tokio::io::AsyncWriteExt;
                file.flush().await.map_err(|error| error.to_string())?;
                drop(file);
                crate::services::pii_model::manifest::verify_file(&temporary, &artifact)?;
                tokio::fs::rename(&temporary, &destination)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok::<(), String>(())
            }
            .await;
            if let Err(error) = result {
                let _ = tokio::fs::remove_file(&temporary).await;
                *self.state.write().await =
                    if self.canceled.load(Ordering::SeqCst) || error == "cancelled" {
                        DownloadState::Idle
                    } else {
                        DownloadState::Failed(match error.as_str() {
                            "hash mismatch"
                            | "size or file type mismatch"
                            | "artifact exceeded pinned size"
                            | "transport ended early" => error,
                            _ => "download failed".into(),
                        })
                    };
                return Err(AppError::Validation {
                    code: "validation.pii_model_download",
                    message: "PII model download was not completed; no partial file was installed"
                        .to_string(),
                    details: None,
                    recoverable: true,
                });
            }
            completed += artifact.size;
        }
        if self.canceled.load(Ordering::SeqCst) {
            *self.state.write().await = DownloadState::Idle;
            return Err(download_error());
        }
        let paths = paths.clone();
        let prepared = tokio::task::spawn_blocking(move || prepare_runtime(&paths)).await;
        if self.canceled.load(Ordering::SeqCst) {
            *self.state.write().await = DownloadState::Idle;
            return Err(download_error());
        }
        if !matches!(prepared, Ok(Ok(_))) {
            *self.state.write().await = DownloadState::Failed("runtime preparation failed".into());
            return Err(download_error());
        }
        *self.state.write().await = DownloadState::Ready;
        Ok(())
    }

    /// Production fetcher. Mirrors keep the same pinned trust anchor.
    pub async fn start(&self, paths: &AppPaths, mirror: Option<&str>) -> Result<(), AppError> {
        if let Some(mirror) = mirror.map(str::trim).filter(|value| !value.is_empty()) {
            let valid = reqwest::Url::parse(mirror).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
            });
            if !valid {
                return Err(AppError::Validation {
                    code: "validation.pii_model_mirror",
                    message: "模型镜像必须为不含凭据、查询或片段的 HTTP(S) 地址".into(),
                    details: None,
                    recoverable: true,
                });
            }
        }
        if super::manifest::ort_asset().is_none() {
            return Err(AppError::Validation {
                code: "validation.pii_model_unsupported",
                message: "当前平台不支持本地 PII 模型下载".into(),
                details: None,
                recoverable: false,
            });
        }
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|_| download_error())?;
        let urls: Vec<(Artifact, String)> = all_artifacts()
            .into_iter()
            .map(|artifact| {
                let url = resolve_url(&artifact, mirror);
                (artifact, url)
            })
            .collect();
        self.install_with_fetch(paths, |artifact, offset| {
            let client = client.clone();
            let url = urls
                .iter()
                .find(|(item, _)| item.name == artifact.name)
                .map(|(_, url)| url.clone())
                .unwrap_or_default();
            let cancel = self.canceled.clone();
            let remaining = artifact.size.saturating_sub(offset);
            async move {
                if cancel.load(Ordering::SeqCst) {
                    return Err("cancelled".to_string());
                }
                let response = client
                    .get(&url)
                    .header("Range", format!("bytes={offset}-"))
                    .send()
                    .await
                    .map_err(|_| "artifact transport failed".to_string())?;
                if !response.status().is_success()
                    || (offset > 0 && response.status() != reqwest::StatusCode::PARTIAL_CONTENT)
                {
                    return Err("download endpoint did not serve the requested artifact".into());
                }
                if response
                    .content_length()
                    .is_some_and(|size| size > remaining)
                {
                    return Err("artifact exceeded pinned size".into());
                }
                use futures_util::StreamExt;
                let mut stream = response.bytes_stream();
                let mut bytes = Vec::new();
                while let Some(chunk) = stream.next().await {
                    if cancel.load(Ordering::SeqCst) {
                        return Err("cancelled".into());
                    }
                    let chunk = chunk.map_err(|_| "artifact transport failed".to_string())?;
                    if bytes.len() as u64 + chunk.len() as u64 > remaining {
                        return Err("artifact exceeded pinned size".into());
                    }
                    bytes.extend_from_slice(&chunk);
                }
                Ok(bytes)
            }
        })
        .await
    }
}

fn download_error() -> AppError {
    AppError::Validation {
        code: "validation.pii_model_download",
        message: "PII 模型下载或运行库解包失败；请重试".into(),
        details: None,
        recoverable: true,
    }
}

pub fn runtime_library_path(paths: &AppPaths) -> PathBuf {
    paths
        .data_dir
        .join("pii-model/onnxruntime")
        .join(super::manifest::ort_library_file_name())
}

/// Always verify the archive before extracting/loading code. Mirrors never
/// change this trust anchor; a stale or manually-created DLL is not activated.
pub(crate) fn prepare_runtime(paths: &AppPaths) -> Result<PathBuf, String> {
    let artifact = super::manifest::ort_asset().ok_or("unsupported runtime platform")?;
    let archive = PiiDownloadManager::artifact_path(paths, &artifact);
    super::manifest::verify_file(&archive, &artifact)?;
    extract_runtime(
        &archive,
        &paths.data_dir.join("pii-model/onnxruntime"),
        super::manifest::ort_library_file_name(),
    )
}

fn safe_archive_name(name: &str) -> Result<String, String> {
    let name = name.replace('\\', "/");
    if name.starts_with('/')
        || name
            .split('/')
            .any(|part| part == ".." || part.contains(':'))
    {
        return Err("unsafe runtime archive path".into());
    }
    Ok(name)
}

/// Extract regular native-library bytes only, never archive paths or links.
/// Versioned Unix files are copied under the canonical runtime name; symlink
/// aliases in the official archives are intentionally not followed.
pub(crate) fn extract_runtime(
    archive: &Path,
    target: &Path,
    wanted: &str,
) -> Result<PathBuf, String> {
    use std::io::{Read, Write};
    const LIMIT: u64 = 512 * 1024 * 1024;
    let versioned = match wanted {
        "libonnxruntime.so" => "libonnxruntime.so.1.22.0",
        "libonnxruntime.dylib" => "libonnxruntime.1.22.0.dylib",
        _ => wanted,
    };
    let matches = |name: &str| {
        name.rsplit('/')
            .next()
            .is_some_and(|name| name == wanted || name == versioned)
    };
    let mut bytes: Option<Vec<u8>> = None;
    if archive
        .extension()
        .is_some_and(|extension| extension == "zip")
    {
        let file = std::fs::File::open(archive).map_err(|_| "runtime archive unavailable")?;
        let mut zip = zip::ZipArchive::new(file).map_err(|_| "invalid runtime archive")?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|_| "invalid runtime entry")?;
            let name = safe_archive_name(entry.name())?;
            if !matches(&name) || entry.is_dir() {
                continue;
            }
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
                || entry.size() > LIMIT
            {
                return Err("unsafe runtime library".into());
            }
            let mut data = Vec::new();
            entry
                .take(LIMIT + 1)
                .read_to_end(&mut data)
                .map_err(|_| "runtime extraction failed")?;
            if data.is_empty() || data.len() as u64 > LIMIT || bytes.is_some() {
                return Err("invalid runtime library".into());
            }
            bytes = Some(data);
        }
    } else {
        let file = std::fs::File::open(archive).map_err(|_| "runtime archive unavailable")?;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for entry in tar.entries().map_err(|_| "invalid runtime archive")? {
            let mut entry = entry.map_err(|_| "invalid runtime entry")?;
            let name = safe_archive_name(
                &entry
                    .path()
                    .map_err(|_| "unsafe runtime path")?
                    .to_string_lossy(),
            )?;
            if !matches(&name) || !entry.header().entry_type().is_file() {
                continue;
            }
            if entry.size() > LIMIT {
                return Err("oversize runtime library".into());
            }
            let mut data = Vec::new();
            entry
                .take(LIMIT + 1)
                .read_to_end(&mut data)
                .map_err(|_| "runtime extraction failed")?;
            if data.is_empty() || data.len() as u64 > LIMIT || bytes.is_some() {
                return Err("invalid runtime library".into());
            }
            bytes = Some(data);
        }
    }
    let bytes = bytes.ok_or("runtime archive has no regular native library")?;
    std::fs::create_dir_all(target).map_err(|_| "runtime directory unavailable")?;
    let path = target.join(wanted);
    // Do not try to replace a byte-identical DLL already loaded on Windows.
    if std::fs::read(&path).is_ok_and(|existing| existing == bytes) {
        return Ok(path);
    }
    let mut file = tempfile::NamedTempFile::new_in(target).map_err(|_| "runtime staging failed")?;
    file.write_all(&bytes)
        .map_err(|_| "runtime staging failed")?;
    file.persist(&path)
        .map_err(|_| "runtime activation failed")?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;

    async fn paths() -> (tempfile::TempDir, AppPaths) {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().join("data"));
        paths.ensure().await.unwrap();
        (temp, paths)
    }

    fn artifact() -> Artifact {
        crate::services::pii_model::manifest::MODEL_FILES[0]
    }

    #[tokio::test]
    async fn pii_download_rejects_hash_mismatch() {
        let (_temp, paths) = paths().await;
        let manager = PiiDownloadManager::default();
        let error = manager
            .install_with_fetch(&paths, |_artifact, _offset| async {
                Ok(vec![b'x'; artifact().size as usize])
            })
            .await
            .expect_err("wrong bytes must be rejected");
        assert!(format!("{error:?}").contains("validation.pii_model_download"));
        assert!(!PiiDownloadManager::artifact_path(&paths, &artifact()).exists());
        assert_eq!(
            manager.state().await,
            DownloadState::Failed("hash mismatch".into())
        );
    }

    #[tokio::test]
    async fn pii_cancel_removes_partial_not_active() {
        let (_temp, paths) = paths().await;
        let manager = PiiDownloadManager::default();
        let cancel = manager.canceled.clone();
        let error = manager
            .install_with_fetch(&paths, |_artifact, _offset| {
                let cancel = cancel.clone();
                async move {
                    cancel.store(true, Ordering::SeqCst);
                    Ok(vec![0u8; 16])
                }
            })
            .await
            .expect_err("cancelled download must fail");
        assert!(format!("{error:?}").contains("pii_model_download"));
        let partial = PiiDownloadManager::artifact_path(&paths, &artifact())
            .with_extension(format!("{}.partial", artifact().name));
        assert!(!partial.exists(), "partial file must be removed");
        assert!(!PiiDownloadManager::installed(&paths));
    }

    #[tokio::test]
    async fn pii_delete_during_warm_is_safe() {
        let (_temp, paths) = paths().await;
        let manager = crate::services::pii_model::runtime::PiiModelManager::default();
        manager.delete(&paths).await.expect("delete");
        assert!(manager.warm(&paths).await.is_err());
        assert!(!manager.status(&paths).await.installed);
        assert!(!manager.is_warmed().await);
    }

    #[tokio::test]
    async fn pii_runtime_missing_reports_unavailable() {
        let (_temp, paths) = paths().await;
        let manager = crate::services::pii_model::runtime::PiiModelManager::default();
        let status = manager.status(&paths).await;
        assert!(!status.installed);
        assert!(!status.runtime_available);
        assert!(!status.message.contains("sk-"));
    }

    #[test]
    fn pii_diagnostics_do_not_leak_sensitive_inputs() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("leak.json");
        std::fs::write(&path, b"sk-synthetic-secret user@example.test private body").unwrap();
        let error =
            crate::services::pii_model::manifest::verify_file(&path, &artifact()).unwrap_err();
        assert!(!error.contains("sk-synthetic-secret"));
        assert!(!error.contains("user@example.test"));
        assert!(!error.contains("private body"));
    }
}

#[cfg(test)]
mod extraction_regressions {
    use super::*;
    use std::io::Write;

    fn zip_fixture(path: &Path, name: &str) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"native-library-fixture").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn runtime_extraction_picks_only_the_expected_library_and_rejects_traversal() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("runtime.zip");
        let target = root.path().join("native");
        zip_fixture(&archive, "package/lib/onnxruntime.dll");
        let library = extract_runtime(&archive, &target, "onnxruntime.dll").unwrap();
        assert_eq!(std::fs::read(library).unwrap(), b"native-library-fixture");
        zip_fixture(&archive, "../onnxruntime.dll");
        assert!(extract_runtime(&archive, &target, "onnxruntime.dll").is_err());
        assert!(!root.path().join("onnxruntime.dll").exists());
        zip_fixture(&archive, "package/another.dll");
        assert!(
            extract_runtime(&archive, &target, "onnxruntime.dll").is_err(),
            "an old extracted file cannot satisfy a new invalid archive"
        );
    }

    #[test]
    fn runtime_extraction_does_not_follow_archive_links() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("runtime.tgz");
        let gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&path).unwrap(),
            flate2::Compression::default(),
        );
        let mut tar = tar::Builder::new(gz);
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o777);
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_link_name("../../outside").unwrap();
        header.set_cksum();
        tar.append_data(&mut header, "lib/libonnxruntime.so", std::io::empty())
            .unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        assert!(extract_runtime(&path, &root.path().join("native"), "libonnxruntime.so").is_err());
        assert!(!root.path().join("native/libonnxruntime.so").exists());
    }
}

#[cfg(test)]
mod cancellation_regressions {
    use super::*;

    #[tokio::test]
    async fn pii_cancel_interrupts_a_stalled_fetch_and_marks_download_started() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().into());
        let manager = Arc::new(PiiDownloadManager::default());
        let started = Arc::new(tokio::sync::Notify::new());
        let task_manager = manager.clone();
        let task_started = started.clone();
        let task = tokio::spawn(async move {
            task_manager
                .install_with_fetch(&paths, move |_, _| {
                    let started = task_started.clone();
                    async move {
                        started.notify_one();
                        std::future::pending::<Result<Vec<u8>, String>>().await
                    }
                })
                .await
        });
        started.notified().await;
        let was_downloading = matches!(manager.state().await, DownloadState::Downloading { .. });
        manager.cancel();
        let mut task = task;
        let result = tokio::time::timeout(std::time::Duration::from_millis(500), &mut task).await;
        if result.is_err() {
            task.abort();
        }
        assert!(
            result.is_ok(),
            "cancel must interrupt a network fetch, not wait for another chunk"
        );
        assert!(result.unwrap().unwrap().is_err());
        assert!(
            was_downloading,
            "status must expose downloading before the first byte arrives"
        );
        assert_eq!(manager.state().await, DownloadState::Idle);
    }

    #[tokio::test]
    async fn pii_failed_download_state_does_not_expose_raw_transport_details() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().into());
        let manager = PiiDownloadManager::default();
        assert!(manager
            .install_with_fetch(&paths, |_, _| async {
                Err("transport private-sensitive-token in URL".into())
            })
            .await
            .is_err());
        let DownloadState::Failed(reason) = manager.state().await else {
            panic!("must expose failed state")
        };
        assert!(
            !reason.contains("private-sensitive"),
            "status errors must not contain raw credentials/paths"
        );
    }

    #[tokio::test]
    async fn pii_invalid_mirror_is_rejected_before_any_download_or_directory_creation() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().into());
        let manager = PiiDownloadManager::default();
        let error = manager
            .start(&paths, Some("file:///private-sensitive-path"))
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::Validation {
                code: "validation.pii_model_mirror",
                ..
            }
        ));
        assert!(!paths.data_dir.join("pii-model").exists());
    }
}
