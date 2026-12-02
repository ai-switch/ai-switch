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
    canceled: Arc<AtomicBool>,
}

impl Default for PiiDownloadManager {
    fn default() -> Self {
        Self {
            state: RwLock::new(DownloadState::Idle),
            canceled: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl PiiDownloadManager {
    pub async fn state(&self) -> DownloadState {
        self.state.read().await.clone()
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
    }

    fn model_dir(paths: &AppPaths) -> PathBuf {
        paths.data_dir.join("pii-model")
    }

    pub fn artifact_path(paths: &AppPaths, artifact: &Artifact) -> PathBuf {
        Self::model_dir(paths).join(artifact.name)
    }

    pub fn installed(paths: &AppPaths) -> bool {
        all_artifacts()
            .iter()
            .all(|artifact| crate::services::pii_model::manifest::verify_file(&Self::artifact_path(paths, artifact), artifact).is_ok())
    }

    pub async fn delete(&self, paths: &AppPaths) -> Result<(), AppError> {
        self.cancel();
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
        self.canceled.store(false, Ordering::SeqCst);
        let dir = Self::model_dir(paths);
        tokio::fs::create_dir_all(&dir).await.map_err(|error| AppError::Filesystem {
            code: "filesystem.pii_model_dir",
            message: format!("Could not create PII model directory: {error}"),
            details: None,
            recoverable: true,
        })?;
        let total = all_artifacts().iter().map(|artifact| artifact.size).sum();
        for artifact in all_artifacts() {
            let destination = Self::artifact_path(paths, &artifact);
            let temporary = destination.with_extension(format!("{}.partial", artifact.name));
            let mut written = 0u64;
            let result = async {
                let mut file = tokio::fs::File::create(&temporary).await.map_err(|e| e.to_string())?;
                while written < artifact.size {
                    if self.canceled.load(Ordering::SeqCst) {
                        return Err("cancelled".to_string());
                    }
                    let chunk = fetch(&artifact, written).await?;
                    if chunk.is_empty() {
                        return Err("transport ended early".to_string());
                    }
                    use tokio::io::AsyncWriteExt;
                    file.write_all(&chunk).await.map_err(|e| e.to_string())?;
                    written += chunk.len() as u64;
                    *self.state.write().await = DownloadState::Downloading {
                        bytes: written.min(artifact.size),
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
                *self.state.write().await = DownloadState::Failed(error);
                return Err(AppError::Validation {
                    code: "validation.pii_model_download",
                    message: "PII model download was not completed; no partial file was installed".to_string(),
                    details: None,
                    recoverable: true,
                });
            }
        }
        *self.state.write().await = DownloadState::Ready;
        Ok(())
    }

    /// Production fetcher. Mirrors keep the same pinned trust anchor.
    pub async fn start(&self, paths: &AppPaths, mirror: Option<&str>) -> Result<(), AppError> {
        let client = reqwest::Client::new();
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
            async move {
                if cancel.load(Ordering::SeqCst) {
                    return Err("cancelled".to_string());
                }
                let response = client
                    .get(&url)
                    .header("Range", format!("bytes={offset}-"))
                    .send()
                    .await
                    .map_err(|error| format!("transport error: {error}"))?;
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|error| format!("transport error: {error}"))?;
                Ok(bytes.to_vec())
            }
        })
        .await
    }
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
        assert_eq!(manager.state().await, DownloadState::Failed("hash mismatch".into()));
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
        let status = manager.warm(&paths).await.expect("warm");
        assert!(!status.installed);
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
        let error = crate::services::pii_model::manifest::verify_file(&path, &artifact()).unwrap_err();
        assert!(!error.contains("sk-synthetic-secret"));
        assert!(!error.contains("user@example.test"));
        assert!(!error.contains("private body"));
    }
}
