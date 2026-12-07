// Request-local restoration shared by the initial response and its continuations.
// Only bounded prefixes of known placeholders are held, independently per output.
#[derive(Clone, Default)]
struct PrivacyRestoreContext(
    Arc<std::sync::RwLock<crate::services::privacy_mask_service::MaskRecords>>,
);

impl From<crate::services::privacy_mask_service::MaskRecords> for PrivacyRestoreContext {
    fn from(records: crate::services::privacy_mask_service::MaskRecords) -> Self {
        Self(Arc::new(std::sync::RwLock::new(records)))
    }
}
impl PrivacyRestoreContext {
    fn is_empty(&self) -> bool {
        self.0.read().unwrap_or_else(|p| p.into_inner()).is_empty()
    }
    fn extend(&self, records: crate::services::privacy_mask_service::MaskRecords) {
        self.0
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .extend(records);
    }
}

fn restore_privacy_value(
    value: &mut Value,
    records: &crate::services::privacy_mask_service::MaskRecords,
) {
    match value {
        Value::String(text) => {
            *text = crate::services::privacy_mask_service::restore_placeholders(text, records)
        }
        Value::Array(items) => {
            for item in items {
                restore_privacy_value(item, records);
            }
        }
        Value::Object(items) => {
            for item in items.values_mut() {
                restore_privacy_value(item, records);
            }
        }
        _ => {}
    }
}

fn encode_privacy_sse(block: &str, value: &Value) -> String {
    let mut output = String::new();
    let mut emitted = false;
    for line in block.lines().filter(|line| !line.is_empty()) {
        if line.starts_with("data:") {
            if !emitted {
                output.push_str(&format!("data: {value}\n"));
                emitted = true;
            }
        } else {
            output.push_str(line);
            output.push('\n');
        }
    }
    if !emitted {
        output.push_str(&format!("data: {value}\n"));
    }
    output.push('\n');
    output
}

struct PrivacyDelta {
    key: String,
    pointer: String,
    template: Value,
    template_pointer: String,
}

/// Explicitly select incremental text/arguments, never concatenate unrelated
/// JSON strings (IDs, models, completed snapshots, different choices/items).
fn privacy_delta_fields(event: &Value) -> Vec<PrivacyDelta> {
    let kind = event["type"].as_str().unwrap_or_default();
    let mut fields = Vec::new();
    if kind.starts_with("response.") && kind.ends_with(".delta") && event["delta"].is_string() {
        let mut template = serde_json::Map::new();
        for key in [
            "type",
            "item_id",
            "output_index",
            "content_index",
            "summary_index",
            "sequence_number",
        ] {
            if let Some(value) = event.get(key) {
                template.insert(key.into(), value.clone());
            }
        }
        template.insert("delta".into(), Value::String(String::new()));
        fields.push(PrivacyDelta {
            key: format!(
                "responses:{kind}:{}:{}:{}",
                event
                    .get("item_id")
                    .cloned()
                    .unwrap_or_else(|| json!(event["output_index"].as_u64().unwrap_or(0))),
                event["content_index"].as_u64().unwrap_or(0),
                event["summary_index"].as_u64().unwrap_or(0)
            ),
            pointer: "/delta".into(),
            template: Value::Object(template),
            template_pointer: "/delta".into(),
        });
    } else if kind == "content_block_delta" {
        for field in ["text", "thinking", "partial_json"] {
            if event["delta"][field].is_string() {
                fields.push(PrivacyDelta {
                    key: format!("claude:{}:{field}", event["index"]), pointer: format!("/delta/{field}"),
                    template: json!({"type":kind,"index":event["index"],"delta":{"type":event["delta"]["type"],field:""}}),
                    template_pointer: format!("/delta/{field}"),
                });
            }
        }
    }
    if let Some(choices) = event["choices"].as_array() {
        for (i, choice) in choices.iter().enumerate() {
            let index = choice["index"].as_u64().unwrap_or(i as u64);
            for field in ["content", "reasoning_content", "reasoning", "refusal"] {
                if choice["delta"][field].is_string() {
                    let mut template = json!({"choices":[{"index":index,"delta":{field:""},"finish_reason":null}]});
                    for key in ["id", "object", "model", "created"] {
                        if let Some(value) = event.get(key) {
                            template[key] = value.clone();
                        }
                    }
                    fields.push(PrivacyDelta {
                        key: format!("chat:{index}:{field}"),
                        pointer: format!("/choices/{i}/delta/{field}"),
                        template,
                        template_pointer: format!("/choices/0/delta/{field}"),
                    });
                }
            }
            if let Some(tools) = choice["delta"]["tool_calls"].as_array() {
                for (j, tool) in tools.iter().enumerate() {
                    if tool["function"]["arguments"].is_string() {
                        let tool_index = tool["index"].as_u64().unwrap_or(j as u64);
                        let mut template = json!({"choices":[{"index":index,"delta":{"tool_calls":[{"index":tool_index,"function":{"arguments":""}}]},"finish_reason":null}]});
                        for key in ["id", "object", "model", "created"] {
                            if let Some(value) = event.get(key) {
                                template[key] = value.clone();
                            }
                        }
                        fields.push(PrivacyDelta {
                            key: format!("chat:{index}:tool:{tool_index}"),
                            pointer: format!(
                                "/choices/{i}/delta/tool_calls/{j}/function/arguments"
                            ),
                            template,
                            template_pointer: "/choices/0/delta/tool_calls/0/function/arguments"
                                .into(),
                        });
                    }
                }
            }
            if choice
                .pointer("/delta/function_call/arguments")
                .is_some_and(Value::is_string)
            {
                fields.push(PrivacyDelta {key:format!("chat:{index}:function"),pointer:format!("/choices/{i}/delta/function_call/arguments"),
                    template:json!({"choices":[{"index":index,"delta":{"function_call":{"arguments":""}},"finish_reason":null}]}),
                    template_pointer:"/choices/0/delta/function_call/arguments".into()});
            }
        }
    }
    fields
}

// A terminal marker closes its OWN output only; a final chat chunk may
// carry both content and finish_reason, so process its content before flushing.
fn privacy_channel_closes(event: &Value, template: &Value) -> bool {
    let kind = event["type"].as_str().unwrap_or_default();
    if kind == "content_block_stop" {
        return template["type"] == "content_block_delta" && template["index"] == event["index"];
    }
    if kind.starts_with("response.") && kind.ends_with(".done") {
        let item = event.get("item_id").or_else(|| event.pointer("/item/id"));
        let same_item = match (item, template.get("item_id")) {
            (Some(left), Some(right)) => left == right,
            _ => {
                event["output_index"].as_u64().unwrap_or(0)
                    == template["output_index"].as_u64().unwrap_or(0)
            }
        };
        if !same_item
            || !template["type"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("response."))
        {
            return false;
        }
        if kind == "response.output_item.done" {
            return true;
        }
        let same_content = event["content_index"].as_u64().unwrap_or(0)
            == template["content_index"].as_u64().unwrap_or(0)
            && event["summary_index"].as_u64().unwrap_or(0)
                == template["summary_index"].as_u64().unwrap_or(0);
        same_content
            && (kind == "response.content_part.done"
                || template["type"] == format!("{}.delta", kind.trim_end_matches(".done")))
    } else {
        let Some(index) = template.pointer("/choices/0/index").and_then(Value::as_u64) else {
            return false;
        };
        event["choices"].as_array().is_some_and(|choices| {
            choices.iter().enumerate().any(|(i, choice)| {
                choice["index"].as_u64().unwrap_or(i as u64) == index
                    && choice
                        .get("finish_reason")
                        .is_some_and(|reason| !reason.is_null())
            })
        })
    }
}

struct PendingPrivacyDelta {
    suffix: String,
    template: Value,
    pointer: String,
    order: u64,
}
struct PrivacySseRestorer {
    records: PrivacyRestoreContext,
    pending: BTreeMap<String, PendingPrivacyDelta>,
    next_order: u64,
    last_sequence: Option<u64>,
}
impl PrivacySseRestorer {
    const MAX_CHANNELS: usize = 128;
    fn new(records: PrivacyRestoreContext) -> Self {
        Self {
            records,
            pending: BTreeMap::new(),
            next_order: 0,
            last_sequence: None,
        }
    }
    fn encode(&mut self, block: &str, mut event: Value) -> String {
        if let Some(sequence) = event["sequence_number"].as_u64() {
            let sequence = self
                .last_sequence
                .map_or(sequence, |last| sequence.max(last.saturating_add(1)));
            event["sequence_number"] = json!(sequence);
            self.last_sequence = Some(sequence);
        }
        encode_privacy_sse(block, &event)
    }
    fn flush_keys(&mut self, keys: Vec<String>) -> String {
        let mut tails: Vec<_> = keys
            .into_iter()
            .filter_map(|key| self.pending.remove(&key))
            .collect();
        tails.sort_by_key(|tail| tail.order);
        let mut output = String::new();
        for mut tail in tails {
            if let Some(value) = tail.template.pointer_mut(&tail.pointer) {
                *value = Value::String(tail.suffix);
            }
            let block = if tail.template["type"].as_str() == Some("content_block_delta") {
                "event: content_block_delta\n\n"
            } else {
                ""
            };
            output.push_str(&self.encode(block, tail.template));
        }
        output
    }
    fn finish(&mut self) -> String {
        self.flush_keys(self.pending.keys().cloned().collect())
    }
    fn rewrite(&mut self, block: &str) -> String {
        if self.records.is_empty() {
            return block.into();
        }
        let payload = block
            .lines()
            .filter_map(|line| line.strip_prefix("data:").map(str::trim_start))
            .collect::<Vec<_>>()
            .join("\n");
        if payload.trim() == "[DONE]" {
            let mut out = self.finish();
            out.push_str(block);
            return out;
        }
        let named_error = block.lines().any(|line| {
            line.strip_prefix("event:")
                .is_some_and(|event| event.trim() == "error")
        });
        let Ok(mut event) = serde_json::from_str::<Value>(&payload) else {
            let mut output = if named_error {
                self.finish()
            } else {
                String::new()
            };
            output.push_str(block);
            return output;
        };
        let kind = event["type"].as_str().unwrap_or_default().to_owned();
        let terminal = matches!(
            kind.as_str(),
            "response.completed"
                | "response.failed"
                | "response.incomplete"
                | "error"
                | "message_stop"
                | "message_error"
        ) || named_error
            || event.get("error").is_some_and(|error| !error.is_null());
        let mut output = String::new();
        let closing: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, tail)| privacy_channel_closes(&event, &tail.template))
            .map(|(key, _)| key.clone())
            .collect();
        let fields = privacy_delta_fields(&event);
        let mut restored = Vec::new();
        // Lock only for synchronous string work; never retain it across await.
        let context = self.records.clone();
        let records = context.0.read().unwrap_or_else(|p| p.into_inner());
        for field in fields {
            let closes = terminal || privacy_channel_closes(&event, &field.template);
            let text = event
                .pointer_mut(&field.pointer)
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            let mut suffix = self
                .pending
                .remove(&field.key)
                .map(|pending| pending.suffix)
                .unwrap_or_default();
            let mut text = crate::services::privacy_mask_service::restore_placeholders_stream(
                &mut suffix,
                &text,
                &records,
            );
            if closes {
                text.push_str(&suffix);
                suffix.clear();
            }
            // Remove incremental fields during generic restoration, then put
            // their already-restored text back (source text is never recursive).
            if let Some(value) = event.pointer_mut(&field.pointer) {
                *value = Value::Null;
            }
            restored.push((field.pointer, text));
            if !suffix.is_empty() {
                if self.pending.len() >= Self::MAX_CHANNELS {
                    if let Some(key) = self
                        .pending
                        .iter()
                        .min_by_key(|(_, tail)| tail.order)
                        .map(|(key, _)| key.clone())
                    {
                        output.push_str(&self.flush_keys(vec![key]));
                    }
                }
                self.pending.insert(
                    field.key,
                    PendingPrivacyDelta {
                        suffix,
                        template: field.template,
                        pointer: field.template_pointer,
                        order: self.next_order,
                    },
                );
                self.next_order = self.next_order.saturating_add(1);
            }
        }
        restore_privacy_value(&mut event, &records);
        drop(records);
        for (pointer, text) in restored {
            if let Some(value) = event.pointer_mut(&pointer) {
                *value = Value::String(text);
            }
        }
        // Content-bearing terminal deltas have already consumed their tails.
        // Flush any remaining channels BEFORE emitting the terminal marker.
        output.push_str(&if terminal {
            self.finish()
        } else {
            self.flush_keys(closing)
        });
        output.push_str(&self.encode(block, event));
        output
    }
}
