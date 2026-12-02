//! Gemini native inbound protocol. Chat Completions is the canonical internal
//! representation; a Gemini client can therefore be served by any upstream
//! dialect through the existing Chat bridges.

use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiOperation {
    GenerateContent,
    StreamGenerateContent,
    Models,
    CountTokens,
}

/// Parse a versioned Gemini resource path. The model in the path is
/// authoritative; query strings and body aliases cannot override it.
pub fn gemini_model_endpoint(path: &str) -> Option<(String, GeminiOperation)> {
    let path = path.split('?').next().unwrap_or(path);
    let trimmed = path.trim_start_matches('/');
    let rest = trimmed
        .strip_prefix("v1beta/")
        .or_else(|| trimmed.strip_prefix("v1/"))
        .unwrap_or(trimmed);
    if rest == "models" || rest.is_empty() {
        return Some((String::new(), GeminiOperation::Models));
    }
    let rest = rest.strip_prefix("models/")?;
    if rest == "countTokens" {
        return Some((String::new(), GeminiOperation::CountTokens));
    }
    if rest.is_empty() || rest == "models" {
        return Some((String::new(), GeminiOperation::Models));
    }
    let (model, suffix) = rest.split_once(':').unwrap_or((rest, "generateContent"));
    let operation = match suffix {
        "generateContent" => GeminiOperation::GenerateContent,
        "streamGenerateContent" => GeminiOperation::StreamGenerateContent,
        "countTokens" => GeminiOperation::CountTokens,
        _ => return None,
    };
    (!model.is_empty()).then(|| (model.to_string(), operation))
}

fn text_of(part: &Value) -> Option<String> {
    part.get("text").and_then(Value::as_str).map(str::to_string)
}

fn chat_role(role: &str) -> &'static str {
    if role == "model" { "assistant" } else { "user" }
}

fn convert_part(part: &Value) -> Result<Value, String> {
    let object = part.as_object().ok_or("Gemini part must be an object")?;
    if let Some(text) = text_of(part) {
        return Ok(json!({"type": "text", "text": text}));
    }
    if let Some(inline) = object.get("inline_data").or_else(|| object.get("inlineData")) {
        let data = inline
            .get("data")
            .and_then(Value::as_str)
            .ok_or("inline image is missing data")?;
        let mime = inline
            .get("mime_type")
            .or_else(|| inline.get("mimeType"))
            .and_then(Value::as_str)
            .unwrap_or("application/octet-stream");
        return Ok(json!({
            "type": "image_url",
            "image_url": { "url": format!("data:{mime};base64,{data}") },
        }));
    }
    if object.contains_key("function_call") || object.contains_key("functionCall") {
        let call = object
            .get("function_call")
            .or_else(|| object.get("functionCall"))
            .unwrap();
        return Ok(json!({
            "type": "function_call",
            "id": call.get("name").and_then(Value::as_str).unwrap_or("call"),
            "function": {
                "name": call.get("name").and_then(Value::as_str).unwrap_or(""),
                "arguments": call.get("args").cloned().unwrap_or(json!({})),
            },
        }));
    }
    Err("unsupported Gemini part: only text, inline images and function calls are converted".to_string())
}

/// Convert a Gemini generateContent body to a Chat Completions request.
/// Native fields not represented in Chat are preserved under `gemini_native`.
pub fn gemini_request_to_chat(body: &[u8], model: &str) -> Result<Vec<u8>, String> {
    let value: Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let object = value.as_object().ok_or("Gemini body must be an object")?;
    let mut messages: Vec<Value> = Vec::new();
    if let Some(system) = object.get("system_instruction").or_else(|| object.get("systemInstruction")) {
        let text = system
            .get("parts")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(text_of)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .or_else(|| text_of(system))
            .unwrap_or_default();
        if !text.is_empty() {
            messages.push(json!({"role": "system", "content": text}));
        }
    }
    let contents = object
        .get("contents")
        .and_then(Value::as_array)
        .ok_or("Gemini body must contain contents")?;
    for entry in contents {
        let role = chat_role(entry.get("role").and_then(Value::as_str).unwrap_or("user"));
        let parts = entry
            .get("parts")
            .and_then(Value::as_array)
            .ok_or("Gemini content must contain parts")?;
        for part in parts {
            messages.push(json!({"role": role, "content": [convert_part(part)?]}));
        }
    }
    let generation = object.get("generationConfig").cloned().unwrap_or(json!({}));
    let mut chat = Map::new();
    chat.insert("model".into(), json!(model));
    chat.insert("messages".into(), Value::Array(messages));
    if let Some(temp) = generation.get("temperature") {
        chat.insert("temperature".into(), temp.clone());
    }
    if let Some(max) = generation.get("maxOutputTokens") {
        chat.insert("max_tokens".into(), max.clone());
    }
    if let Some(tools) = object
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|tools| tools.iter().find_map(|tool| tool.get("function_declarations").or_else(|| tool.get("functionDeclarations"))))
    {
        let empty = Vec::new();
        let functions: Vec<Value> = tools
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .map(|item| {
                json!({
                    "type": "function",
                    "function": {
                        "name": item.get("name").cloned().unwrap_or(json!("")),
                        "description": item.get("description").cloned().unwrap_or(json!("")),
                        "parameters": item.get("parameters").cloned().unwrap_or(json!({})),
                    },
                })
            })
            .collect();
        chat.insert("tools".into(), Value::Array(functions));
    }
    chat.insert("gemini_native".into(), json!({
        "generationConfig": generation,
        "unknown_fields": object.keys().filter(|key| !matches!(
            key.as_str(), "contents" | "system_instruction" | "systemInstruction"
                | "generationConfig" | "tools" | "tool_config" | "toolConfig"
        )).collect::<Vec<_>>(),
    }));
    serde_json::to_vec(&Value::Object(chat)).map_err(|error| error.to_string())
}

fn finish_reason(value: Option<&str>) -> &'static str {
    match value {
        Some("MAX_TOKENS") | Some("length") => "length",
        Some("SAFETY") | Some("RECITATION") => "content_filter",
        Some("STOP") | None => "stop",
        _ => "stop",
    }
}

/// Convert a Chat response (or SSE-aggregated body) to Gemini generateContent.
pub fn chat_response_to_gemini(body: &[u8]) -> Result<Vec<u8>, String> {
    let value: Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let choices = value
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("Chat response must contain choices")?;
    let candidates: Vec<Value> = choices
        .iter()
        .map(|choice| {
            let message = choice.get("message").cloned().unwrap_or(json!({}));
            let content = message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            json!({
                "content": {
                    "role": "model",
                    "parts": [{"text": content}],
                },
                "finishReason": finish_reason(choice.get("finish_reason").and_then(Value::as_str)),
            })
        })
        .collect();
    let usage = value.get("usage").cloned().unwrap_or(json!({}));
    let response = json!({
        "candidates": candidates,
        "usageMetadata": {
            "promptTokenCount": usage.get("prompt_tokens").cloned().unwrap_or(json!(0)),
            "candidatesTokenCount": usage.get("completion_tokens").cloned().unwrap_or(json!(0)),
            "totalTokenCount": usage.get("total_tokens").cloned().unwrap_or(json!(0)),
        },
    });
    serde_json::to_vec(&response).map_err(|error| error.to_string())
}

/// Stateful Chat-SSE → Gemini-SSE bridge. Each pushed Chat chunk yields one
/// Gemini SSE record; the terminal record carries finishReason and usage when
/// the upstream supplies them.
#[derive(Debug, Default)]
pub struct GeminiSseBridge {
    saw_finish: bool,
}

impl GeminiSseBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_value(&mut self, value: &Value) -> Result<Option<String>, String> {
        let text = value
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
            .unwrap_or("");
        let finish = value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str);
        let mut candidate = json!({
            "content": { "role": "model", "parts": [{ "text": text }] },
        });
        if let Some(reason) = finish {
            candidate["finishReason"] = json!(finish_reason(Some(reason)));
            self.saw_finish = true;
        }
        let mut payload = json!({ "candidates": [candidate] });
        if let Some(usage) = value.get("usage") {
            payload["usageMetadata"] = json!({
                "promptTokenCount": usage.get("prompt_tokens").cloned().unwrap_or(json!(0)),
                "candidatesTokenCount": usage.get("completion_tokens").cloned().unwrap_or(json!(0)),
                "totalTokenCount": usage.get("total_tokens").cloned().unwrap_or(json!(0)),
            });
        }
        Ok(Some(format!(
            "data: {}\n\n",
            serde_json::to_string(&payload).map_err(|error| error.to_string())?
        )))
    }

    pub fn finish(&mut self) -> Result<String, String> {
        if self.saw_finish {
            return Ok(String::new());
        }
        self.saw_finish = true;
        Ok(format!(
            "data: {}\n\n",
            serde_json::to_string(&json!({
                "candidates": [{"finishReason": "stop"}],
            }))
            .map_err(|error| error.to_string())?
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_inbound_path_and_version_parsing() {
        assert_eq!(
            gemini_model_endpoint("/v1beta/models/gemini-2.5-pro:generateContent"),
            Some(("gemini-2.5-pro".into(), GeminiOperation::GenerateContent)),
        );
        assert_eq!(
            gemini_model_endpoint("/v1/models/gemini-flash:streamGenerateContent"),
            Some(("gemini-flash".into(), GeminiOperation::StreamGenerateContent)),
        );
        assert_eq!(
            gemini_model_endpoint("/v1beta/models"),
            Some((String::new(), GeminiOperation::Models)),
        );
        assert_eq!(gemini_model_endpoint("/v1/models/m:unknown"), None);
    }

    #[test]
    fn gemini_inbound_system_text_and_tool_conversion() {
        let body = br#"{"system_instruction":{"parts":[{"text":"sys"}]},"contents":[{"role":"user","parts":[{"text":"hello"}]}],"generationConfig":{"temperature":0.2},"tools":[{"function_declarations":[{"name":"lookup","description":"d","parameters":{"type":"object"}}]}],"future_field":7}"#;
        let chat = gemini_request_to_chat(body, "path-model").unwrap();
        let value: Value = serde_json::from_slice(&chat).unwrap();
        assert_eq!(value["model"], "path-model");
        assert_eq!(value["messages"][0]["role"], "system");
        assert_eq!(value["messages"][1]["content"][0]["text"], "hello");
        assert_eq!(value["tools"][0]["function"]["name"], "lookup");
        assert_eq!(value["temperature"], 0.2);
        assert_eq!(value["gemini_native"]["unknown_fields"][0], "future_field");
    }

    #[test]
    fn gemini_inbound_rejects_unsupported_parts() {
        let body = br#"{"contents":[{"role":"user","parts":[{"file_data":{"uri":"x"}}]}]}"#;
        assert!(gemini_request_to_chat(body, "m").is_err());
    }

    #[test]
    fn gemini_inbound_stream_is_incremental() {
        let mut bridge = GeminiSseBridge::new();
        let first = bridge.push_value(&json!({
            "choices": [{"delta": {"content": "hel"}, "finish_reason": null}]
        })).unwrap().unwrap();
        assert_eq!(first, "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hel\"}],\"role\":\"model\"}}]}\n\n");
        let second = bridge.push_value(&json!({
            "choices": [{"delta": {"content": "lo"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 2, "completion_tokens": 1, "total_tokens": 3}
        })).unwrap().unwrap();
        assert!(second.contains("\"finishReason\":\"stop\""));
        assert!(second.contains("\"totalTokenCount\":3"));
        assert!(bridge.finish().unwrap().is_empty());
    }

    #[test]
    fn gateway_path_model_is_authoritative() {
        use crate::models::platform::{ApiDialect, PlatformId};
        let prepared = super::super::prepare_request(
            PlatformId::Gemini,
            ApiDialect::OpenAi,
            "/v1beta/models/path-model:generateContent?key=local",
            br#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#,
        )
        .unwrap();
        assert_eq!(prepared.kind, Some(super::super::ProtocolBridgeKind::GeminiToChat));
        let chat: Value = serde_json::from_slice(&prepared.body).unwrap();
        assert_eq!(chat["model"], "path-model");
        assert!(!prepared.upstream_query.is_some_and(|query| query.contains("key=")));
    }

    #[test]
    fn gemini_inbound_response_usage_and_finish_reason() {
        let chat = br#"{"choices":[{"message":{"role":"assistant","content":"hi"},"finish_reason":"length"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#;
        let gemini = chat_response_to_gemini(chat).unwrap();
        let value: Value = serde_json::from_slice(&gemini).unwrap();
        assert_eq!(value["candidates"][0]["content"]["parts"][0]["text"], "hi");
        assert_eq!(value["candidates"][0]["finishReason"], "length");
        assert_eq!(value["usageMetadata"]["promptTokenCount"], 3);
    }
}
