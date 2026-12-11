//! Native WebView2 monitoring. COM interfaces and event handlers stay on the UI thread.
use super::{diagnostics::UiStage, policy::Fault};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::{Rc, Weak}, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NativeSnapshot {
    pub generation: u32,
    pub fault: Fault,
    pub kind: Option<i32>,
    pub reason: Option<i32>,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug)]
pub(crate) enum NativeEvent {
    Process(NativeSnapshot),
    MonitorAttached { generation: u32, browser_monitor: bool, browser_pid: Option<u32> },
    MonitorDetached { generation: u32 },
    MonitorFailed { generation: u32, stage: UiStage },
    NavigationStarted { generation: u32, navigation: u64 },
    BrowserTerminated { generation: u32, pid: Option<u32>, creation: Option<u64> },
    DocumentVerified { generation: u32, navigation: u64, attempt: Option<u64>, document_id: String, matches: bool },
}
pub(crate) type NativeEventSink = Arc<dyn Fn(NativeEvent) + Send + Sync>;

/// Verdict of a bounded browser-process liveness check. Pure so the decision
/// logic is testable without touching a real process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExitVerdict {
    /// No captured PID — the capability is unavailable, degrade to bounded destroy wait.
    Unavailable,
    /// Process handle cannot be opened (gone) or PID was recycled: original browser exited.
    Confirmed,
    /// A live process with the captured PID and matching creation time still exists.
    StillAlive,
}

/// Decides whether the captured browser process is gone from a numeric observation.
/// `captured_creation`/`observed` use OS creation timestamps (FILETIME ticks). A
/// different creation time for the same PID means the PID was recycled, so the
/// original browser is gone. This never inspects command lines or error text.
pub(crate) fn browser_exit_verdict(
    captured_pid: Option<u32>,
    captured_creation: Option<u64>,
    observed: Option<(u32, u64)>,
) -> ExitVerdict {
    let Some(pid) = captured_pid else { return ExitVerdict::Unavailable; };
    let Some((observed_pid, observed_creation)) = observed else {
        // Handle could not be opened: process no longer exists.
        return ExitVerdict::Confirmed;
    };
    if observed_pid != pid || captured_creation.is_some_and(|c| c != observed_creation) {
        // PID mismatch or recycled identity: original process is gone.
        return ExitVerdict::Confirmed;
    }
    ExitVerdict::StillAlive
}

fn classify_process_kind(kind: Option<i32>) -> Fault {
    match kind {
        Some(0) => Fault::BrowserExited,
        Some(1) => Fault::RendererExited,
        Some(2) => Fault::RendererUnresponsive,
        Some(3..=8) => Fault::AuxiliaryExited,
        _ => Fault::Unknown,
    }
}
fn process_snapshot(generation: u32, kind: Option<i32>, reason: Option<i32>, exit_code: Option<i32>) -> NativeSnapshot {
    NativeSnapshot { generation, fault: classify_process_kind(kind), kind, reason, exit_code }
}
fn browser_snapshot(generation: u32, kind: Option<i32>) -> Option<NativeSnapshot> {
    match kind {
        Some(0) => None,
        Some(1) => Some(NativeSnapshot { generation, fault: Fault::BrowserExited, kind: Some(0), reason: kind, exit_code: None }),
        _ => Some(NativeSnapshot { generation, fault: Fault::Unknown, kind: Some(0), reason: kind, exit_code: None }),
    }
}

struct CallbackGate {
    active: Cell<bool>,
    generation: u32,
    navigation: Cell<u64>,
    critical: Cell<Option<Fault>>,
    sink: NativeEventSink,
}
impl CallbackGate {
    fn new(generation: u32, sink: NativeEventSink) -> Self {
        Self { active: Cell::new(true), generation, navigation: Cell::new(0), critical: Cell::new(None), sink }
    }
    fn emit(&self, event: NativeEvent) {
        if self.active.get() { (self.sink)(event); }
    }
    fn process(&self, mut snapshot: NativeSnapshot) {
        if !self.active.get() { return; }
        if matches!(snapshot.fault, Fault::BrowserExited | Fault::RendererExited) {
            if self.critical.get().is_some_and(|fault| fault == snapshot.fault || fault == Fault::BrowserExited) {
                return;
            }
            self.critical.set(Some(snapshot.fault));
        }
        snapshot.generation = self.generation;
        self.emit(NativeEvent::Process(snapshot));
    }
    fn verify_document(&self, navigation: u64, attempt: Option<u64>, document_id: String, matches: bool) {
        self.emit(NativeEvent::DocumentVerified {
            generation: self.generation, navigation, attempt, document_id,
            matches: matches && self.navigation.get() == navigation,
        });
    }
    fn navigation(&self, _native_navigation: u64) {
        let Some(next) = self.navigation.get().checked_add(1) else { return; };
        self.navigation.set(next);
        self.emit(NativeEvent::NavigationStarted { generation: self.generation, navigation: next });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EventSlot { Process, Navigation, Browser }
trait EventRegistrar {
    fn add(&mut self, slot: EventSlot) -> Result<Option<i64>, UiStage>;
    fn remove(&mut self, slot: EventSlot, token: i64) -> Result<(), UiStage>;
}
struct Registration<R: EventRegistrar> { registrar: R, tokens: Vec<(EventSlot, i64)>, gate: Rc<CallbackGate> }
impl<R: EventRegistrar> Registration<R> {
    fn attach(mut registrar: R, gate: Rc<CallbackGate>) -> Result<Self, UiStage> {
        let mut binding = Self { registrar, tokens: Vec::new(), gate };
        for slot in [EventSlot::Process, EventSlot::Navigation, EventSlot::Browser] {
            match binding.registrar.add(slot) {
                Ok(Some(token)) => binding.tokens.push((slot, token)),
                Ok(None) if slot == EventSlot::Browser => {},
                Ok(None) => { binding.gate.active.set(false); return Err(UiStage::Bind); },
                Err(error) => { binding.gate.active.set(false); return Err(error); },
            }
        }
        Ok(binding)
    }
}
impl<R: EventRegistrar> Drop for Registration<R> {
    fn drop(&mut self) {
        self.gate.active.set(false);
        for (slot, token) in self.tokens.drain(..).rev() { let _ = self.registrar.remove(slot, token); }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use tauri::{AppHandle, Manager, WebviewWindow};
    use webview2_com::{
        BrowserProcessExitedEventHandler, Microsoft::Web::WebView2::Win32::*,
        NavigationStartingEventHandler, ProcessFailedEventHandler,
    };
    use windows::core::Interface;

    type Key = (String, u32);
    thread_local! {
        static REGISTRY: RefCell<HashMap<Key, Registration<ComRegistrar>>> = RefCell::new(HashMap::new());
    }
    struct ComRegistrar {
        webview: ICoreWebView2,
        environment: Option<ICoreWebView2Environment5>,
        process_handler: ICoreWebView2ProcessFailedEventHandler,
        navigation_handler: ICoreWebView2NavigationStartingEventHandler,
        browser_handler: Option<ICoreWebView2BrowserProcessExitedEventHandler>,
    }
    impl EventRegistrar for ComRegistrar {
        fn add(&mut self, slot: EventSlot) -> Result<Option<i64>, UiStage> {
            let mut token = 0;
            let result = unsafe { match slot {
                EventSlot::Process => self.webview.add_ProcessFailed(&self.process_handler, &mut token),
                EventSlot::Navigation => self.webview.add_NavigationStarting(&self.navigation_handler, &mut token),
                EventSlot::Browser => match (&self.environment, &self.browser_handler) {
                    (Some(environment), Some(handler)) => environment.add_BrowserProcessExited(handler, &mut token),
                    _ => return Ok(None),
                },
            }};
            result.map(|()| Some(token)).map_err(|_| UiStage::Bind)
        }
        fn remove(&mut self, slot: EventSlot, token: i64) -> Result<(), UiStage> {
            unsafe { match slot {
                EventSlot::Process => self.webview.remove_ProcessFailed(token),
                EventSlot::Navigation => self.webview.remove_NavigationStarting(token),
                EventSlot::Browser => self.environment.as_ref().ok_or(UiStage::Bind)?.remove_BrowserProcessExited(token),
            }}.map_err(|_| UiStage::Bind)
        }
    }

    fn optional_i32(read: impl FnOnce(&mut i32) -> windows::core::Result<()>) -> Option<i32> {
        let mut value = 0;
        read(&mut value).ok().map(|()| value)
    }
    /// Read-only observation of a process by PID: returns (pid, creation-time
    /// ticks) if a handle can be opened, else None (process gone or no access).
    /// Never terminates anything and never reads a command line or error text.
    pub(crate) fn browser_process_observation(pid: u32) -> Option<(u32, u64)> {
        use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        use windows::Win32::Foundation::FILETIME;
        if pid == 0 { return None; }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut creation = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()?;
            let ticks = ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64;
            Some((pid, ticks))
        }
    }

    fn register(webview: tauri::webview::PlatformWebview, label: String, generation: u32, sink: NativeEventSink) -> Result<bool, UiStage> {
        let core = unsafe { webview.controller().CoreWebView2() }.map_err(|_| UiStage::Bind)?;
        let environment = webview.environment().cast::<ICoreWebView2Environment5>().ok();
        let gate = Rc::new(CallbackGate::new(generation, sink));

        let process_gate: Weak<CallbackGate> = Rc::downgrade(&gate);
        let process_handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()); };
            let Some(gate) = process_gate.upgrade() else { return Ok(()); };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            let kind = unsafe { args.ProcessFailedKind(&mut kind) }.ok().map(|()| kind.0);
            let extended = args.cast::<ICoreWebView2ProcessFailedEventArgs2>().ok();
            let reason = extended.as_ref().and_then(|args| {
                let mut value = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
                unsafe { args.Reason(&mut value) }.ok().map(|()| value.0)
            });
            let exit_code = extended.as_ref().and_then(|args| optional_i32(|value| unsafe { args.ExitCode(value) }));
            gate.process(process_snapshot(generation, kind, reason, exit_code));
            Ok(())
        }));

        let navigation_gate = Rc::downgrade(&gate);
        let navigation_handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let (Some(gate), Some(args)) = (navigation_gate.upgrade(), args) {
                let mut navigation = 0;
                if unsafe { args.NavigationId(&mut navigation) }.is_ok() { gate.navigation(navigation); }
            }
            Ok(())
        }));

        let browser_handler = environment.as_ref().map(|_| {
            let browser_gate = Rc::downgrade(&gate);
            BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
                if let (Some(gate), Some(args)) = (browser_gate.upgrade(), args) {
                    let mut kind = COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND::default();
                    let kind = unsafe { args.BrowserProcessExitKind(&mut kind) }.ok().map(|()| kind.0);
                    let mut pid = 0;
                    let pid = unsafe { args.BrowserProcessId(&mut pid) }.ok().map(|()| pid);
                    let pid = pid.filter(|p| *p != 0);
                    let creation = pid.and_then(browser_process_observation).map(|(_, ticks)| ticks);
                    gate.emit(NativeEvent::BrowserTerminated { generation, pid, creation });
                    if let Some(snapshot) = browser_snapshot(generation, kind) { gate.process(snapshot); }
                }
                Ok(())
            }))
        });

        let registrar = ComRegistrar { webview: core, environment, process_handler, navigation_handler, browser_handler };
        let binding = Registration::attach(registrar, gate)?;
        let browser_monitor = binding.tokens.iter().any(|(slot, _)| *slot == EventSlot::Browser);
        let replaced = REGISTRY.with(|registry| registry.borrow_mut().insert((label, generation), binding));
        drop(replaced);
        Ok(browser_monitor)
    }

    pub(crate) fn attach(window: &WebviewWindow, generation: u32, sink: NativeEventSink) -> Result<(), UiStage> {
        let label = window.label().to_owned();
        let event_sink = sink.clone();
        window.with_webview(move |webview| {
            match register(webview, label, generation, sink) {
                Ok(browser_monitor) => event_sink(NativeEvent::MonitorAttached { generation, browser_monitor, browser_pid: None }),
                Err(stage) => event_sink(NativeEvent::MonitorFailed { generation, stage }),
            }
        }).map_err(|_| UiStage::Bind)
    }

    pub(crate) fn verify(window: &WebviewWindow, generation: u32, navigation: u64, attempt: Option<u64>, document_id: String) -> Result<(), UiStage> {
        let label = window.label().to_owned();
        window.with_webview(move |_| {
            let binding = REGISTRY.with(|registry| registry.borrow().get(&(label, generation))
                .map(|binding| (binding.registrar.webview.clone(), binding.gate.clone())));
            let Some((core, gate)) = binding else { return; };
            if !gate.active.get() || gate.navigation.get() != navigation { return; }
            // Return a boolean only; never persist document identifiers or script output.
            let encoded = serde_json::to_string(&document_id).expect("string serialization");
            let script = format!("window.__AI_SWITCH_UI_DOCUMENT_ID__ === {encoded}");
            let weak = Rc::downgrade(&gate);
            let failed_document = document_id.clone();
            let callback = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |status, result| {
                if let Some(gate) = weak.upgrade() {
                    gate.verify_document(navigation, attempt, document_id, status.is_ok() && result == "true");
                }
                Ok(())
            }));
            let script = webview2_com::CoTaskMemPWSTR::from(script.as_str());
            if unsafe { core.ExecuteScript(*script.as_ref().as_pcwstr(), &callback) }.is_err() {
                gate.verify_document(navigation, attempt, failed_document, false);
            }
        }).map_err(|_| UiStage::Ready)
    }

    pub(crate) fn detach(app: &AppHandle, generation: u32, sink: NativeEventSink) -> Result<(), UiStage> {
        let sink_on_ui = sink.clone();
        app.run_on_main_thread(move || {
            let removed = REGISTRY.with(|registry| {
                let mut registry = registry.borrow_mut();
                let keys: Vec<_> = registry.keys().filter(|(_, value)| *value == generation).cloned().collect();
                keys.into_iter().filter_map(|key| registry.remove(&key)).collect::<Vec<_>>()
            });
            drop(removed);
            sink_on_ui(NativeEvent::MonitorDetached { generation });
        }).map_err(|_| UiStage::Bind)
    }
}

#[cfg(windows)]
pub(crate) use platform::{attach, detach, verify, browser_process_observation};

#[cfg(not(windows))]
mod platform_stub {
    use super::*;
    use tauri::{AppHandle, WebviewWindow};
    pub(crate) fn attach(_: &WebviewWindow, generation: u32, sink: NativeEventSink) -> Result<(), UiStage> {
        sink(NativeEvent::MonitorAttached { generation, browser_monitor: false, browser_pid: None });
        Ok(())
    }
    pub(crate) fn browser_process_observation(_: u32) -> Option<(u32, u64)> { None }
    pub(crate) fn verify(_: &WebviewWindow, _: u32, _: u64, _: Option<u64>, _: String) -> Result<(), UiStage> { Err(UiStage::Ready) }
    pub(crate) fn detach(_: &AppHandle, generation: u32, sink: NativeEventSink) -> Result<(), UiStage> {
        sink(NativeEvent::MonitorDetached { generation });
        Ok(())
    }
}
#[cfg(not(windows))]
pub(crate) use platform_stub::{attach, detach, verify, browser_process_observation};

#[cfg(all(test, windows))]
#[path = "windows_tests.rs"]
mod tests;
