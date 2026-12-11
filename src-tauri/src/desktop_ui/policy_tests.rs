use super::*;
fn ms(n: u64) -> Duration { Duration::from_millis(n) }
fn fault(p: &mut RecoveryPolicy, kind: Fault, now: u64) -> Vec<Effect> {
    p.handle(PolicyEvent::Fault { generation: p.generation(), fault: kind }, ms(now))
}
fn start(p: &mut RecoveryPolicy, kind: Fault) -> u64 {
    fault(p, kind, 0);
    let id = p.attempt().expect("scheduled");
    p.handle(PolicyEvent::Due { attempt: id }, ms(1000)); id
}
fn ready(p: &mut RecoveryPolicy, doc: &str) -> Vec<Effect> {
    p.handle(PolicyEvent::Ready { generation: p.generation(), document_id: doc.into(), attempt: p.attempt() }, ms(1500))
}
#[test] fn renderer_schedules_reload() {
    let mut p=RecoveryPolicy::new(0);
    assert_eq!(fault(&mut p,Fault::RendererExited,0), vec![Effect::Schedule {attempt:1,delay:ms(1000)}]);
    assert_eq!(p.handle(PolicyEvent::Due{attempt:1},ms(1000)), vec![Effect::Execute{attempt:1,action:Action::Reload,generation:0,timeout:ms(20000)}]);
}
#[test] fn browser_promotes_inflight_reload_and_deduplicates() {
    let mut p=RecoveryPolicy::new(0); let old=start(&mut p,Fault::RendererExited);
    assert_eq!(fault(&mut p,Fault::BrowserExited,1100),vec![Effect::Cancel{attempt:old},Effect::Schedule{attempt:2,delay:ms(3000)}]);
    assert!(fault(&mut p,Fault::BrowserExited,1101).is_empty());
    assert_eq!(p.handle(PolicyEvent::Due{attempt:2},ms(4100)),vec![Effect::Execute{attempt:2,action:Action::Rebuild,generation:1,timeout:ms(20000)}]);
}
#[test] fn auto_budget_is_three_in_120_seconds() {
    let mut p=RecoveryPolicy::new(0); let mut delays=vec![];
    let mut effects=fault(&mut p,Fault::RendererExited,0);
    for n in 1..=3 {
        delays.push(match effects.last().unwrap(){Effect::Schedule{delay,..}=>delay.as_secs(),other=>panic!("{other:?}")});
        p.handle(PolicyEvent::Due{attempt:n},ms(n*10000));
        effects=p.handle(PolicyEvent::Failed{attempt:n},ms(n*10000+1));
    }
    assert_eq!(delays,[1,3,10]); assert_eq!(p.phase(),Phase::Stopped); assert_eq!(effects.last(),Some(&Effect::Stopped));
    assert!(fault(&mut p,Fault::BrowserExited,200000).is_empty());
}
#[test] fn deadline_is_twenty_seconds_from_execution() {
    let mut p=RecoveryPolicy::new(0); let id=start(&mut p,Fault::RendererExited);
    assert!(p.handle(PolicyEvent::Deadline{attempt:id},ms(20999)).is_empty());
    assert!(matches!(p.handle(PolicyEvent::Deadline{attempt:id},ms(21000)).last(),Some(Effect::Schedule{..})));
}
#[test] fn manual_is_one_bounded_attempt_without_clearing_budget() {
    let mut p=RecoveryPolicy::new(0); let id=start(&mut p,Fault::BrowserExited); ready(&mut p,"one");
    p.handle(PolicyEvent::ManualRecover,ms(2000)); let manual=p.attempt().unwrap(); assert_ne!(manual,id);
    assert!(p.handle(PolicyEvent::ManualRecover,ms(2000)).is_empty());
    p.handle(PolicyEvent::Due{attempt:manual},ms(2000));
    assert_eq!(p.handle(PolicyEvent::Failed{attempt:manual},ms(2100)).last(),Some(&Effect::Stopped));
    assert!(fault(&mut p,Fault::BrowserExited,2200).is_empty());
}
#[test] fn show_intent_survives_upgrade_and_only_fires_after_ready() {
    let mut p=RecoveryPolicy::new(0); start(&mut p,Fault::RendererExited);
    assert!(p.handle(PolicyEvent::ShowRequested,ms(1001)).is_empty());
    fault(&mut p,Fault::BrowserExited,1100);p.handle(PolicyEvent::Due{attempt:2},ms(4100));
    assert_eq!(ready(&mut p,"two"),vec![Effect::Cancel{attempt:2},Effect::Recovered,Effect::Show]);
}
#[test] fn stale_events_and_document_do_not_finish_attempt() {
    let mut p=RecoveryPolicy::new(0);ready(&mut p,"old"); let id=start(&mut p,Fault::RendererExited);
    assert!(ready(&mut p,"old").is_empty());
    assert!(p.handle(PolicyEvent::Ready{generation:0,document_id:"different".into(),attempt:Some(id+1)},ms(1100)).is_empty());
    fault(&mut p,Fault::BrowserExited,1200);p.handle(PolicyEvent::Due{attempt:2},ms(4200));
    assert!(p.handle(PolicyEvent::Ready{generation:0,document_id:"stale".into(),attempt:Some(2)},ms(4300)).is_empty());
    assert!(p.handle(PolicyEvent::Failed{attempt:id},ms(4400)).is_empty());
    assert_eq!(ready(&mut p,"new")[1],Effect::Recovered);
}
#[test] fn sleep_does_not_duplicate_due() {
    let mut p=RecoveryPolicy::new(0);fault(&mut p,Fault::RendererExited,0);
    assert_eq!(p.handle(PolicyEvent::Due{attempt:1},ms(200000)).len(),1);
    assert!(p.handle(PolicyEvent::Due{attempt:1},ms(200000)).is_empty());
}
#[test] fn auxiliary_and_unresponsive_do_not_recover() {
    for kind in [Fault::RendererUnresponsive,Fault::AuxiliaryExited,Fault::Unknown] {
        let mut p=RecoveryPolicy::new(0);assert!(fault(&mut p,kind,0).is_empty());assert_eq!(p.phase(),Phase::Healthy);
    }
}
#[test] fn shutdown_cancels_and_wins_over_every_input() {
    let mut p=RecoveryPolicy::new(0);start(&mut p,Fault::BrowserExited);
    assert_eq!(p.handle(PolicyEvent::Shutdown,ms(1001)),vec![Effect::Cancel{attempt:1}]);
    for event in [PolicyEvent::ManualRecover,PolicyEvent::ShowRequested,PolicyEvent::Due{attempt:1},PolicyEvent::Deadline{attempt:1},PolicyEvent::Fault{generation:1,fault:Fault::BrowserExited}] {
        assert!(p.handle(event,ms(50000)).is_empty());
    } assert_eq!(p.phase(),Phase::ShuttingDown);
}
#[test] fn healthy_ready_does_not_reload_and_auto_history_is_rolling() {
    let mut p=RecoveryPolicy::new(0);assert!(ready(&mut p,"initial").is_empty());
    start(&mut p,Fault::BrowserExited);ready(&mut p,"first");
    assert_eq!(fault(&mut p,Fault::RendererExited,120000),vec![Effect::Schedule{attempt:2,delay:ms(1000)}]);
}
