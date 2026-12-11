//! Bounded, best-effort diagnostics with a closed schema. Never accepts error text.
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{mpsc::{self, SyncSender, TrySendError}, Mutex},
    thread,
    time::{Duration, Instant},
};
const MAX_LINE_BYTES: usize = 2048;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const QUEUE_CAPACITY: usize = 128;
const AUXILIARY_INTERVAL: Duration = Duration::from_secs(5);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all="snake_case", deny_unknown_fields)]
pub(crate) enum FrontendDiagnostic { RootRender, ScreenRender, WindowError, UnhandledRejection }
impl FrontendDiagnostic {
    pub(crate) fn parse(value: &str) -> Option<Self> { match value {
        "root-render" => Some(Self::RootRender), "screen-render" => Some(Self::ScreenRender),
        "window-error" => Some(Self::WindowError), "unhandled-rejection" => Some(Self::UnhandledRejection), _ => None,
    }}
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all="snake_case", deny_unknown_fields)]
pub(crate) enum UiEvent {
    RendererFailed, BrowserExited, AuxiliaryExited, RenderUnresponsive,
    RecoveryScheduled, RecoveryStarted, RecoverySucceeded, RecoveryFailed, RecoveryStopped,
    Frontend(FrontendDiagnostic),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case", deny_unknown_fields)]
pub(crate) enum UiAction { Reload, Rebuild }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case", deny_unknown_fields)]
pub(crate) enum UiStage { Bind, Reload, Destroy, WaitDestroyed, Build, Restore, Ready }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case", deny_unknown_fields)]
pub(crate) enum UiResult { Ok, Failed, Timeout }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UiRecord {
    pub generation:u32, pub event:UiEvent, pub action:Option<UiAction>, pub stage:Option<UiStage>,
    pub kind:Option<i32>, pub reason:Option<i32>, pub exit_code:Option<i32>,
    pub attempt:Option<u64>, pub result:Option<UiResult>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    timestamp:String, app_version:String, runtime_version:String, generation:u32,
    event:UiEvent, action:Option<UiAction>, stage:Option<UiStage>, kind:Option<i32>,
    reason:Option<i32>, exit_code:Option<i32>, attempt:Option<u64>, result:Option<UiResult>,
}
enum Message { Record(String), Flush(SyncSender<()>) }
pub(crate) struct UiDiagnostics { sender:SyncSender<Message>, last_auxiliary:Mutex<Option<Instant>>, app_version:String, runtime_version:String }
impl UiDiagnostics {
    pub(crate) fn start(logs_dir:PathBuf, app_version:&str)->Self {
        let (sender,receiver)=mpsc::sync_channel(QUEUE_CAPACITY);
        let safe_version=sanitize_version(app_version);
        let runtime_version=sanitize_version(tauri::VERSION);
        let worker_app_version=safe_version.clone();
        let worker_runtime_version=runtime_version.clone();
        let path=logs_dir.join("desktop-ui.log");
        let _=thread::Builder::new().name("desktop-ui-diagnostics".into()).spawn(move || {
            drop((worker_app_version,worker_runtime_version));
            while let Ok(message)=receiver.recv() { match message {
                Message::Record(line)=>{ let _=append_json_line(&path,&line); }
                Message::Flush(done)=>{ let _=done.try_send(()); }
            }}
        });
        Self{sender,last_auxiliary:Mutex::new(None),app_version:safe_version,runtime_version}
    }
    pub(crate) fn try_record(&self,record:UiRecord) { self.record_at(record,Instant::now()); }
    fn record_at(&self,record:UiRecord,now:Instant) {
        if record.event==UiEvent::AuxiliaryExited {
            let mut last=self.last_auxiliary.lock().unwrap_or_else(|poisoned|poisoned.into_inner());
            if last.is_some_and(|at|now.saturating_duration_since(at)<AUXILIARY_INTERVAL){return;}
            *last=Some(now);
        }
        let line=match encode_record(&record,&self.app_version,&self.runtime_version,Utc::now()) {Some(v)=>v,None=>return};
        let _=try_enqueue(&self.sender,Message::Record(line));
    }
    #[cfg(test)]
    fn flush_for_test(&self) {
        let (tx,rx)=mpsc::sync_channel(1);
        if self.sender.send(Message::Flush(tx)).is_ok(){let _=rx.recv_timeout(Duration::from_secs(2));}
    }
}
fn sanitize_version(version:&str)->String {
    if version.len()>64 || version.is_empty() || !version.bytes().all(|b|b.is_ascii_digit()||b==b'.'||b==b'-') {"unknown".into()} else {version.into()}
}
fn envelope(record:&UiRecord,app_version:&str,runtime_version:&str,now:DateTime<Utc>)->Envelope {
    Envelope {timestamp:now.to_rfc3339_opts(SecondsFormat::Millis,true),app_version:sanitize_version(app_version),runtime_version:sanitize_version(runtime_version),generation:record.generation,event:record.event,action:record.action,stage:record.stage,kind:record.kind,reason:record.reason,exit_code:record.exit_code,attempt:record.attempt,result:record.result}
}
fn encode_record(record:&UiRecord,app_version:&str,runtime_version:&str,now:DateTime<Utc>)->Option<String> {
    let line=serde_json::to_string(&envelope(record,app_version,runtime_version,now)).ok()?;
    (line.len()+1<=MAX_LINE_BYTES).then_some(line)
}
fn try_enqueue(sender:&SyncSender<Message>,message:Message)->Result<(),TrySendError<Message>> {sender.try_send(message)}
fn append_json_line(path:&Path,line:&str)->io::Result<()> {
    let length=line.len().checked_add(1).ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"line too large"))?;
    if length>MAX_LINE_BYTES || length as u64>MAX_FILE_BYTES{return Err(io::Error::new(io::ErrorKind::InvalidData,"line too large"));}
    let parent=path.parent().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"missing log directory"))?;
    fs::create_dir_all(parent)?;
    let current=fs::metadata(path).map(|m|m.len()).unwrap_or(0);
    if current.saturating_add(length as u64)>MAX_FILE_BYTES {
        let previous=path.with_file_name("desktop-ui.log.1");
        match fs::remove_file(&previous){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)}
        match fs::rename(path,&previous){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)}
    }
    let mut file=OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())?;file.write_all(b"\n")?;Ok(())
}
#[cfg(test)]
#[path="diagnostics_tests.rs"] mod tests;
