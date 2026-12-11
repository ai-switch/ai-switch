//! Desktop UI recovery coordination and deadline-bounded window operations.
use super::{diagnostics::UiStage, policy::RecoveryPolicy};
use std::time::{Duration, Instant};
use tauri::Manager;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowSnapshot { pub width:u32,pub height:u32,pub position:Option<(i32,i32)>,pub visible:bool,pub minimized:bool,pub maximized:bool }
#[async_trait::async_trait]
pub(crate) trait UiWindowHost: Send+Sync {
 fn is_active(&self)->bool { true }
 /// True when a bounded, read-only handle check confirms the old browser is
 /// gone, so the Destroyed notification (which a detached handler cannot send)
 /// need not be awaited before rebuilding.
 fn browser_gone(&self)->bool { false }
 async fn snapshot(&self)->Result<WindowSnapshot,UiStage>;
 async fn detach(&self,generation:u32)->Result<(),UiStage>;
 async fn destroy(&self)->Result<(),UiStage>;
 async fn wait_destroyed(&self,deadline:Instant)->Result<(),UiStage>;
 async fn wait_manager_absent(&self,deadline:Instant)->Result<(),UiStage>;
 async fn build(&self,snapshot:&WindowSnapshot,generation:u32)->Result<(),UiStage>;
 async fn attach(&self,generation:u32)->Result<(),UiStage>;
 async fn restore(&self,snapshot:&WindowSnapshot)->Result<(),UiStage>;
 async fn show(&self)->Result<(),UiStage>;
}
impl Default for WindowSnapshot {
 fn default()->Self { Self{width:1024,height:640,position:None,visible:false,minimized:false,maximized:false} }
}
async fn bounded<H:UiWindowHost,T>(host:&H, deadline:Instant, stage:UiStage, operation:impl std::future::Future<Output=Result<T,UiStage>>)->Result<T,UiStage> {
 if !host.is_active() || Instant::now()>=deadline { return Err(stage); }
 let result = tokio::time::timeout_at(tokio::time::Instant::from_std(deadline),operation).await.map_err(|_|stage)??;
 if !host.is_active() { return Err(stage); }
 Ok(result)
}
pub(crate) async fn run_rebuild<H:UiWindowHost>(host:&H,generation:u32,budget:Duration)->Result<(),UiStage> {
 let deadline=Instant::now()+budget;
 let snapshot=bounded(host,deadline,UiStage::Destroy,host.snapshot()).await?;
 bounded(host,deadline,UiStage::Bind,host.detach(generation.saturating_sub(1))).await?;
 bounded(host,deadline,UiStage::Destroy,host.destroy()).await?;
 if !host.browser_gone() { bounded(host,deadline,UiStage::WaitDestroyed,host.wait_destroyed(deadline)).await?; }
 bounded(host,deadline,UiStage::WaitDestroyed,host.wait_manager_absent(deadline)).await?;
 bounded(host,deadline,UiStage::Build,host.build(&snapshot,generation)).await?;
 bounded(host,deadline,UiStage::Bind,host.attach(generation)).await?;
 bounded(host,deadline,UiStage::Restore,host.restore(&snapshot)).await?;
 if snapshot.visible && !snapshot.minimized { bounded(host,deadline,UiStage::Restore,host.show()).await?; }
 Ok(())
}
#[cfg(test)] #[path="host_tests.rs"] mod tests;
pub(crate) struct UiCoordinator {
    policy: std::sync::Mutex<RecoveryPolicy>,
    lifecycle: std::sync::Mutex<RecoveryLifecycle>,
    gate: std::sync::Mutex<DocumentGate>,
    diagnostics: std::sync::OnceLock<super::diagnostics::UiDiagnostics>,
    app: std::sync::OnceLock<tauri::AppHandle>,
    native_sink: std::sync::OnceLock<super::windows::NativeEventSink>,
    destroyed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    active: std::sync::Arc<std::sync::atomic::AtomicBool>,
    active_attempt: std::sync::atomic::AtomicU64,
    browser_confirm: std::sync::Mutex<BrowserConfirmation>,
    started: Instant,
}
impl UiCoordinator {
    pub(crate) fn install(app: &tauri::AppHandle) -> Result<(), UiStage> {
        let ui = app.state::<std::sync::Arc<Self>>();
        ui.app.set(app.clone()).map_err(|_| UiStage::Bind)?;
        let logs = app
            .try_state::<crate::app_state::AppState>()
            .map(|state| state.paths.logs_dir.clone())
            .ok_or(UiStage::Bind)?;
        let _ = ui.diagnostics.set(super::diagnostics::UiDiagnostics::start(logs, env!("CARGO_PKG_VERSION")));
        let generation = 0;
        ui.attach_initial(generation);
        let window = app.get_webview_window("main").ok_or(UiStage::Bind)?;
        let weak = std::sync::Arc::downgrade(&ui);
        let sink: super::windows::NativeEventSink = std::sync::Arc::new(move |event| {
            if let Some(ui) = weak.upgrade() { ui.on_native_event(event); }
        });
        ui.native_sink.set(sink.clone()).map_err(|_| UiStage::Bind)?;
        super::windows::attach(&window, generation, sink).map_err(|_| UiStage::Bind)?;
        let destroyed = ui.destroyed.clone();
        let active = ui.active.clone();
        window.on_window_event(move |event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if active.load(std::sync::atomic::Ordering::SeqCst) {
                    destroyed.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        Ok(())
    }
    pub(crate) fn new(generation: u32) -> Self {
        Self { policy: std::sync::Mutex::new(RecoveryPolicy::new(generation)), lifecycle: Default::default(), gate: Default::default(), diagnostics: std::sync::OnceLock::new(), app: std::sync::OnceLock::new(), native_sink: std::sync::OnceLock::new(), destroyed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), active: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)), active_attempt: std::sync::atomic::AtomicU64::new(0), browser_confirm: std::sync::Mutex::new(BrowserConfirmation::default()), started: Instant::now() }
    }
    pub(crate) fn dispatch(&self, event: super::policy::PolicyEvent) -> Vec<super::policy::Effect> {
        if !self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).active() { return Vec::new(); }
        let effects = self.policy.lock().unwrap_or_else(|e| e.into_inner()).handle(event, self.started.elapsed());
        for effect in &effects {
            if let super::policy::Effect::Execute { action, generation, .. } = effect {
                self.gate.lock().unwrap_or_else(|e| e.into_inner()).begin_action(*generation, *action);
                let attempt = self.policy.lock().unwrap_or_else(|e| e.into_inner()).attempt().unwrap_or(0);
                self.active_attempt.store(attempt, std::sync::atomic::Ordering::SeqCst);
            }
        }
        effects
    }
    pub(crate) fn request_show(&self) -> Vec<super::policy::Effect> {
        self.dispatch(super::policy::PolicyEvent::ShowRequested)
    }
    pub(crate) fn request_manual_recovery(&self) -> Vec<super::policy::Effect> {
        self.dispatch(super::policy::PolicyEvent::ManualRecover)
    }
    pub(crate) fn is_installed(&self) -> bool {
        self.app.get().is_some()
    }

    /// Applies policy effects on the caller's behalf. Desktop lifecycle hooks
    /// dispatch and then hand the resulting effects here.
    pub(crate) fn apply(&self, effects: Vec<super::policy::Effect>) {
        self.execute_effects(effects);
    }

    pub(crate) fn begin_shutdown(&self) {
        self.active.store(false, std::sync::atomic::Ordering::SeqCst);
        self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).shutdown();
        let _ = self.policy.lock().unwrap_or_else(|e| e.into_inner()).handle(super::policy::PolicyEvent::Shutdown, self.started.elapsed());
    }
    pub(crate) fn should_prevent_implicit_exit(&self, code: Option<i32>) -> bool {
        self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).should_prevent_exit(code)
    }

    /// Bounded, read-only liveness check of the captured browser PID. Used as a
    /// fast confirmation before the destroy-rebuild sequence when the native
    /// handler could not confirm termination; degrades to `Unavailable` on
    /// non-Windows or when no PID was captured. Never kills a process.
    pub(crate) fn browser_liveness(&self, generation: u32) -> super::windows::ExitVerdict {
        let confirm = self.browser_confirm.lock().unwrap_or_else(|e| e.into_inner());
        if !confirm.confirmed(generation) {
            return super::windows::ExitVerdict::Unavailable;
        }
        let pid = confirm.pid;
        let creation = confirm.creation;
        drop(confirm);
        let observed = pid.and_then(super::windows::browser_process_observation);
        super::windows::browser_exit_verdict(pid, creation, observed)
    }
    pub(crate) fn frontend_ready(&self, generation: u32, document_id: String) -> Result<(), UiStage> {
        let proof = {
            let policy = self.policy.lock().unwrap_or_else(|e| e.into_inner());
            let attempt = policy.attempt();
            let current_generation = policy.generation();
            let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            match gate.candidate(generation, current_generation, attempt, &document_id) {
                Some(proof) => proof,
                // Pre-install ready was buffered; it is revalidated when the
                // gate is installed (see drain_pending_ready).
                None if !gate.installed && gate.pending.as_deref() == Some(&document_id) => return Ok(()),
                None => return Err(UiStage::Ready),
            }
        };
        self.verify_proof(proof)
    }
    fn verify_proof(&self, proof: DocumentProof) -> Result<(), UiStage> {
        let app = self.app.get().ok_or(UiStage::Bind)?;
        let window = app.get_webview_window("main").ok_or(UiStage::Bind)?;
        super::windows::verify(&window, proof.generation, proof.navigation, proof.attempt, proof.document_id)
    }
    /// Revalidate a ready candidate that arrived before the monitor was
    /// installed. Called after gate installation for the current generation.
    fn drain_pending_ready(&self, generation: u32) {
        let document = self
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_pending_document(generation);
        let Some(document) = document else { return; };
        let policy = self.policy.lock().unwrap_or_else(|e| e.into_inner());
        let attempt = policy.attempt();
        let current_generation = policy.generation();
        drop(policy);
        let proof = self
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .candidate(generation, current_generation, attempt, &document);
        if let Some(proof) = proof {
            let _ = self.verify_proof(proof);
        }
    }
    fn accept_document_proof(&self, proof: DocumentProof, matches: bool) -> Result<(), UiStage> {
        if !self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).active() { return Err(UiStage::Ready); }
        let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut policy = self.policy.lock().unwrap_or_else(|e| e.into_inner());
        let attempt = policy.attempt();
        if !gate.accept(&proof, matches, policy.generation(), attempt) { return Err(UiStage::Ready); }
        let effects = policy.handle(super::policy::PolicyEvent::Ready {
            generation: proof.generation, document_id: proof.document_id, attempt: proof.attempt,
        }, self.started.elapsed());
        if effects.iter().any(|effect| matches!(effect, super::policy::Effect::Recovered)) {
            self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).restored();
        }
        Ok(())
    }
    pub(crate) fn record_frontend(&self, generation: u32, kind: super::diagnostics::FrontendDiagnostic) {
        if let Some(diagnostics) = self.diagnostics.get() {
            diagnostics.try_record(super::diagnostics::UiRecord {
                generation, event: super::diagnostics::UiEvent::Frontend(kind), action: None, stage: None,
                kind: None, reason: None, exit_code: None, attempt: None, result: None,
            });
        }
    }
    fn attach_initial(&self, generation: u32) { self.gate.lock().unwrap_or_else(|e| e.into_inner()).install(generation); }
    fn on_native_event(&self, event: super::windows::NativeEvent) {
        match event {
            super::windows::NativeEvent::Process(snapshot) => {
                let event = super::policy::PolicyEvent::Fault { generation: snapshot.generation, fault: snapshot.fault };
                let effects = self.dispatch(event);
                self.execute_effects(effects);
            }
            super::windows::NativeEvent::NavigationStarted { generation, navigation } => {
                self.gate.lock().unwrap_or_else(|e| e.into_inner()).navigation(generation, navigation);
            }
            super::windows::NativeEvent::MonitorAttached { generation, .. } => {
                let current = self.policy.lock().unwrap_or_else(|e| e.into_inner()).generation();
                if generation == current {
                    self.gate.lock().unwrap_or_else(|e| e.into_inner()).install(generation);
                    // Revalidate any ready that arrived before this monitor
                    // was installed (initial startup or a rebuilt generation).
                    self.drain_pending_ready(generation);
                }
            }
            super::windows::NativeEvent::DocumentVerified { generation, navigation, attempt, document_id, matches } => {
                let gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
                let proof = DocumentProof { generation, navigation, attempt, document_id };
                drop(gate);
                let _ = self.accept_document_proof(proof, matches);
            }
            super::windows::NativeEvent::MonitorFailed { .. } => {
                if let Some(diagnostics) = self.diagnostics.get() {
                    diagnostics.try_record(super::diagnostics::UiRecord {
                        generation: 0, event: super::diagnostics::UiEvent::RecoveryFailed,
                        action: None, stage: Some(UiStage::Bind), kind: None, reason: None,
                        exit_code: None, attempt: None, result: Some(super::diagnostics::UiResult::Failed),
                    });
                }
            }
            super::windows::NativeEvent::BrowserTerminated { generation, pid, creation } => {
                // Numeric-only termination confirmation (PID + creation ticks);
                // no COM data or text crosses the callback boundary. The bounded
                // Destroyed/manager wait in run_rebuild remains the degradation
                // path when no confirmation arrives (capability unavailable).
                self.browser_confirm.lock().unwrap_or_else(|e| e.into_inner()).note(generation, pid, creation);
            }
            super::windows::NativeEvent::MonitorDetached { .. } => {}
        }
    }
    fn execute_effects(&self, effects: Vec<super::policy::Effect>) {
        for effect in effects {
            match effect {
                super::policy::Effect::Show => if let Some(app) = self.app.get() { if let Some(window) = app.get_webview_window("main") { let _=window.unminimize(); let _=window.show(); let _=window.set_focus(); } },
                super::policy::Effect::Schedule { attempt, delay } => {
                    let Some(app) = self.app.get().cloned() else { continue; };
                    let weak = app.state::<std::sync::Arc<Self>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(delay).await;
                        let effects = weak.dispatch(super::policy::PolicyEvent::Due { attempt });
                        weak.execute_effects(effects);
                    });
                }
                super::policy::Effect::Execute { attempt, action, generation, timeout } => {
                    let Some(app) = self.app.get().cloned() else { continue; };
                    let weak = app.state::<std::sync::Arc<Self>>().inner().clone();
                    if action == super::policy::Action::Reload {
                        if let Some(window) = app.get_webview_window("main") { let _ = window.reload(); }
                    } else {
                        let Some(sink) = self.native_sink.get().cloned() else { continue; };
                        self.lifecycle.lock().unwrap_or_else(|e| e.into_inner()).destroying();
                        let host = TauriWindowHost {
                            app: app.clone(),
                            sink,
                            destroyed: self.destroyed.clone(),
                            active: self.active.clone(),
                            browser_gone: matches!(self.browser_liveness(generation), super::windows::ExitVerdict::Confirmed),
                        };
                        let rebuild_weak = weak.clone();
                        tauri::async_runtime::spawn(async move {
                            match run_rebuild(&host, generation, timeout).await {
                                Ok(()) => {}
                                Err(_) => {
                                    let effects = rebuild_weak.dispatch(super::policy::PolicyEvent::Failed { attempt });
                                    rebuild_weak.execute_effects(effects);
                                }
                            }
                        });
                    }
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(timeout).await;
                        let effects = weak.dispatch(super::policy::PolicyEvent::Deadline { attempt });
                        weak.execute_effects(effects);
                    });
                }
                super::policy::Effect::Cancel { .. } => {}
                super::policy::Effect::Recovered => {}
                super::policy::Effect::Stopped => self.show_stopped_notice(),
            }
        }
    }
    fn show_stopped_notice(&self) {
        if let Some(app) = self.app.get() {
            tauri_plugin_dialog::DialogExt::dialog(app).message("界面恢复失败，后台仍在运行，可从托盘重试 / Interface recovery failed. Background services are still running. Retry from the tray.").title("AI Switch").kind(tauri_plugin_dialog::MessageDialogKind::Warning).show(|_| {});
        }
    }
}

/// Runs a synchronous Tauri/COM operation on the main thread and returns its
/// result to the awaiting recovery task. `run_on_main_thread` only schedules;
/// the oneshot carries the real outcome. A dropped receiver (timeout/shutdown)
/// leaves the operation harmless.
async fn on_main_thread<F, T>(app: &tauri::AppHandle, operation: F) -> Result<T, UiStage>
where
    F: FnOnce() -> Result<T, UiStage> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let outcome = operation();
        let _ = tx.send(outcome);
    })
    .map_err(|_| UiStage::Bind)?;
    rx.await.map_err(|_| UiStage::Bind)?
}

/// Production window host: only an `AppHandle` plus the shared notification
/// flags/sink. It never touches `AppState`, the core owner, or COM interfaces
/// off the UI thread. All window operations run on the main thread; waiting is
/// bounded by the single deadline from the tested `run_rebuild` contract.
struct TauriWindowHost {
    app: tauri::AppHandle,
    sink: super::windows::NativeEventSink,
    destroyed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    active: std::sync::Arc<std::sync::atomic::AtomicBool>,
    browser_gone: bool,
}

#[async_trait::async_trait]
impl UiWindowHost for TauriWindowHost {
    fn is_active(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn browser_gone(&self) -> bool {
        self.browser_gone
    }

    async fn snapshot(&self) -> Result<WindowSnapshot, UiStage> {
        let app = self.app.clone();
        on_main_thread(&self.app, move || {
            let window = tauri::Manager::get_webview_window(&app, "main").ok_or(UiStage::Destroy)?;
            let size = window.inner_size().map_err(|_| UiStage::Destroy)?;
            let minimized = window.is_minimized().map_err(|_| UiStage::Destroy)?;
            let position = if minimized {
                None
            } else {
                let p = window.inner_position().map_err(|_| UiStage::Destroy)?;
                Some((p.x, p.y))
            };
            Ok(WindowSnapshot {
                width: size.width,
                height: size.height,
                position,
                visible: window.is_visible().map_err(|_| UiStage::Destroy)?,
                minimized,
                maximized: window.is_maximized().map_err(|_| UiStage::Destroy)?,
            })
        })
        .await
    }

    async fn detach(&self, generation: u32) -> Result<(), UiStage> {
        super::windows::detach(&self.app, generation, self.sink.clone())
    }

    async fn destroy(&self) -> Result<(), UiStage> {
        self.destroyed.store(false, std::sync::atomic::Ordering::SeqCst);
        let app = self.app.clone();
        on_main_thread(&self.app, move || {
            let window = tauri::Manager::get_webview_window(&app, "main").ok_or(UiStage::Destroy)?;
            window.destroy().map_err(|_| UiStage::Destroy)
        })
        .await
    }

    async fn wait_destroyed(&self, deadline: Instant) -> Result<(), UiStage> {
        poll_until(deadline, || self.destroyed.load(std::sync::atomic::Ordering::SeqCst)).await
    }

    async fn wait_manager_absent(&self, deadline: Instant) -> Result<(), UiStage> {
        let app = self.app.clone();
        poll_until(deadline, move || app.get_webview_window("main").is_none()).await
    }

    async fn build(&self, snapshot: &WindowSnapshot, generation: u32) -> Result<(), UiStage> {
        let app = self.app.clone();
        let snapshot = snapshot.clone();
        let destroyed = self.destroyed.clone();
        let active = self.active.clone();
        on_main_thread(&self.app, move || {
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .cloned()
                .ok_or(UiStage::Build)?;
            let script = format!("window.__AI_SWITCH_UI_GENERATION__ = {generation};");
            let mut builder = tauri::webview::WebviewWindowBuilder::from_config(&app, &config)
                .map_err(|_| UiStage::Build)?
                .initialization_script(script);
            if snapshot.maximized {
                builder = builder.maximized(true);
            } else {
                builder = builder
                    .inner_size(snapshot.width as f64, snapshot.height as f64)
                    .visible(snapshot.visible && !snapshot.minimized);
            }
            let window = builder.build().map_err(|_| UiStage::Build)?;
            window.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::Destroyed)
                    && active.load(std::sync::atomic::Ordering::SeqCst)
                {
                    destroyed.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            });
            Ok(())
        })
        .await
    }

    async fn attach(&self, generation: u32) -> Result<(), UiStage> {
        let window = tauri::Manager::get_webview_window(&self.app, "main").ok_or(UiStage::Bind)?;
        super::windows::attach(&window, generation, self.sink.clone())
    }

    async fn restore(&self, snapshot: &WindowSnapshot) -> Result<(), UiStage> {
        let app = self.app.clone();
        let snapshot = snapshot.clone();
        on_main_thread(&self.app, move || {
            let window = tauri::Manager::get_webview_window(&app, "main").ok_or(UiStage::Restore)?;
            if snapshot.maximized {
                window.maximize().map_err(|_| UiStage::Restore)?;
            } else {
                if window.is_maximized().map_err(|_| UiStage::Restore)? {
                    window.unmaximize().map_err(|_| UiStage::Restore)?;
                }
                if !snapshot.minimized {
                    if let Some((x, y)) = snapshot.position {
                        window
                            .set_position(tauri::PhysicalPosition::new(x, y))
                            .map_err(|_| UiStage::Restore)?;
                    }
                    window
                        .set_size(tauri::PhysicalSize::new(snapshot.width, snapshot.height))
                        .map_err(|_| UiStage::Restore)?;
                }
            }
            Ok(())
        })
        .await
    }

    async fn show(&self) -> Result<(), UiStage> {
        let app = self.app.clone();
        on_main_thread(&self.app, move || {
            let window = tauri::Manager::get_webview_window(&app, "main").ok_or(UiStage::Restore)?;
            window.unminimize().map_err(|_| UiStage::Restore)?;
            window.show().map_err(|_| UiStage::Restore)?;
            window.set_focus().map_err(|_| UiStage::Restore)?;
            Ok(())
        })
        .await
    }
}

async fn poll_until(deadline: Instant, condition: impl Fn() -> bool) -> Result<(), UiStage> {
    loop {
        if condition() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(UiStage::WaitDestroyed);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub(crate) fn is_local_ui_origin(value: &str, dev: bool) -> bool {
    let Ok(url) = tauri::Url::parse(value) else { return false; };
    if url.scheme() == "tauri" {
        return url.host_str() == Some("localhost") && url.port().is_none();
    }
    if url.host_str() == Some("tauri.localhost") {
        return url.username().is_empty() && matches!(url.scheme(), "http" | "https") && url.port().is_none();
    }
    if dev && matches!(url.scheme(), "http" | "https") && matches!(url.host_str(), Some("localhost") | Some("127.0.0.1")) {
        return url.port() == Some(1420);
    }
    false
}

#[derive(Default)]
struct DocumentGate {
    installed: bool,
    pending: Option<String>,
    pending_generation: Option<u32>,
    generation: u32,
    navigation: u64,
    needs_navigation: bool,
    accepted: Option<(u32, u64, String)>,
}
/// Numeric-only browser termination confirmation from the COM callback.
/// Carries no COM interface, page URL or error text across threads.
#[derive(Default)]
struct BrowserConfirmation {
    generation: Option<u32>,
    pid: Option<u32>,
    creation: Option<u64>,
}
impl BrowserConfirmation {
    fn note(&mut self, generation: u32, pid: Option<u32>, creation: Option<u64>) {
        // Never let a stale generation overwrite a newer confirmation.
        if self.generation.is_some_and(|current| current > generation) { return; }
        self.generation = Some(generation);
        self.pid = pid;
        self.creation = creation;
    }
    fn confirmed(&self, generation: u32) -> bool {
        self.generation == Some(generation)
    }
}

#[derive(Clone)]
struct DocumentProof {
    generation: u32,
    navigation: u64,
    attempt: Option<u64>,
    document_id: String,
}
impl DocumentGate {
    fn install(&mut self, generation: u32) {
        self.generation = generation;
        self.installed = true;
    }
    fn take_pending_candidate(&mut self, generation: u32, document: &str) -> Option<DocumentProof> {
        let pending = self.pending.take()?;
        if pending != document { return None; }
        self.candidate(generation, generation, None, document)
    }
    /// Returns a buffered pre-install ready document for native revalidation
    /// once the gate is installed. Discards candidates for a stale generation.
    fn take_pending_document(&mut self, generation: u32) -> Option<String> {
        // Only revalidate a candidate buffered for this exact generation.
        if self.pending_generation != Some(generation) || generation != self.generation {
            self.pending = None;
            self.pending_generation = None;
            return None;
        }
        self.pending_generation = None;
        self.pending.take()
    }
    fn navigation(&mut self, generation: u32, navigation: u64) {
        if generation != self.generation || navigation <= self.navigation { return; }
        self.navigation = navigation;
        self.needs_navigation = false;
    }
    fn begin_action(&mut self, generation: u32, action: super::policy::Action) {
        if self.generation != generation {
            self.navigation = 0;
            // A new generation means a new window whose monitor is not yet
            // attached. Ready messages for it must be buffered until
            // MonitorAttached installs the gate and revalidates them.
            self.installed = false;
        }
        self.generation = generation;
        self.needs_navigation = action == super::policy::Action::Reload;
    }
    fn candidate(&mut self, generation: u32, current: u32, attempt: Option<u64>, document: &str) -> Option<DocumentProof> {
        if generation != current || generation != self.generation || document.len() > 64
            || uuid::Uuid::parse_str(document).is_err() { return None; }
        if !self.installed {
            if self.pending.is_none() {
                self.pending = Some(document.into());
                self.pending_generation = Some(generation);
            }
            return None;
        }
        if self.needs_navigation { return None; }
        Some(DocumentProof { generation, navigation: self.navigation, attempt, document_id: document.into() })
    }
    fn accept(&mut self, proof: &DocumentProof, matches: bool, generation: u32, attempt: Option<u64>) -> bool {
        let identity = (proof.generation, proof.navigation, proof.document_id.clone());
        if !matches || !self.installed || self.needs_navigation || proof.generation != generation
            || proof.generation != self.generation || proof.navigation != self.navigation
            || proof.attempt != attempt || self.accepted.as_ref() == Some(&identity) { return false; }
        self.accepted = Some(identity);
        true
    }
}
#[derive(Default)]
struct RecoveryLifecycle { missing_for_recovery: bool, shutting_down: bool }
impl RecoveryLifecycle {
    fn destroying(&mut self) { if !self.shutting_down { self.missing_for_recovery = true; } }
    fn restored(&mut self) { self.missing_for_recovery = false; }
    fn shutdown(&mut self) { self.shutting_down = true; self.missing_for_recovery = false; }
    fn active(&self) -> bool { !self.shutting_down }
    fn should_prevent_exit(&self, code: Option<i32>) -> bool {
        code.is_none() && self.missing_for_recovery && !self.shutting_down
    }
}
