//! Optional, verified local ONNX inference. No request downloads artifacts.
use super::decoder::{decode_window, merge_windows, ModelSpan};
use super::download::{self, DownloadState, PiiDownloadManager};
use super::manifest;
use crate::{error::AppError, paths::AppPaths};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokenizers::{Tokenizer, TruncationDirection};

const WINDOW: usize = 510;
const STRIDE: usize = 128;
const IDLE_AFTER: Duration = Duration::from_secs(600);
const COOLDOWN: Duration = Duration::from_secs(60);
const MAX_TEXTS: usize = 64;
const MAX_CHARS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    Stopped,
    Loading,
    Ready,
    Degraded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiiModelStatusView {
    pub supported: bool,
    pub file_state: ModelFileState,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub model_size: u64,
    pub ort_size: u64,
    pub device: String,
    pub last_error: Option<String>,
    pub installed: bool,
    pub runtime_available: bool,
    pub download: DownloadState,
    pub message: String,
    pub runtime_state: RuntimeState,
    pub load_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFileState {
    Missing,
    Partial,
    Ready,
}

struct Loaded {
    session: ort::session::Session,
    tokenizer: Tokenizer,
    labels: Vec<String>,
    load_ms: u64,
}

impl Loaded {
    fn load(directory: &Path, library: &Path, cache: &Path) -> Result<Self, String> {
        let started = Instant::now();
        // The caller verifies/extracts the pinned runtime before reaching here.
        initialize_native_runtime(library, cache)?;
        let session = ort::session::Session::builder()
            .map_err(|_| "无法创建模型会话")?
            .with_intra_threads(1)
            .map_err(|_| "无法配置模型会话")?
            .commit_from_file(directory.join("model_int8.onnx"))
            .map_err(|_| "本地模型加载失败")?;
        let mut tokenizer = Tokenizer::from_file(directory.join("tokenizer.json"))
            .map_err(|_| "本地分词器加载失败")?;
        tokenizer
            .with_truncation(None)
            .map_err(|_| "本地分词器配置失败")?;
        tokenizer.with_padding(None);
        let value: serde_json::Value = serde_json::from_reader(
            std::fs::File::open(directory.join("labels.json")).map_err(|_| "模型标签不可读")?,
        )
        .map_err(|_| "模型标签格式无效")?;
        let object = value
            .get("id2label")
            .and_then(serde_json::Value::as_object)
            .ok_or("模型缺少 id2label")?;
        if object.is_empty() || object.len() > 256 {
            return Err("模型标签数量无效".into());
        }
        let labels: Vec<String> = (0..object.len())
            .map(|id| {
                object
                    .get(&id.to_string())
                    .and_then(serde_json::Value::as_str)
                    .filter(|label| {
                        !label.is_empty()
                            && label.len() <= 64
                            && !label.chars().any(char::is_control)
                    })
                    .map(str::to_string)
                    .ok_or("模型标签索引无效")
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            session,
            tokenizer,
            labels,
            load_ms: started.elapsed().as_millis() as u64,
        })
    }

    fn detect(&mut self, text: &str, threshold: f32) -> Result<Vec<ModelSpan>, String> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        // `encode` is byte-based. `encode_char_offsets` is a DIFFERENT API;
        // applying char->byte conversion here would corrupt CJK/emoji spans.
        let mut encoded = self
            .tokenizer
            .encode(text, false)
            .map_err(|_| "本地分词失败")?;
        if encoded.len() > 32768 {
            return Err("文本超过本地模型检测上限".into());
        }
        encoded.truncate(WINDOW, WINDOW - STRIDE, TruncationDirection::Right);
        let overflowing = encoded.take_overflowing();
        let mut spans = Vec::new();
        for window in std::iter::once(encoded).chain(overflowing) {
            let window = self
                .tokenizer
                .post_process(window, None, true)
                .map_err(|_| "分词窗口构建失败")?;
            let n = window.len();
            if n == 0 {
                continue;
            }
            let shape = [1usize, n];
            let ids: Vec<i64> = window.get_ids().iter().map(|id| *id as i64).collect();
            let attention: Vec<i64> = window
                .get_attention_mask()
                .iter()
                .map(|value| *value as i64)
                .collect();
            let types: Vec<i64> = window
                .get_type_ids()
                .iter()
                .map(|value| *value as i64)
                .collect();
            let outputs = self.session.run(ort::inputs! {
                "input_ids" => ort::value::Tensor::from_array((shape, ids)).map_err(|_| "模型输入构建失败")?,
                "attention_mask" => ort::value::Tensor::from_array((shape, attention)).map_err(|_| "模型输入构建失败")?,
                "token_type_ids" => ort::value::Tensor::from_array((shape, types)).map_err(|_| "模型输入构建失败")?,
            }).map_err(|_| "本地模型推理失败")?;
            let output = outputs.get("logits").ok_or("模型缺少 logits 输出")?;
            let (shape, logits) = output
                .try_extract_tensor::<f32>()
                .map_err(|_| "模型输出类型无效")?;
            if shape.as_ref() != [1, n as i64, self.labels.len() as i64] {
                return Err("模型输出维度无效".into());
            }
            spans.extend(decode_window(
                logits,
                n,
                window.get_offsets(),
                &self.labels,
                threshold,
            ));
        }
        Ok(merge_windows(spans)
            .into_iter()
            .filter(|span| text.get(span.start..span.end).is_some())
            .collect())
    }
}

/// ort pins its first dynamic library for the entire process. Preflight BEFORE
/// touching that global so a bad library cannot panic or poison future retries.
/// Use an immutable code-only cache outside pii-model: on Windows the DLL stays
/// mapped, but model deletion must still remove every model/tokenizer artifact.
fn initialize_native_runtime(library: &Path, cache: &Path) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::sync::OnceLock;
    static INITIALIZE: Mutex<()> = Mutex::new(());
    static READY: OnceLock<()> = OnceLock::new();
    let _lock = INITIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    if READY.get().is_some() {
        return Ok(());
    }
    let metadata = std::fs::symlink_metadata(library).map_err(|_| "本地运行库不可读")?;
    if !metadata.is_file() || metadata.len() > 512 * 1024 * 1024 {
        return Err("本地运行库文件无效".into());
    }
    let bytes = std::fs::read(library).map_err(|_| "本地运行库不可读")?;
    let cache = std::path::absolute(cache).map_err(|_| "本地运行库缓存不可用")?;
    std::fs::create_dir_all(&cache).map_err(|_| "本地运行库缓存不可用")?;
    let path = cache.join(format!(
        "{:x}-{}",
        Sha256::digest(&bytes),
        super::manifest::ort_library_file_name()
    ));
    if !std::fs::read(&path).is_ok_and(|existing| existing == bytes) {
        let mut staged =
            tempfile::NamedTempFile::new_in(&cache).map_err(|_| "本地运行库暂存失败")?;
        staged.write_all(&bytes).map_err(|_| "本地运行库暂存失败")?;
        staged.persist(&path).map_err(|_| "本地运行库暂存失败")?;
    }
    // SAFETY: production callers supply only bytes extracted from the pinned,
    // verified archive. Test-only callers explicitly provide the official DLL.
    let native = unsafe { libloading::Library::new(&path) }.map_err(|_| "本地运行库加载失败")?;
    unsafe {
        let getter: libloading::Symbol<unsafe extern "C" fn() -> *const ort::sys::OrtApiBase> =
            native
                .get(b"OrtGetApiBase")
                .map_err(|_| "本地运行库缺少兼容接口")?;
        let base = getter();
        if base.is_null() {
            return Err("本地运行库接口无效".into());
        }
        let version = ((*base).GetVersionString)();
        if version.is_null()
            || !std::ffi::CStr::from_ptr(version)
                .to_bytes()
                .starts_with(b"1.22.")
            || ((*base).GetApi)(ort::sys::ORT_API_VERSION).is_null()
        {
            return Err("本地运行库版本不兼容".into());
        }
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ort::init_from(path.to_string_lossy()).commit()
    }))
    .map_err(|_| "本地运行库初始化失败")?
    .map_err(|_| "本地运行库初始化失败")?;
    let _ = READY.set(());
    Ok(())
}

struct RuntimeInner {
    paths: Option<AppPaths>,
    loaded: Option<Loaded>,
    enabled: bool,
    threshold: f32,
    last_used: Instant,
    failures: u32,
    cooldown_until: Option<Instant>,
    last_error: Option<String>,
    verified_at: Option<Instant>,
    verified_bytes: u64,
    deleting: bool,
}

#[derive(Clone)]
pub struct PiiModelManager {
    downloads: Arc<PiiDownloadManager>,
    inner: Arc<Mutex<RuntimeInner>>,
    lifecycle: Arc<tokio::sync::Mutex<()>>,
    watchdog: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    retired_watchdogs: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    watchdog_join: Arc<tokio::sync::Mutex<()>>,
}

impl std::fmt::Debug for PiiModelManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PiiModelManager { local: true }")
    }
}

impl Default for PiiModelManager {
    fn default() -> Self {
        Self {
            downloads: Arc::new(PiiDownloadManager::default()),
            lifecycle: Arc::default(),
            watchdog: Arc::default(),
            retired_watchdogs: Arc::default(),
            watchdog_join: Arc::default(),
            inner: Arc::new(Mutex::new(RuntimeInner {
                paths: None,
                loaded: None,
                enabled: false,
                threshold: 0.8,
                last_used: Instant::now(),
                failures: 0,
                cooldown_until: None,
                last_error: None,
                verified_at: None,
                verified_bytes: 0,
                deleting: false,
            })),
        }
    }
}

impl PiiModelManager {
    pub fn downloads(&self) -> Arc<PiiDownloadManager> {
        self.downloads.clone()
    }
    pub async fn start_download(
        &self,
        paths: &AppPaths,
        mirror: Option<&str>,
    ) -> Result<(), AppError> {
        {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.deleting {
                return Err(unavailable("模型正在删除".into()));
            }
        }
        let result = self.downloads.start(paths, mirror).await;
        // Do not hide a successful explicit install behind the verification TTL.
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.verified_at = None;
        if result.is_ok() {
            inner.last_error = None;
            inner.cooldown_until = None;
            inner.failures = 0;
        }
        result
    }
    pub fn configure(&self, paths: AppPaths) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner
            .paths
            .as_ref()
            .is_none_or(|previous| previous.data_dir != paths.data_dir)
        {
            inner.loaded = None;
            inner.verified_at = None;
            inner.verified_bytes = 0;
        }
        inner.paths = Some(paths);
    }
    pub fn set_enabled(&self, enabled: bool, threshold_percent: u32) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.enabled = enabled;
        inner.threshold = threshold_percent.clamp(50, 99) as f32 / 100.0;
        if !enabled {
            inner.loaded = None;
            inner.failures = 0;
            inner.cooldown_until = None;
            inner.last_error = None;
        }
        drop(inner);
        if !enabled {
            self.retire_watchdog();
        }
    }

    fn retire_watchdog(&self) {
        let mut current = self.watchdog.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = current.take() {
            handle.abort();
            self.retired_watchdogs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(handle);
        }
    }

    pub fn shutdown(&self) {
        self.retire_watchdog();
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).loaded = None;
    }

    pub async fn shutdown_and_wait(&self) -> Result<(), String> {
        use std::future::Future;
        use std::task::Poll;
        let _join = self.watchdog_join.lock().await;
        self.shutdown();
        let mut errors = Vec::new();
        loop {
            // Poll by reference under a short synchronous lock. The handle
            // remains owned here when the waiting caller is cancelled.
            let next = std::future::poll_fn(|cx| {
                let mut pending = self
                    .retired_watchdogs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let Some(handle) = pending.last_mut() else {
                    return Poll::Ready(None);
                };
                match std::pin::Pin::new(handle).poll(cx) {
                    Poll::Pending => Poll::Pending,
                    Poll::Ready(result) => {
                        pending.pop();
                        Poll::Ready(Some(result))
                    }
                }
            })
            .await;
            match next {
                Some(Err(error)) if !error.is_cancelled() => errors.push(error.to_string()),
                Some(_) => {}
                None => break,
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "PII watchdog shutdown failed: {}",
                errors.join("; ")
            ))
        }
    }

    fn start_watchdog(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut handle = self.watchdog.lock().unwrap_or_else(|e| e.into_inner());
        if handle.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        if let Some(old) = handle.take() {
            self.retired_watchdogs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(old);
        }
        let weak = Arc::downgrade(&self.inner);
        *handle = Some(runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                let mut inner = inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.loaded.is_none() {
                    break;
                }
                if inner.last_used.elapsed() >= IDLE_AFTER {
                    inner.loaded = None;
                    break;
                }
            }
        }));
    }
    fn fail(inner: &mut RuntimeInner, error: String) -> String {
        inner.loaded = None;
        inner.last_error = Some(error.clone());
        inner.failures += 1;
        if inner.failures >= 3 {
            inner.cooldown_until = Some(Instant::now() + COOLDOWN);
            inner.failures = 0;
        }
        error
    }
    fn installed(inner: &mut RuntimeInner) -> bool {
        if inner
            .verified_at
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
        {
            inner.verified_bytes = inner.paths.as_ref().map_or(0, |paths| {
                manifest::all_artifacts()
                    .iter()
                    .filter_map(|artifact| {
                        let path = PiiDownloadManager::artifact_path(paths, artifact);
                        manifest::verify_file(&path, artifact).ok()
                    })
                    .sum()
            });
            inner.verified_at = Some(Instant::now());
        }
        manifest::ort_asset().is_some()
            && inner.verified_bytes == manifest::all_artifacts().iter().map(|a| a.size).sum::<u64>()
    }
    fn ensure_ready(inner: &mut RuntimeInner) -> Result<(), String> {
        if inner.deleting {
            return Err("模型正在删除".into());
        }
        if inner.cooldown_until.is_some_and(|at| Instant::now() < at) {
            return Err("本地模型连续失败，暂时冷却中".into());
        }
        if inner.loaded.is_some() {
            return Ok(());
        }
        if !Self::installed(inner) {
            return Err(Self::fail(inner, "本地模型文件缺失或未通过校验".into()));
        }
        let paths = inner.paths.as_ref().ok_or("模型尚未初始化")?;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            download::prepare_runtime(paths).and_then(|library| {
                Loaded::load(
                    &paths.data_dir.join("pii-model"),
                    &library,
                    &paths.data_dir.join("pii-runtime"),
                )
            })
        }))
        .unwrap_or_else(|_| Err("本地模型加载异常".into()));
        match result {
            Ok(loaded) => {
                inner.loaded = Some(loaded);
                inner.failures = 0;
                inner.cooldown_until = None;
                inner.last_error = None;
                Ok(())
            }
            Err(error) => Err(Self::fail(inner, error)),
        }
    }
    pub fn runtime_available(paths: &AppPaths) -> bool {
        PiiDownloadManager::installed(paths) && download::runtime_library_path(paths).is_file()
    }
    pub async fn status(&self, paths: &AppPaths) -> PiiModelStatusView {
        self.configure(paths.clone());
        let download = self.downloads.state().await;
        let manager = self.clone();
        let (installed, runtime_available, runtime_state, load_ms, message, downloaded_bytes) =
            tokio::task::spawn_blocking(move || {
                let mut inner = manager.inner.lock().unwrap_or_else(|e| e.into_inner());
                let installed = Self::installed(&mut inner);
                let available = installed
                    && inner
                        .paths
                        .as_ref()
                        .is_some_and(|paths| download::runtime_library_path(paths).is_file());
                let state = if inner.loaded.is_some() {
                    RuntimeState::Ready
                } else if inner.last_error.is_some() {
                    RuntimeState::Degraded
                } else {
                    RuntimeState::Stopped
                };
                let load_ms = inner.loaded.as_ref().map_or(0, |model| model.load_ms);
                let message = if state == RuntimeState::Ready {
                    "PII 模型已加载（CPU）".into()
                } else if let Some(error) = &inner.last_error {
                    error.clone()
                } else if !installed {
                    "PII 模型未安装；可在设置中显式下载".into()
                } else if !available {
                    "模型文件已校验；请预热以安装并加载运行库".into()
                } else {
                    "PII 模型文件可用；尚未加载".into()
                };
                (installed, available, state, load_ms, message, inner.verified_bytes)
            })
            .await
            .unwrap_or((
                false,
                false,
                RuntimeState::Degraded,
                0,
                "模型状态读取失败".into(),
                0,
            ));
        let ort = manifest::ort_asset();
        let model_size: u64 = manifest::MODEL_FILES.iter().map(|a| a.size).sum();
        let ort_size = ort.map_or(0, |a| a.size);
        PiiModelStatusView {
            supported: ort.is_some(),
            file_state: if installed {
                ModelFileState::Ready
            } else if downloaded_bytes > 0 {
                ModelFileState::Partial
            } else {
                ModelFileState::Missing
            },
            downloaded_bytes,
            total_bytes: model_size + ort_size,
            model_size,
            ort_size,
            device: if runtime_state == RuntimeState::Ready { "CPU".into() } else { String::new() },
            last_error: (runtime_state == RuntimeState::Degraded).then(|| message.clone()),
            installed,
            runtime_available,
            download,
            runtime_state,
            load_ms,
            message,
        }
    }
    pub async fn warm(&self, paths: &AppPaths) -> Result<PiiModelStatusView, AppError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.configure(paths.clone());
        let manager = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut inner = manager.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.verified_at = None;
            Self::ensure_ready(&mut inner)?;
            inner.last_used = Instant::now();
            Ok::<_, String>(())
        })
        .await
        .map_err(|_| unavailable("本地模型加载任务失败".into()))?
        .map_err(unavailable)?;
        self.start_watchdog();
        Ok(self.status(paths).await)
    }
    pub async fn is_warmed(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .is_some()
    }
    pub fn detect_all(&self, texts: &[&str]) -> Result<Vec<Vec<ModelSpan>>, String> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.enabled {
            return Ok(vec![Vec::new(); texts.len()]);
        }
        if texts.len() > MAX_TEXTS
            || texts.iter().map(|text| text.chars().count()).sum::<usize>() > MAX_CHARS
        {
            return Err("请求超过本地模型检测上限".into());
        }
        Self::ensure_ready(&mut inner)?;
        let threshold = inner.threshold;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            texts
                .iter()
                .map(|text| inner.loaded.as_mut().unwrap().detect(text, threshold))
                .collect::<Result<Vec<_>, _>>()
        }))
        .unwrap_or_else(|_| Err("本地模型推理异常".into()));
        inner.last_used = Instant::now();
        let result = result.map_err(|error| {
            if error == "文本超过本地模型检测上限" {
                error
            } else {
                Self::fail(&mut inner, error)
            }
        });
        let has_loaded = inner.loaded.is_some();
        drop(inner);
        if has_loaded {
            self.start_watchdog();
        }
        result
    }
    pub async fn delete(&self, paths: &AppPaths) -> Result<(), AppError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.downloads.cancel();
        let manager = self.clone();
        tokio::task::spawn_blocking(move || {
            {
                let mut inner = manager.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.deleting = true;
                inner.loaded = None;
            }
            manager.shutdown();
        })
        .await
        .map_err(|_| unavailable("模型删除任务失败".into()))?;
        let result = self.downloads.delete(paths).await;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.deleting = false;
        inner.verified_at = None;
        inner.verified_bytes = 0;
        inner.last_error = None;
        result
    }
}

fn unavailable(message: String) -> AppError {
    AppError::Validation {
        code: "validation.pii_model_unavailable",
        message,
        details: None,
        recoverable: true,
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    #[tokio::test]
    async fn pii_status_reports_platform_and_only_verified_bytes_without_loading() {
        use crate::services::pii_model::manifest;
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().to_path_buf());
        let artifact = &manifest::MODEL_FILES[0];
        let file = PiiDownloadManager::artifact_path(&paths, artifact);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"not a verified model").unwrap();
        let manager = PiiModelManager::default();
        let status = serde_json::to_value(manager.status(&paths).await).unwrap();
        assert_eq!(status["supported"], manifest::ort_asset().is_some());
        assert_eq!(status["file_state"], "missing");
        assert_eq!(status["runtime_state"], "stopped");
        assert_eq!(status["downloaded_bytes"], 0);
        assert_eq!(status["total_bytes"], manifest::all_artifacts().iter().map(|a| a.size).sum::<u64>());
        assert!(status["model_size"].as_u64().unwrap() > 0);
        assert!(status["last_error"].is_null());
        assert!(!manager.is_warmed().await);
    }

    #[tokio::test]
    async fn empty_runtime_directory_is_not_a_runtime_and_warm_must_fail() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().to_path_buf());
        std::fs::create_dir_all(paths.data_dir.join("pii-model/onnxruntime")).unwrap();
        assert!(
            !PiiModelManager::runtime_available(&paths),
            "a directory is not a verified native library"
        );
        let manager = PiiModelManager::default();
        assert!(
            manager.warm(&paths).await.is_err(),
            "warm must actually load a session or return an error"
        );
        assert!(!manager.is_warmed().await);
    }

    #[tokio::test]
    async fn warming_without_any_model_returns_an_unavailable_error() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().to_path_buf());
        let manager = PiiModelManager::default();
        assert!(manager.warm(&paths).await.is_err());
        assert!(
            !paths.data_dir.join("pii-model").exists(),
            "warm never downloads or creates model files"
        );
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    pub(crate) fn manager() -> Arc<PiiModelManager> {
        // Only an explicitly supplied development runtime is used; never fetch.
        let library = std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY")
            .map(std::path::PathBuf::from)
            .expect("set AI_SWITCH_TEST_ORT_LIBRARY to an official ONNX Runtime 1.22 CPU library");
        let directory =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/pii_model/fixtures");
        let loaded = Loaded::load(
            &directory,
            &library,
            &library.parent().unwrap().join("process-cache"),
        )
        .expect("tiny real ONNX fixture must load");
        let manager = Arc::new(PiiModelManager::default());
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.loaded = Some(loaded);
            inner.enabled = true;
        }
        manager
    }
}

#[cfg(test)]
mod inference_tests {
    use super::*;
    #[test]
    fn tokenizer_native_offsets_are_bytes_even_after_cjk_and_emoji() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/services/pii_model/fixtures/tokenizer.json");
        let tokenizer = Tokenizer::from_file(path).unwrap();
        let encoded = tokenizer.encode("hello 😀 张三 world", false).unwrap();
        assert_eq!(
            encoded.get_offsets(),
            &[(0, 5), (6, 10), (11, 17), (18, 23)]
        );
    }
    #[tokio::test]
    async fn pii_disabled_never_loads_and_failures_have_bounded_cooldown_without_text() {
        let manager = PiiModelManager::default();
        let text = "hello 张三 private-sensitive-body";
        assert!(manager.detect_all(&[text]).unwrap()[0].is_empty());
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().into());
        manager.configure(paths.clone());
        manager.set_enabled(true, 80);
        for _ in 0..3 {
            assert!(!manager
                .detect_all(&[text])
                .unwrap_err()
                .contains("private-sensitive"));
        }
        assert!(manager.detect_all(&[text]).unwrap_err().contains("冷却"));
        assert_eq!(
            manager.status(&paths).await.runtime_state,
            RuntimeState::Degraded
        );
        manager.set_enabled(false, 80);
        assert!(!manager.is_warmed().await);
        assert_eq!(
            manager.status(&paths).await.runtime_state,
            RuntimeState::Stopped
        );
    }
    #[test]
    #[ignore = "requires explicitly supplied real ONNX Runtime; run separately with AI_SWITCH_TEST_ORT_LIBRARY"]
    fn pii_real_fixture_runs_onnx_and_merges_cjk_spans_across_windows() {
        let manager = test_support::manager();
        let spans = manager.detect_all(&["hello 😀 张三 world"]).unwrap();
        assert_eq!(
            (
                spans[0][0].start,
                spans[0][0].end,
                spans[0][0].label.as_str()
            ),
            (11, 17, "NAME")
        );
        let text = format!("{}张三 world", "hello ".repeat(520));
        let spans = manager.detect_all(&[&text]).unwrap();
        assert_eq!(spans[0].len(), 1);
        assert_eq!(&text[spans[0][0].start..spans[0][0].end], "张三");
        assert_eq!(
            manager.detect_all(&["张三"]).unwrap()[0].len(),
            1,
            "short PII must not be silently skipped"
        );
        manager.shutdown();
        assert!(manager.inner.lock().unwrap().loaded.is_none());
    }
}

#[cfg(test)]
mod native_loader_regressions {
    use super::*;

    #[test]
    fn pii_native_loader_failure_is_a_redacted_result_and_can_retry() {
        const CHILD: &str = "AI_SWITCH_PII_BAD_LOADER_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "services::pii_model::runtime::native_loader_regressions::pii_native_loader_failure_is_a_redacted_result_and_can_retry", "--nocapture"])
                .env(CHILD, "1").output().unwrap();
            assert!(
                output.status.success(),
                "native loader child failed: {}",
                String::from_utf8_lossy(&output.stdout)
            );
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let directory =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/pii_model/fixtures");
        let library = temp.path().join("private-sensitive-path.dll");
        std::fs::write(&library, b"not a native library").unwrap();
        let result = std::panic::catch_unwind(|| {
            Loaded::load(&directory, &library, &temp.path().join("native-cache"))
        });
        assert!(
            result.is_ok(),
            "native loading failures must return an error, not unwind"
        );
        let error = result.unwrap().err().expect("invalid DLL must not load");
        assert!(
            !error.contains("private-sensitive"),
            "loader diagnostics must be redacted"
        );
        // A rejected first attempt must not poison ort's global first-library path.
        if std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY").is_some() {
            let manager = test_support::manager();
            assert_eq!(
                manager.detect_all(&["hello 张三 world"]).unwrap()[0].len(),
                1
            );
        }
    }

    #[tokio::test]
    #[ignore = "requires explicitly supplied real ONNX Runtime; run separately with AI_SWITCH_TEST_ORT_LIBRARY"]
    async fn pii_real_fixture_can_delete_and_reload_a_model_after_native_load() {
        const CHILD: &str = "AI_SWITCH_PII_DELETE_LOADER_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "services::pii_model::runtime::native_loader_regressions::pii_real_fixture_can_delete_and_reload_a_model_after_native_load", "--nocapture"])
                .env(CHILD, "1").output().unwrap();
            assert!(
                output.status.success(),
                "delete/reload child failed: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_data_dir(temp.path().into());
        let directory = paths.data_dir.join("pii-model");
        let library = download::runtime_library_path(&paths);
        std::fs::create_dir_all(library.parent().unwrap()).unwrap();
        std::fs::copy(
            std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY").unwrap(),
            &library,
        )
        .unwrap();
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/pii_model/fixtures");
        for name in ["model_int8.onnx", "tokenizer.json", "labels.json"] {
            std::fs::copy(fixtures.join(name), directory.join(name)).unwrap();
        }
        let loaded = Loaded::load(
            &directory,
            &library,
            &Path::new(&std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY").unwrap())
                .parent()
                .unwrap()
                .join("process-cache"),
        )
        .unwrap();
        let manager = PiiModelManager::default();
        manager.configure(paths.clone());
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.enabled = true;
            inner.loaded = Some(loaded);
        }
        assert_eq!(
            manager.detect_all(&["hello 张三 world"]).unwrap()[0].len(),
            1
        );
        manager
            .delete(&paths)
            .await
            .expect("deleting a model must not fail on a loaded Windows DLL");
        assert!(!directory.exists());
        assert!(!manager.is_warmed().await);
        assert!(!manager.status(&paths).await.installed);
        assert!(manager.detect_all(&["hello 张三 world"]).is_err());
        let reloaded = Loaded::load(
            &fixtures,
            &Path::new(&std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY").unwrap()),
            &Path::new(&std::env::var_os("AI_SWITCH_TEST_ORT_LIBRARY").unwrap())
                .parent()
                .unwrap()
                .join("process-cache"),
        )
        .unwrap();
        manager.inner.lock().unwrap().loaded = Some(reloaded);
        assert_eq!(
            manager.detect_all(&["hello 张三 world"]).unwrap()[0].len(),
            1
        );
    }
}

#[cfg(test)]
mod lifecycle_regressions {
    use super::*;
    #[test]
    fn pii_request_limits_do_not_count_as_model_failures_or_trigger_cooldown() {
        let manager = PiiModelManager::default();
        manager.set_enabled(true, 80);
        for _ in 0..4 {
            let error = manager
                .detect_all(&vec!["private-sensitive-body"; MAX_TEXTS + 1])
                .unwrap_err();
            assert!(!error.contains("private-sensitive"));
            let inner = manager.inner.lock().unwrap();
            assert_eq!(
                inner.failures, 0,
                "oversized user requests do not mean the model is broken"
            );
            assert!(inner.cooldown_until.is_none());
        }
        let text = "中".repeat(MAX_CHARS + 1);
        assert!(manager.detect_all(&[&text]).is_err());
        assert_eq!(manager.inner.lock().unwrap().failures, 0);
    }

    #[tokio::test]
    #[ignore = "requires explicitly supplied real ONNX Runtime; run separately with AI_SWITCH_TEST_ORT_LIBRARY"]
    async fn pii_real_fixture_idle_watchdog_releases_session_and_disable_keeps_it_unloaded() {
        let manager = test_support::manager();
        manager.inner.lock().unwrap().last_used =
            Instant::now() - IDLE_AFTER - Duration::from_secs(1);
        manager.start_watchdog();
        tokio::time::timeout(Duration::from_secs(35), async {
            while manager.is_warmed().await {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("idle watchdog must actually release the session");
        manager.set_enabled(false, 90);
        assert!(manager.detect_all(&["hello 张三 world"]).unwrap()[0].is_empty());
        assert!(!manager.is_warmed().await);
        assert!(manager.watchdog.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn cancelled_shutdown_retains_watchdog_for_the_next_caller() {
        use std::future::Future;
        use std::task::Poll;
        let manager = PiiModelManager::default();
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let handle = tokio::task::spawn_blocking(move || {
            let _ = entered.send(());
            let _ = blocked.recv();
        });
        *manager.watchdog.lock().unwrap() = Some(handle);
        started.await.unwrap();
        let mut first = Box::pin(manager.shutdown_and_wait());
        std::future::poll_fn(|cx| {
            assert!(first.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(first);
        // A second wait must still be pending until the actual task ends.
        let mut retry = Box::pin(manager.shutdown_and_wait());
        let retained = std::future::poll_fn(|cx| {
            Poll::Ready(match retry.as_mut().poll(cx) {
                Poll::Pending => true,
                Poll::Ready(result) => {
                    result.unwrap();
                    false
                }
            })
        })
        .await;
        release.send(()).unwrap();
        if retained {
            retry.await.unwrap();
        }
        assert!(retained, "cancelled shutdown detached its pending watchdog");
    }

    #[tokio::test]
    async fn disabled_watchdog_can_restart_without_losing_the_retired_task() {
        let manager = PiiModelManager::default();
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let handle = tokio::task::spawn_blocking(move || {
            let _ = entered.send(());
            let _ = blocked.recv();
        });
        let old_id = handle.id();
        *manager.watchdog.lock().unwrap() = Some(handle);
        started.await.unwrap();
        manager.set_enabled(false, 80);
        manager.set_enabled(true, 80);
        manager.start_watchdog();
        let restarted = manager.watchdog.lock().unwrap().as_ref().unwrap().id() != old_id;
        use std::future::Future;
        use std::task::Poll;
        let mut wait = Box::pin(manager.shutdown_and_wait());
        let retained = std::future::poll_fn(|cx| {
            Poll::Ready(match wait.as_mut().poll(cx) {
                Poll::Pending => true,
                Poll::Ready(result) => {
                    result.unwrap();
                    false
                }
            })
        })
        .await;
        release.send(()).unwrap();
        if retained {
            wait.await.unwrap();
        }
        assert!(
            retained,
            "disabled watchdog was detached instead of retained for joining"
        );
        assert!(
            restarted,
            "an aborted old watchdog must not block a new watchdog"
        );
    }

    #[tokio::test]
    async fn shutdown_and_wait_aborts_and_joins_watchdog() {
        let manager = PiiModelManager::default();
        manager.start_watchdog();
        assert!(manager.watchdog.lock().unwrap().is_some());
        manager.shutdown_and_wait().await.unwrap();
        assert!(manager.watchdog.lock().unwrap().is_none());
        assert!(!manager.is_warmed().await);
        manager.shutdown_and_wait().await.unwrap();
    }
}
