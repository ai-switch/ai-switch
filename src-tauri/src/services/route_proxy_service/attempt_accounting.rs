// Accounting belongs to an actual upstream request, not to the synthesized
// client response. The main observer still owns continuation state/budgets and
// the existing original-account health policy.
struct StreamAttemptAccounting {
    credential: SelectedCredential,
    attempt: usize,
    target_url: String,
    status: StatusCode,
    started_at: Instant,
    upstream_model: Option<String>,
    upstream_request: Vec<u8>,
    upstream_headers: HeaderMap,
    observer: StreamObserver,
}

impl StreamCompletion {
    fn observe_upstream(&mut self, chunk: &[u8], continuing: bool) {
        if let Some(accounting) = self.accounting.as_mut() {
            accounting.observer.observe(chunk);
        }
        if continuing {
            self.observer.observe_continuation(chunk);
        } else {
            self.observer.observe(chunk);
        }
    }
    fn mark_stream_failed(&mut self) {
        self.observer.mark_stream_failed();
        if let Some(accounting) = self.accounting.as_mut() {
            accounting.observer.mark_stream_failed();
        }
    }
    fn mark_completed(&mut self) {
        self.observer.mark_completed();
        if let Some(accounting) = self.accounting.as_mut() {
            accounting.observer.mark_completed();
        }
    }
    async fn settle_attempt(&mut self) {
        // Taking BOTH owners before awaiting makes EOF/continuation/drop unable
        // to settle an attempt twice. Dropped clients have already cleared the
        // live guard, so late persistence cannot create a charge animation.
        let Some(accounting) = self.accounting.take() else {
            return;
        };
        let active_attempt = self.active_attempt.take();
        let preview = accounting.observer.preview().to_vec();
        let outcome = accounting.observer.finish();
        let truncated = outcome.disconnected_before_completion;
        let error_message = truncated.then(|| {
            outcome
                .failure
                .as_ref()
                .map(|failure| failure.message.clone())
                .unwrap_or_else(|| STREAM_DISCONNECTED_FAILURE_MESSAGE.to_string())
        });
        let mut usage = outcome.usage;
        let model = outcome
            .response_model
            .or(accounting.upstream_model.clone())
            .or(self.requested_model.clone());
        apply_estimated_price(&mut usage, model.as_deref());
        let metadata = route_proxy_request_metadata(
            accounting.attempt,
            &self.platform,
            self.client_key.as_deref(),
            &accounting.credential,
            &self.path,
            Some(&accounting.target_url),
            Some(accounting.status.as_u16()),
            !truncated,
            self.trace_id.as_deref(),
            accounting.started_at,
            error_message.as_deref(),
            self.requested_model.as_deref(),
            accounting.upstream_model.as_deref(),
            Some(&preview),
        );
        self.plugin_events.recorded(&metadata);
        let recorded = insert_route_credential_request_event(
            &self.state,
            &accounting.credential.id,
            &metadata,
            &usage,
            crate::services::upstream_response_id::extract_upstream_response_id(&preview)
                .as_deref(),
        )
        .await
        .is_ok();
        if let Some(guard) = active_attempt {
            guard.finish_with_charge(
                recorded
                    .then(|| RecordedCharge::from_usage(&usage))
                    .flatten(),
            );
        }
        emit_live_log(
            &self.state,
            &self.platform,
            self.client_key.as_deref(),
            &accounting.credential,
            accounting.attempt,
            &self.path,
            Some(&accounting.target_url),
            Some(&accounting.upstream_headers),
            Some(accounting.status.as_u16()),
            !truncated,
            self.trace_id.as_deref(),
            accounting.started_at,
            error_message.as_deref(),
            self.requested_model.as_deref(),
            accounting.upstream_model.as_deref(),
            self.bridge_name.as_deref(),
            Some(&self.client_request),
            Some(&accounting.upstream_request),
            Some(self.audio_raw_preview.as_deref().unwrap_or(&preview)),
            Some(&preview),
            Some(outcome.reasoning_deltas),
        );
    }
}
