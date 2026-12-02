pub mod decoder;
pub mod download;
pub mod manifest;
pub mod runtime;

pub use download::{DownloadProgress, DownloadState, PiiDownloadManager};
pub use runtime::{PiiModelManager, PiiModelStatusView};

use std::sync::{Arc, OnceLock};

static PII_MODEL: OnceLock<Arc<PiiModelManager>> = OnceLock::new();

/// Shared process-wide manager. No OTools SDK or external runtime is involved.
pub fn pii_model_runtime() -> &'static Arc<PiiModelManager> {
    PII_MODEL.get_or_init(|| Arc::new(PiiModelManager::default()))
}
