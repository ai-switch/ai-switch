//! Lifecycle status for the optional PII model. Inference is only available
//! when the verified model and a compatible ONNX Runtime library are present;
//! otherwise the state is explicitly unavailable, never silently enabled.

use super::download::{PiiDownloadManager, DownloadState};
use super::manifest::ort_asset;
use crate::error::AppError;
use crate::paths::AppPaths;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiiModelStatusView {
    pub installed: bool,
    pub runtime_available: bool,
    pub download: DownloadState,
    pub message: String,
}

pub struct PiiModelManager {
    downloads: Arc<PiiDownloadManager>,
    warmed: RwLock<bool>,
}

impl Default for PiiModelManager {
    fn default() -> Self {
        Self {
            downloads: Arc::new(PiiDownloadManager::default()),
            warmed: RwLock::new(false),
        }
    }
}

impl PiiModelManager {
    pub fn downloads(&self) -> Arc<PiiDownloadManager> {
        self.downloads.clone()
    }

    pub fn runtime_available(paths: &AppPaths) -> bool {
        let Some(_asset) = ort_asset() else {
            return false;
        };
        // The dynamic library is unpacked beside the model. Absence reports
        // "unavailable"; it never triggers a download by itself.
        paths.data_dir.join("pii-model").join("onnxruntime").is_dir()
    }

    pub async fn status(&self, paths: &AppPaths) -> PiiModelStatusView {
        let installed = PiiDownloadManager::installed(paths);
        let runtime_available = Self::runtime_available(paths);
        let download = self.downloads.state().await;
        let message = if !installed {
            "PII 模型未安装；可在设置中显式下载".to_string()
        } else if !runtime_available {
            "模型文件已校验，但本机没有可用的 ONNX Runtime 动态库".to_string()
        } else {
            "PII 模型可用".to_string()
        };
        PiiModelStatusView {
            installed,
            runtime_available,
            download,
            message,
        }
    }

    /// Warming only marks an already verified runtime as ready. It never
    /// downloads a model and never exposes raw text in its result.
    pub async fn warm(&self, paths: &AppPaths) -> Result<PiiModelStatusView, AppError> {
        let status = self.status(paths).await;
        if status.installed && status.runtime_available {
            *self.warmed.write().await = true;
        }
        Ok(self.status(paths).await)
    }

    pub async fn is_warmed(&self) -> bool {
        *self.warmed.read().await
    }

    /// A delete races safely with warm: afterwards neither the files nor the
    /// warmed flag can report availability.
    pub async fn delete(&self, paths: &AppPaths) -> Result<(), AppError> {
        self.downloads.delete(paths).await?;
        *self.warmed.write().await = false;
        Ok(())
    }
}
