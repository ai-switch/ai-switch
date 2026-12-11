use super::*;
use async_trait::async_trait;
use super::super::policy::{Action, Effect, Fault, Phase, PolicyEvent};
use std::sync::Mutex;

const DOCUMENT: &str = "a9331f09-79a4-432c-8c43-b5561466ac88";

#[test]
fn pending_ready_is_revalidated_after_install() {
    let mut gate = DocumentGate::default();
    assert!(gate.candidate(0, 0, None, DOCUMENT).is_none());
    assert_eq!(gate.pending.as_deref(), Some(DOCUMENT));
    gate.install(0);
    assert_eq!(gate.take_pending_document(0).as_deref(), Some(DOCUMENT));
    assert!(gate.take_pending_document(0).is_none());
}

#[test]
fn pending_ready_from_stale_generation_is_discarded() {
    let mut gate = DocumentGate::default();
    assert!(gate.candidate(0, 0, None, DOCUMENT).is_none());
    gate.install(1);
    assert!(gate.take_pending_document(1).is_none());
}

#[test]
fn browser_termination_is_cached_as_numeric_confirmation() {
    let mut confirm = BrowserConfirmation::default();
    assert!(!confirm.confirmed(0));
    confirm.note(0, Some(4242), Some(100));
    assert!(confirm.confirmed(0));
    assert_eq!(confirm.pid, Some(4242));
    confirm.note(2, Some(99), Some(200));
    confirm.note(1, Some(77), Some(300));
    assert_eq!(confirm.pid, Some(99));
    assert!(confirm.confirmed(2));
    assert!(!confirm.confirmed(1));
}

#[test]
fn browser_confirmation_keeps_generation_without_pid() {
    let mut confirm = BrowserConfirmation::default();
    confirm.note(3, None, None);
    assert!(confirm.confirmed(3));
    assert_eq!(confirm.pid, None);
}

#[test]
fn shutdown_rejects_late_native_ready_without_mutating_document_gate() {
    let ui = UiCoordinator::new(0);
    ui.attach_initial(0);
    let proof = ui.gate.lock().unwrap().candidate(0, 0, None, DOCUMENT).unwrap();
    ui.begin_shutdown();
    assert!(ui.accept_document_proof(proof, true).is_err());
    assert!(ui.gate.lock().unwrap().accepted.is_none());
}

#[test]
fn stale_monitor_attachment_cannot_replace_current_generation() {
    let ui = UiCoordinator::new(0);
    ui.dispatch(PolicyEvent::ManualRecover);
    let attempt = ui.policy.lock().unwrap().attempt().unwrap();
    ui.dispatch(PolicyEvent::Due { attempt });
    ui.on_native_event(super::super::windows::NativeEvent::MonitorAttached {
        generation: 0, browser_monitor: false, browser_pid: None,
    });
    assert_ne!(ui.gate.lock().unwrap().generation, 0);
}

#[test]
fn reload_dispatch_invalidates_old_document_before_native_action() {
    let ui = UiCoordinator::new(0);
    ui.attach_initial(0);
    ui.dispatch(PolicyEvent::Fault { generation: 0, fault: Fault::RendererExited });
    let attempt = ui.policy.lock().unwrap().attempt().unwrap();
    ui.dispatch(PolicyEvent::Due { attempt });
    assert!(ui.gate.lock().unwrap().candidate(0, 0, Some(attempt), DOCUMENT).is_none());
}

#[test]
fn ready_origin_accepts_configured_dev_and_windows_local_protocol_only() {
    assert!(is_local_ui_origin("http://127.0.0.1:1420/", true));
    assert!(is_local_ui_origin("http://tauri.localhost/", false));
    assert!(!is_local_ui_origin("http://127.0.0.1:1420/", false));
    assert!(!is_local_ui_origin("http://tauri.localhost.evil.test/", false));
    assert!(!is_local_ui_origin("http://tauri.localhost:1420/", false));
    assert!(!is_local_ui_origin("http://user@tauri.localhost/", false));
}

#[tokio::test]
async fn shutdown_during_final_stage_cannot_report_success() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct LastStageHost(AtomicBool);
    #[async_trait]
    impl UiWindowHost for LastStageHost {
        fn is_active(&self) -> bool { self.0.load(Ordering::SeqCst) }
        async fn snapshot(&self) -> Result<WindowSnapshot, UiStage> { Ok(visible_snapshot()) }
        async fn detach(&self, _: u32) -> Result<(), UiStage> { Ok(()) }
        async fn destroy(&self) -> Result<(), UiStage> { Ok(()) }
        async fn wait_destroyed(&self, _: Instant) -> Result<(), UiStage> { Ok(()) }
        async fn wait_manager_absent(&self, _: Instant) -> Result<(), UiStage> { Ok(()) }
        async fn build(&self, _: &WindowSnapshot, _: u32) -> Result<(), UiStage> { Ok(()) }
        async fn attach(&self, _: u32) -> Result<(), UiStage> { Ok(()) }
        async fn restore(&self, _: &WindowSnapshot) -> Result<(), UiStage> { Ok(()) }
        async fn show(&self) -> Result<(), UiStage> { self.0.store(false, Ordering::SeqCst); Ok(()) }
    }
    let host = LastStageHost(AtomicBool::new(true));
    assert!(run_rebuild(&host, 1, Duration::from_secs(20)).await.is_err());
}

#[test]
fn ready_requires_current_navigation_attempt_and_native_proof() {
    let mut gate = DocumentGate::default();
    gate.installed = true;
    gate.navigation(0, 7);
    let proof = gate.candidate(0, 0, None, DOCUMENT).unwrap();
    assert!(!gate.accept(&proof, false, 0, None));
    gate.navigation(0, 8);
    assert!(!gate.accept(&proof, true, 0, None));
    let proof = gate.candidate(0, 0, Some(2), DOCUMENT).unwrap();
    assert!(!gate.accept(&proof, true, 0, Some(3)));
    assert!(!gate.accept(&proof, true, 1, Some(2)));
    assert!(gate.accept(&proof, true, 0, Some(2)));
    assert!(!gate.accept(&proof, true, 0, Some(2)));
}

#[test]
fn ready_before_install_buffers_only_one_valid_candidate() {
    let mut gate = DocumentGate::default();
    assert!(gate.candidate(0, 0, None, DOCUMENT).is_none());
    assert_eq!(gate.pending.as_deref(), Some(DOCUMENT));
    assert!(gate.candidate(1, 0, None, DOCUMENT).is_none());
    assert!(gate.candidate(0, 0, None, "not-a-uuid").is_none());
    assert!(gate.candidate(0, 0, None, &"a".repeat(65)).is_none());
    assert_eq!(gate.pending.as_deref(), Some(DOCUMENT));
}

#[test]
fn install_revalidates_buffered_ready_candidate_against_current_document() {
    let mut gate = DocumentGate::default();
    assert!(gate.candidate(0, 0, None, DOCUMENT).is_none());
    gate.install(0);
    assert!(gate.take_pending_candidate(0, DOCUMENT).is_some());
    assert!(gate.take_pending_candidate(0, DOCUMENT).is_none());
}

#[test]
fn failed_rebuild_does_not_claim_the_window_is_restored() {
    let mut lifecycle = RecoveryLifecycle::default();
    lifecycle.destroying();
    assert!(lifecycle.should_prevent_exit(None));
    assert!(!lifecycle.should_prevent_exit(Some(0)));
    lifecycle.shutdown();
    assert!(!lifecycle.should_prevent_exit(None));
}

#[test]
fn reload_requires_navigation_after_action_started() {
    let mut gate = DocumentGate::default();
    gate.installed = true;
    gate.navigation(0, 7);
    gate.begin_action(0, Action::Reload);
    assert!(gate.candidate(0, 0, Some(1), DOCUMENT).is_none());
    gate.navigation(0, 8);
    assert!(gate.candidate(0, 0, Some(1), DOCUMENT).is_some());
}

#[test]
fn ready_commands_reject_remote_origins() {
    assert!(is_local_ui_origin("tauri://localhost/index.html", false));
    assert!(is_local_ui_origin("http://localhost:1420/index.html", true));
    assert!(!is_local_ui_origin("http://localhost:1420/index.html", false));
    assert!(!is_local_ui_origin("https://localhost.evil.test/index.html", true));
    assert!(!is_local_ui_origin("https://example.test/index.html", true));
}

#[test]
fn only_recovery_window_absence_prevents_implicit_exit() {
    let mut lifecycle = RecoveryLifecycle::default();
    assert!(!lifecycle.should_prevent_exit(None));
    lifecycle.destroying();
    assert!(lifecycle.should_prevent_exit(None));
    assert!(!lifecycle.should_prevent_exit(Some(0)));
    // A failed build leaves the tray usable, but explicit shutdown always wins.
    lifecycle.shutdown();
    assert!(!lifecycle.should_prevent_exit(None));
    assert!(!lifecycle.active());
}

#[test]
fn coordinator_show_keeps_policy_healthy_and_shutdown_cancels_recovery() {
    let coordinator = UiCoordinator::new(0);
    assert!(coordinator.request_show().contains(&Effect::Show));
    coordinator.dispatch(PolicyEvent::Fault { generation: 0, fault: Fault::RendererExited });
    assert!(coordinator.request_show().is_empty());
    coordinator.begin_shutdown();
    assert!(coordinator.dispatch(PolicyEvent::Fault { generation: 0, fault: Fault::BrowserExited }).is_empty());
    assert!(!coordinator.should_prevent_implicit_exit(None));
}

#[test]
fn restored_window_no_longer_suppresses_implicit_exit() {
    let mut lifecycle = RecoveryLifecycle::default();
    lifecycle.destroying();
    assert!(lifecycle.should_prevent_exit(None));
    lifecycle.restored();
    assert!(!lifecycle.should_prevent_exit(None));
}


#[derive(Default)]
struct FakeHost { calls: Mutex<Vec<&'static str>>, fail: Option<&'static str>, snapshot: WindowSnapshot }
impl FakeHost {
    fn hit(&self, step: &'static str) -> Result<(), UiStage> {
        self.calls.lock().unwrap().push(step);
        if self.fail == Some(step) { Err(UiStage::Build) } else { Ok(()) }
    }
}
#[async_trait]
impl UiWindowHost for FakeHost {
    async fn snapshot(&self) -> Result<WindowSnapshot, UiStage> { self.hit("snapshot")?; Ok(self.snapshot.clone()) }
    async fn detach(&self, _: u32) -> Result<(), UiStage> { self.hit("detach") }
    async fn destroy(&self) -> Result<(), UiStage> { self.hit("destroy") }
    async fn wait_destroyed(&self, _: Instant) -> Result<(), UiStage> { self.hit("Destroyed") }
    async fn wait_manager_absent(&self, _: Instant) -> Result<(), UiStage> { self.hit("manager_absent") }
    async fn build(&self, _: &WindowSnapshot, _: u32) -> Result<(), UiStage> { self.hit("build") }
    async fn attach(&self, _: u32) -> Result<(), UiStage> { self.hit("attach") }
    async fn restore(&self, _: &WindowSnapshot) -> Result<(), UiStage> { self.hit("restore") }
    async fn show(&self) -> Result<(), UiStage> { self.hit("show") }
}
fn visible_snapshot() -> WindowSnapshot { WindowSnapshot { width: 1024, height: 640, position: Some((20, 30)), visible: true, minimized: false, maximized: false } }
#[tokio::test]
async fn rebuild_waits_for_destroyed_and_manager_removal() {
    let host=FakeHost{snapshot:visible_snapshot(),..Default::default()};
    run_rebuild(&host, 4, Duration::from_secs(20)).await.unwrap();
    assert_eq!(*host.calls.lock().unwrap(), ["snapshot","detach","destroy","Destroyed","manager_absent","build","attach","restore","show"]);
}
#[tokio::test]
async fn failed_stage_never_runs_later_window_operations() {
    for stage in ["snapshot","detach","destroy","Destroyed","manager_absent","build","attach","restore"] {
        let host=FakeHost{fail:Some(stage),snapshot:visible_snapshot(),..Default::default()};
        assert!(run_rebuild(&host, 1, Duration::from_secs(20)).await.is_err(),"{stage}");
        let calls=host.calls.lock().unwrap();
        assert_eq!(calls.last(),Some(&stage),"{stage}: {calls:?}");
        assert!(!calls.iter().skip_while(|call| **call!=stage).any(|call| *call=="build" && stage!="build"),"must not build after stale slot");
    }
}
#[tokio::test]
async fn hidden_or_minimized_rebuild_does_not_show_or_focus() {
    for snapshot in [WindowSnapshot{visible:false,..visible_snapshot()},WindowSnapshot{minimized:true,..visible_snapshot()}] {
        let host=FakeHost{snapshot,..Default::default()};
        run_rebuild(&host,2,Duration::from_secs(20)).await.unwrap();
        assert!(!host.calls.lock().unwrap().contains(&"show"));
    }
}
#[tokio::test]
async fn manager_must_be_absent_before_same_label_build() {
    let host=FakeHost{fail:Some("manager_absent"),snapshot:visible_snapshot(),..Default::default()};
    assert!(run_rebuild(&host,2,Duration::from_secs(20)).await.is_err());
    assert!(!host.calls.lock().unwrap().contains(&"build"));
}
#[tokio::test]
async fn rebuild_honors_one_shared_deadline() {
    let host=FakeHost{snapshot:visible_snapshot(),..Default::default()};
    assert!(run_rebuild(&host,3,Duration::ZERO).await.is_err());
    assert!(host.calls.lock().unwrap().is_empty());
}
#[test]
fn close_to_tray_is_not_a_process_failure() {
    let mut policy=RecoveryPolicy::new(0);
    assert!(policy.handle(PolicyEvent::ShowRequested,Duration::ZERO).contains(&Effect::Show));
    assert_eq!(policy.phase(),Phase::Healthy);
    assert_eq!(policy.generation(),0);
}
#[test]
fn native_action_completion_waits_for_a_new_document_ready() {
    let mut policy=RecoveryPolicy::new(0);
    policy.handle(PolicyEvent::Ready{generation:0,document_id:"old-document".into(),attempt:None},Duration::ZERO);
    policy.handle(PolicyEvent::Fault{generation:0,fault:Fault::RendererExited},Duration::ZERO);
    let id=policy.attempt().unwrap();
    policy.handle(PolicyEvent::Due{attempt:id},Duration::from_secs(1));
    assert_eq!(policy.phase(),Phase::Recovering);
    assert!(policy.handle(PolicyEvent::Ready{generation:0,document_id:"old-document".into(),attempt:Some(id)},Duration::from_secs(2)).is_empty());
    assert!(policy.handle(PolicyEvent::Ready{generation:0,document_id:"new-document".into(),attempt:Some(id)},Duration::from_secs(2)).contains(&Effect::Recovered));
}
