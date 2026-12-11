use super::*;
use std::{cell::RefCell, sync::Mutex};
use webview2_com::Microsoft::Web::WebView2::Win32::*;

#[test]
fn browser_exit_verdict_requires_a_captured_pid() {
    assert_eq!(browser_exit_verdict(None, None, None), ExitVerdict::Unavailable);
    assert_eq!(browser_exit_verdict(None, Some(5), Some((9, 5))), ExitVerdict::Unavailable);
}
#[test]
fn browser_exit_verdict_confirms_when_handle_cannot_open() {
    assert_eq!(browser_exit_verdict(Some(4242), None, None), ExitVerdict::Confirmed);
}
#[test]
fn browser_exit_verdict_confirms_pid_reuse_by_creation_time() {
    assert_eq!(browser_exit_verdict(Some(4242), Some(100), Some((4242, 999))), ExitVerdict::Confirmed);
    assert_eq!(browser_exit_verdict(Some(4242), Some(100), Some((7777, 100))), ExitVerdict::Confirmed);
}
#[test]
fn browser_exit_verdict_keeps_waiting_for_a_live_process() {
    assert_eq!(browser_exit_verdict(Some(4242), Some(100), Some((4242, 100))), ExitVerdict::StillAlive);
    // No captured creation time: assume the matching PID is still the original.
    assert_eq!(browser_exit_verdict(Some(4242), None, Some((4242, 999))), ExitVerdict::StillAlive);
}

#[test]
fn navigation_proof_uses_the_same_sequence_as_emitted_event() {
    let (gate, events) = gate();
    gate.navigation(700);
    let events = events.lock().unwrap();
    let NativeEvent::NavigationStarted { navigation, .. } = events.last().unwrap() else { panic!("navigation event"); };
    assert_eq!(*navigation, gate.navigation.get());
}

#[test]
fn native_proof_is_rejected_after_navigation_or_detach() {
    let (gate, events) = gate();
    gate.navigation(7);
    let navigation = gate.navigation.get();
    gate.verify_document(navigation, Some(1), "document".into(), true);
    assert!(matches!(events.lock().unwrap().last(), Some(NativeEvent::DocumentVerified { matches: true, .. })));
    gate.navigation(8);
    gate.verify_document(navigation, Some(1), "document".into(), true);
    assert!(matches!(events.lock().unwrap().last(), Some(NativeEvent::DocumentVerified { matches: false, .. })));
    gate.active.set(false);
    let count = events.lock().unwrap().len();
    gate.verify_document(gate.navigation.get(), Some(1), "document".into(), true);
    assert_eq!(events.lock().unwrap().len(), count);
}

// A wrong classification would destroy a healthy window for an auxiliary exit.
#[test]
fn maps_all_known_process_kinds() {
    for (kind, fault) in [
        (COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, Fault::BrowserExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, Fault::RendererExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE, Fault::RendererUnresponsive),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_SANDBOX_HELPER_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_PPAPI_PLUGIN_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_PPAPI_BROKER_PROCESS_EXITED, Fault::AuxiliaryExited),
        (COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED, Fault::Unknown),
    ] {
        assert_eq!(process_snapshot(4, Some(kind.0), None, None).fault, fault, "{kind:?}");
    }
    assert_eq!(process_snapshot(4, Some(2026), None, None).fault, Fault::Unknown);
    assert_eq!(process_snapshot(4, None, None, None).fault, Fault::Unknown);
}
#[test]
fn normal_browser_exit_does_not_recover() {
    assert!(browser_snapshot(0, Some(COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL.0)).is_none());
    assert_eq!(browser_snapshot(0, Some(COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_FAILED.0)).unwrap().fault, Fault::BrowserExited);
    assert_eq!(browser_snapshot(0, None).unwrap().fault, Fault::Unknown);
}
#[test]
fn missing_extended_args_keeps_kind() {
    let s = process_snapshot(7, Some(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED.0), None, None);
    assert_eq!(s, NativeSnapshot { generation: 7, fault: Fault::RendererExited, kind: Some(1), reason: None, exit_code: None });
}
#[derive(Default)]
struct Registry { live: Vec<(EventSlot, i64)>, removed: Vec<(EventSlot, i64)>, next: i64 }
struct FakeRegistrar { registry: Rc<RefCell<Registry>>, fail: Option<EventSlot>, browser_supported: bool }
impl EventRegistrar for FakeRegistrar {
    fn add(&mut self, slot: EventSlot) -> Result<Option<i64>, UiStage> {
        if self.fail == Some(slot) { return Err(UiStage::Bind); }
        if slot == EventSlot::Browser && !self.browser_supported { return Ok(None); }
        let mut r = self.registry.borrow_mut();
        r.next += 1; let token = r.next; r.live.push((slot, token)); Ok(Some(token))
    }
    fn remove(&mut self, slot: EventSlot, token: i64) -> Result<(), UiStage> {
        let mut r = self.registry.borrow_mut();
        let at = r.live.iter().position(|item| *item == (slot, token)).expect("remove exactly once");
        r.live.remove(at); r.removed.push((slot, token)); Ok(())
    }
}
fn gate() -> (Rc<CallbackGate>, Arc<Mutex<Vec<NativeEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new())); let output = events.clone();
    (Rc::new(CallbackGate::new(9, Arc::new(move |event| output.lock().unwrap().push(event)))), events)
}
#[test]
fn every_successful_add_is_removed_exactly_once() {
    let registry = Rc::new(RefCell::new(Registry::default())); let (gate, _) = gate();
    let binding = Registration::attach(FakeRegistrar { registry: registry.clone(), fail: None, browser_supported: true }, gate).unwrap();
    assert_eq!(registry.borrow().live.len(), 3);
    drop(binding);
    assert!(registry.borrow().live.is_empty()); assert_eq!(registry.borrow().removed.len(), 3);
}
#[test]
fn partial_registration_failure_rolls_back_prior_tokens() {
    for fail in [EventSlot::Process, EventSlot::Navigation, EventSlot::Browser] {
        let registry = Rc::new(RefCell::new(Registry::default())); let (gate, _) = gate();
        let result = Registration::attach(FakeRegistrar { registry: registry.clone(), fail: Some(fail), browser_supported: true }, gate.clone());
        assert!(result.is_err()); assert!(registry.borrow().live.is_empty()); assert!(!gate.active.get());
    }
}
#[test]
fn three_attachments_do_not_accumulate_handlers() {
    let registry = Rc::new(RefCell::new(Registry::default()));
    for _ in 0..3 {
        let (gate, _) = gate();
        let binding = Registration::attach(FakeRegistrar { registry: registry.clone(), fail: None, browser_supported: true }, gate).unwrap();
        assert_eq!(registry.borrow().live.len(), 3); drop(binding);
        assert!(registry.borrow().live.is_empty());
    }
    assert_eq!(registry.borrow().removed.len(), 9);
}
#[test]
fn detached_callbacks_cannot_recover_old_generation() {
    let registry = Rc::new(RefCell::new(Registry::default())); let (gate, events) = gate();
    let binding = Registration::attach(FakeRegistrar { registry, fail: None, browser_supported: true }, gate.clone()).unwrap();
    drop(binding);
    gate.process(process_snapshot(9, Some(0), None, None)); assert!(events.lock().unwrap().is_empty());
}
#[test]
fn critical_duplicates_coalesce_but_browser_escalates_renderer() {
    let (gate, events) = gate();
    for kind in [1, 1, 0, 0, 1] { gate.process(process_snapshot(9, Some(kind), None, None)); }
    let events = events.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!(matches!(&events[0], NativeEvent::Process(s) if s.fault == Fault::RendererExited));
    assert!(matches!(&events[1], NativeEvent::Process(s) if s.fault == Fault::BrowserExited));
}
#[test]
fn missing_environment5_still_monitors_process_and_navigation() {
    let registry = Rc::new(RefCell::new(Registry::default())); let (gate, _) = gate();
    let binding = Registration::attach(FakeRegistrar { registry: registry.clone(), fail: None, browser_supported: false }, gate).unwrap();
    assert_eq!(registry.borrow().live.len(), 2); drop(binding); assert!(registry.borrow().live.is_empty());
}
