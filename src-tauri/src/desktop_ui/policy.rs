//! Pure recovery policy. The window host owns effects; no business lifecycle here.
use std::time::Duration;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action { Reload, Rebuild }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase { Healthy, Scheduled, Recovering, Stopped, ShuttingDown }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault { RendererExited, BrowserExited, RendererUnresponsive, AuxiliaryExited, Unknown }
#[derive(Clone, Debug)]
pub(crate) enum PolicyEvent {
    Fault { generation: u32, fault: Fault }, Due { attempt: u64 },
    Failed { attempt: u64 }, Deadline { attempt: u64 },
    Ready { generation: u32, document_id: String, attempt: Option<u64> },
    ManualRecover, ShowRequested, Shutdown,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Schedule { attempt: u64, delay: Duration },
    Execute { attempt: u64, action: Action, generation: u32, timeout: Duration },
    Cancel { attempt: u64 }, Show, Recovered, Stopped,
}
const WINDOW: Duration = Duration::from_secs(120);
const TIMEOUT: Duration = Duration::from_secs(20);
struct Attempt { id: u64, action: Action, manual: bool, started: Option<Duration> }
pub(crate) struct RecoveryPolicy {
    generation: u32, phase: Phase, active: Option<Attempt>, next: u64,
    history: std::collections::VecDeque<Duration>, document: Option<String>,
    retired: std::collections::VecDeque<String>, show: bool,
}
impl RecoveryPolicy {
    pub(crate) fn new(generation: u32) -> Self {
        Self { generation, phase: Phase::Healthy, active: None, next: 0,
            history: Default::default(), document: None, retired: Default::default(), show: false }
    }
    pub(crate) fn phase(&self) -> Phase { self.phase }
    pub(crate) fn generation(&self) -> u32 { self.generation }
    pub(crate) fn attempt(&self) -> Option<u64> { self.active.as_ref().map(|a| a.id) }
    pub(crate) fn document_id(&self) -> Option<&str> { self.document.as_deref() }
    fn cancel(&mut self, out: &mut Vec<Effect>) {
        if let Some(a) = self.active.take() { out.push(Effect::Cancel { attempt: a.id }); }
    }
    fn stop(&mut self, out: &mut Vec<Effect>) {
        self.cancel(out); self.phase = Phase::Stopped; out.push(Effect::Stopped);
    }
    fn schedule(&mut self, action: Action, manual: bool, now: Duration, out: &mut Vec<Effect>) {
        while self.history.front().is_some_and(|t| now.saturating_sub(*t) >= WINDOW) { self.history.pop_front(); }
        if !manual && self.history.len() >= 3 { self.stop(out); return; }
        self.cancel(out);
        let delay = if manual { Duration::ZERO } else { Duration::from_secs([1,3,10][self.history.len()]) };
        if !manual { self.history.push_back(now); }
        let Some(next) = self.next.checked_add(1) else { self.stop(out); return; };
        self.next = next;
        self.active = Some(Attempt { id: next, action, manual, started: None });
        self.phase = Phase::Scheduled;
        out.push(Effect::Schedule { attempt: next, delay });
    }
    pub(crate) fn handle(&mut self, event: PolicyEvent, now: Duration) -> Vec<Effect> {
        let mut out = vec![];
        if self.phase == Phase::ShuttingDown { return out; }
        match event {
            PolicyEvent::Shutdown => { self.cancel(&mut out); self.phase = Phase::ShuttingDown; self.show = false; }
            PolicyEvent::ShowRequested => {
                if self.phase == Phase::Healthy { out.push(Effect::Show); }
                else { self.show = true; if self.phase == Phase::Stopped { self.schedule(Action::Rebuild,true,now,&mut out); } }
            }
            PolicyEvent::ManualRecover => {
                self.show = true;
                if self.active.is_none() { self.schedule(Action::Rebuild,true,now,&mut out); }
            }
            PolicyEvent::Fault { generation, fault } => {
                if generation != self.generation || self.phase == Phase::Stopped { return out; }
                match fault {
                    Fault::BrowserExited => {
                        if !self.active.as_ref().is_some_and(|a| a.action == Action::Rebuild) {
                            self.schedule(Action::Rebuild,false,now,&mut out);
                        }
                    }
                    Fault::RendererExited if self.active.is_none() => self.schedule(Action::Reload,false,now,&mut out),
                    _ => {}
                }
            }
            PolicyEvent::Due { attempt } if self.phase == Phase::Scheduled && self.attempt() == Some(attempt) => {
                let a = self.active.as_mut().unwrap();
                if a.action == Action::Rebuild {
                    let Some(generation) = self.generation.checked_add(1) else { self.stop(&mut out); return out; };
                    self.generation = generation;
                }
                a.started = Some(now); self.phase = Phase::Recovering;
                out.push(Effect::Execute { attempt, action: a.action, generation: self.generation, timeout: TIMEOUT });
            }
            PolicyEvent::Failed { attempt } | PolicyEvent::Deadline { attempt } if self.attempt() == Some(attempt) => {
                if let PolicyEvent::Deadline { .. } = event {
                    if !self.active.as_ref().and_then(|a| a.started).is_some_and(|t| now.saturating_sub(t) >= TIMEOUT) { return out; }
                }
                if self.active.as_ref().unwrap().manual { self.stop(&mut out); }
                else { self.schedule(Action::Rebuild,false,now,&mut out); }
            }
            PolicyEvent::Ready { generation, document_id, attempt } => {
                if generation != self.generation || self.retired.contains(&document_id) { return out; }
                if self.phase == Phase::Healthy && attempt.is_none() {
                    // A document already acknowledged cannot be replaced by late unsolicited ready.
                    if self.document.is_none() { self.document = Some(document_id); }
                } else if self.phase == Phase::Recovering && attempt == self.attempt() && self.document.as_ref() != Some(&document_id) {
                    if let Some(old) = self.document.replace(document_id) {
                        self.retired.push_back(old); if self.retired.len() > 16 { self.retired.pop_front(); }
                    }
                    self.cancel(&mut out); self.phase = Phase::Healthy; out.push(Effect::Recovered);
                    if std::mem::take(&mut self.show) { out.push(Effect::Show); }
                }
            }
            _ => {}
        }
        out
    }
}
#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
