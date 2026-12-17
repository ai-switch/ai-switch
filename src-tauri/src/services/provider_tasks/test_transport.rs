//! In-memory provider I/O for command-level tests. Never construct a real client.
use super::{HostRequest, ProviderTasks, Transport};
use crate::error::AppError;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Default)]
pub(crate) struct FixtureTransport {
    pub calls: Mutex<Vec<String>>,
    pub started: Notify,
    reply: Notify,
    data: Mutex<Value>,
}

impl FixtureTransport {
    pub fn respond(&self, data: Value) {
        *self.data.lock().unwrap() = data;
        self.reply.notify_one();
    }

    pub fn tasks(self: &Arc<Self>) -> Arc<ProviderTasks> {
        Arc::new(ProviderTasks::new(self.clone()))
    }
}

#[async_trait::async_trait]
impl Transport for FixtureTransport {
    async fn send(&self, request: HostRequest<'_>) -> Result<Value, AppError> {
        self.calls.lock().unwrap().push(request.url.to_string());
        assert_eq!(request.bearer, Some("fixture-A"));
        self.started.notify_one();
        self.reply.notified().await;
        Ok(self.data.lock().unwrap().take())
    }
}
