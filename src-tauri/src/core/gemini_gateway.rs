//! Gemini gateway metadata endpoints: model listing and local countTokens.
//! Both stay local, keep authentication out of upstream queries, and never
//! forward Gemini-only query flags to non-Gemini upstreams.

use serde_json::{json, Value};

pub const GEMINI_QUERY_KEYS: &[&str] = &["key", "alt", "prettyPrint", "pp", "fields"];

/// Strip Gemini-only query flags before a request is forwarded upstream.
pub fn strip_gemini_query(query: Option<&str>) -> Option<String> {
    let query = query?.trim();
    if query.is_empty() {
        return None;
    }
    let kept: Vec<String> = query
        .split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            if GEMINI_QUERY_KEYS.contains(&key) {
                None
            } else {
                Some(format!("{key}={value}"))
            }
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

pub fn models_response(models: &[String]) -> Value {
    json!({
        "models": models.iter().map(|model| json!({
            "name": format!("models/{model}"),
            "displayName": model,
            "supportedGenerationMethods": ["generateContent", "countTokens"],
        })).collect::<Vec<_>>(),
    })
}

/// Local estimate only; marked as such and never sent to an upstream.
pub fn count_tokens_response(text: &str) -> Value {
    let estimate = text.chars().count().div_ceil(4);
    json!({ "totalTokens": estimate, "estimated": true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_gateway_no_secret_or_query_leak() {
        let stripped = strip_gemini_query(Some("key=synthetic&alt=json&model=hint&x=1"));
        assert_eq!(stripped.as_deref(), Some("model=hint&x=1"));
        assert!(strip_gemini_query(Some("key=synthetic")).is_none());
        assert!(strip_gemini_query(None).is_none());
    }

    #[test]
    fn gemini_gateway_models_and_count_tokens() {
        let models = models_response(&["gemini-flash".into()]);
        assert_eq!(models["models"][0]["name"], "models/gemini-flash");
        let tokens = count_tokens_response("abcdefghijklmnop");
        assert_eq!(tokens["totalTokens"], 4);
        assert_eq!(tokens["estimated"], true);
    }
}
