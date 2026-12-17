// There is at most one unsettled upstream per request. Never use the client
// trace, the usage row, or response contents as an idempotency key. Ownership
// moves to StreamCompletion when headers are returned, not to a global queue.
#[derive(Default)]
struct RequestPluginEvents {
    request_id: Option<uuid::Uuid>,
    bound: Option<crate::services::plugin_actions::AccountHooks>,
    pending: Option<Value>,
}

impl RequestPluginEvents {
    fn bind(&mut self, state: &ProxyAppState, credential: &SelectedCredential) {
        debug_assert!(self.pending.is_none());
        if state.access_scope.is_none() {
            self.bound = crate::services::plugin_actions::AccountHooks::bind(
                &credential.id,
                &credential.platform,
                &credential.config_json,
            );
        }
    }

    // Use the same outcome and bounded failure preview as the usage recorder.
    // Never pass the serialized log, request parameters or success body to JS.
    fn recorded(&mut self, metadata: &str) {
        if self.bound.is_none() {
            return;
        }
        let Ok(row) = serde_json::from_str::<Value>(metadata) else {
            return;
        };
        let Some(attempt) = row["attempt"].as_u64() else {
            return;
        };
        let status = row["status"].as_u64().and_then(|n| u16::try_from(n).ok());
        if row["success"] == true {
            self.pending = Some(
                json!({"phase":"account_event", "attempt":attempt, "status":status, "success":true}),
            );
        } else {
            self.failed(
                attempt as usize,
                status,
                row[ROUTE_PROXY_RESPONSE_BODY_KEY]
                    .as_str()
                    .map(str::as_bytes),
                row["error_message"].as_str(),
            );
        }
    }

    fn failed(
        &mut self,
        attempt: usize,
        status: Option<u16>,
        body: Option<&[u8]>,
        message: Option<&str>,
    ) {
        if self.bound.is_none() {
            return;
        }
        let body = body.map(|bytes| &bytes[..bytes.len().min(ROUTE_PROXY_RESPONSE_BODY_LIMIT)]);
        let mut event = plugin_failure_event(status, body, status.is_none(), "account_event");
        if event["message"].is_null() {
            event["message"] = json!(message);
        }
        event["attempt"] = json!(attempt);
        event["success"] = json!(false);
        self.pending = Some(event);
    }

    async fn flush(&mut self, state: &ProxyAppState, generation: u64) {
        let (Some(bound), Some(event)) = (self.bound.take(), self.pending.take()) else {
            return;
        };
        if state.access_scope.is_some() || state.active_attempts.generation() != generation {
            return;
        }
        let request = *self.request_id.get_or_insert_with(uuid::Uuid::new_v4);
        let changed = tokio::select! {
            biased;
            _ = state.active_attempts.cancelled(generation) => false,
            result = bound.dispatch(&state.pool, request, &event) => result,
        };
        if changed {
            state
                .activity
                .notify_status_change(bound.platform(), bound.account());
        }
    }
}
