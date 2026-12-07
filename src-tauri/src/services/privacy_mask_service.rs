//! Rule-based in-process prompt masking. Deterministic placeholders let the
//! same value map to the same token for a whole request, and the reply is
//! restored from a per-request map that never enters logs or audit rows.

use crate::error::AppError;
use crate::services::pii_model::{decoder::ModelSpan, PiiModelManager};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;

static PLACEHOLDER_SALT: OnceLock<u64> = OnceLock::new();

fn placeholder_salt() -> u64 {
    *PLACEHOLDER_SALT.get_or_init(|| {
        let mut hasher = DefaultHasher::new();
        uuid::Uuid::new_v4().hash(&mut hasher);
        hasher.finish()
    })
}

#[derive(Debug, Clone)]
pub struct GlobalPrivacySettings {
    pub enabled: bool,
    pub rules: PrivacyRules,
    pub model: Option<std::sync::Arc<PiiModelManager>>,
}
impl Default for GlobalPrivacySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            rules: PrivacyRules::from_json(None),
            model: None,
        }
    }
}

/// Validate before saving; malformed JSON must not silently turn masking off.
pub fn validate_global_settings(
    settings: &crate::models::settings::AppSettings,
) -> Result<(), AppError> {
    let invalid = || AppError::Validation {
        code: "validation.privacy_rules",
        message: "Privacy rules must be a JSON object with valid rule values".into(),
        details: None,
        recoverable: true,
    };
    if let Some(raw) = settings.privacy_mask_rules_json.as_deref() {
        let value: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
        let object = value.as_object().ok_or_else(invalid)?;
        for key in ["mask_secrets", "mask_emails"] {
            if object.get(key).is_some_and(|v| !v.is_boolean()) {
                return Err(invalid());
            }
        }
        if let Some(words) = object.get("custom_words") {
            if !words
                .as_array()
                .is_some_and(|words| words.iter().all(Value::is_string))
            {
                return Err(invalid());
            }
        }
    }
    if !(50..=99).contains(&settings.pii_model_threshold_percent) {
        return Err(AppError::Validation {
            code: "validation.pii_model_threshold",
            message: "PII 识别置信度必须为 50–99 的整数".into(),
            details: None,
            recoverable: true,
        });
    }
    if let Some(mirror) = settings
        .pii_model_mirror_base_url
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let valid = url::Url::parse(mirror.trim()).is_ok_and(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });
        if !valid {
            return Err(AppError::Validation {
                code: "validation.pii_model_mirror",
                message: "模型镜像必须为不含凭据、查询或片段的 HTTP(S) 地址".into(),
                details: None,
                recoverable: true,
            });
        }
    }
    if settings.long_conversation_compact_window == 0 {
        return Err(AppError::Validation {
            code: "validation.compact_window",
            message: "Compact window must be a positive integer".into(),
            details: None,
            recoverable: true,
        });
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivacyRules {
    pub mask_secrets: bool,
    pub mask_emails: bool,
    pub custom_words: Vec<String>,
}

impl PrivacyRules {
    /// Unknown keys are ignored so a future setting cannot break an older file.
    pub fn from_json(value: Option<&str>) -> Self {
        let Some(value) = value else {
            return Self {
                mask_secrets: true,
                mask_emails: true,
                custom_words: Vec::new(),
            };
        };
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(value) else {
            return Self::default();
        };
        let flag =
            |key: &str, default: bool| object.get(key).and_then(Value::as_bool).unwrap_or(default);
        let custom_words = object
            .get("custom_words")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|word| !word.trim().is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            mask_secrets: flag("mask_secrets", true),
            mask_emails: flag("mask_emails", true),
            custom_words,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct PrivacyMaskAuditRow {
    pub occurred_at: String,
    pub platform: String,
    pub rule_kind: String,
    pub placeholder: String,
    pub direction: String,
    pub char_length: i64,
    pub prefix: String,
}

pub type MaskRecords = HashMap<String, String>;

pub fn placeholder_for(value: &str) -> String {
    let mut hasher = DefaultHasher::new();
    placeholder_salt().hash(&mut hasher);
    value.hash(&mut hasher);
    format!("⟦PM_{:016x}⟧", hasher.finish())
}

fn secret_at(bytes: &[u8], index: usize) -> Option<usize> {
    if bytes.get(index..index + 3)? != &b"sk-"[..] {
        return None;
    }
    let mut end = index + 3;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'-')
    {
        end += 1;
    }
    (end - index >= 16).then_some(end - index)
}

fn email_at(bytes: &[u8], index: usize) -> Option<usize> {
    let mut end = index;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || matches!(bytes[end], b'.' | b'_' | b'%' | b'+' | b'-'))
    {
        end += 1;
    }
    if end == index || bytes.get(end) != Some(&b'@') {
        return None;
    }
    let mut domain_end = end + 1;
    while domain_end < bytes.len()
        && (bytes[domain_end].is_ascii_alphanumeric()
            || bytes[domain_end] == b'.'
            || bytes[domain_end] == b'-')
    {
        domain_end += 1;
    }
    let domain = &bytes[end + 1..domain_end];
    let has_dot = domain.contains(&b'.');
    let has_tld = domain
        .iter()
        .rev()
        .take_while(|byte| byte.is_ascii_alphabetic())
        .count()
        >= 2;
    (has_dot && has_tld).then_some(domain_end - index)
}

pub fn mask_text_with_records(
    text: &str,
    rules: &PrivacyRules,
    records: &mut MaskRecords,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        let span = if rules.mask_secrets {
            secret_at(bytes, index)
        } else {
            None
        }
        .or_else(|| {
            (rules.mask_emails && bytes[index].is_ascii_alphanumeric())
                .then(|| email_at(bytes, index))
                .flatten()
        });
        if let Some(length) = span {
            let original = &text[index..index + length];
            let placeholder = placeholder_for(original);
            records
                .entry(placeholder.clone())
                .or_insert_with(|| original.to_string());
            output.push_str(&placeholder);
            index += length;
            continue;
        }
        let ch = text[index..].chars().next().expect("non-empty suffix");
        output.push(ch);
        index += ch.len_utf8();
    }
    for word in &rules.custom_words {
        if word.is_empty() || !output.contains(word) {
            continue;
        }
        let placeholder = placeholder_for(word);
        records
            .entry(placeholder.clone())
            .or_insert_with(|| word.clone());
        output = output.replace(word, &placeholder);
    }
    output
}

pub fn mask_text(text: &str, rules: &PrivacyRules) -> String {
    let mut records = HashMap::new();
    mask_text_with_records(text, rules, &mut records)
}

fn mask_value(value: Value, rules: &PrivacyRules, records: &mut MaskRecords) -> Value {
    match value {
        Value::String(text) => Value::String(mask_text_with_records(&text, rules, records)),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| mask_value(item, rules, records))
                .collect(),
        ),
        Value::Object(entries) => Value::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key, mask_value(value, rules, records)))
                .collect(),
        ),
        other => other,
    }
}

/// Mask every string in a JSON request body. Invalid JSON is left untouched
/// rather than silently rewritten.
pub fn mask_body(
    body: &[u8],
    rules: &PrivacyRules,
) -> Result<(Vec<u8>, MaskRecords), serde_json::Error> {
    let value: Value = serde_json::from_slice(body)?;
    let mut records = HashMap::new();
    let masked = mask_value(value, rules, &mut records);
    Ok((serde_json::to_vec(&masked)?, records))
}

/// Spans always refer to the original text. Never apply a later offset to
/// an already-replaced buffer, or run custom-word rules over placeholders.
pub fn mask_text_with_spans(
    text: &str,
    rules: &PrivacyRules,
    spans: &[ModelSpan],
    records: &mut MaskRecords,
) -> String {
    mask_text_with_labels(text, rules, spans, records, &mut HashMap::new())
}

fn mask_text_with_labels(
    text: &str,
    rules: &PrivacyRules,
    spans: &[ModelSpan],
    records: &mut MaskRecords,
    labels: &mut HashMap<String, String>,
) -> String {
    // Discover every protection range in ORIGINAL coordinates. Splitting first
    // would prevent rules that straddle a model boundary from matching.
    let mut ranges: Vec<(usize, usize, Vec<String>)> = spans
        .iter()
        .filter(|span| span.start < span.end && text.get(span.start..span.end).is_some())
        .map(|span| (span.start, span.end, vec![span.label.clone()]))
        .collect();
    let mut index = 0;
    while index < text.len() {
        let length = rules
            .mask_secrets
            .then(|| secret_at(text.as_bytes(), index))
            .flatten()
            .or_else(|| {
                rules
                    .mask_emails
                    .then(|| email_at(text.as_bytes(), index))
                    .flatten()
            });
        if let Some(length) = length {
            ranges.push((index, index + length, Vec::new()));
            index += length;
        } else {
            index += text[index..].chars().next().unwrap().len_utf8();
        }
    }
    for word in rules.custom_words.iter().filter(|word| !word.is_empty()) {
        ranges.extend(
            text.match_indices(word)
                .map(|(start, _)| (start, start + word.len(), Vec::new())),
        );
    }
    ranges.sort_by_key(|range| (range.0, range.1));
    let mut merged: Vec<(usize, usize, Vec<String>)> = Vec::new();
    for (start, end, model_labels) in ranges {
        if let Some(last) = merged.last_mut().filter(|last| start < last.1) {
            last.1 = last.1.max(end);
            last.2.extend(model_labels);
        } else {
            merged.push((start, end, model_labels));
        }
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    for (start, end, mut model_labels) in merged {
        output.push_str(&text[cursor..start]);
        let original = &text[start..end];
        let placeholder = placeholder_for(original);
        records
            .entry(placeholder.clone())
            .or_insert_with(|| original.into());
        if !model_labels.is_empty() {
            model_labels.sort();
            model_labels.dedup();
            // Preserve model provenance on the FINAL placeholder, including
            // unioned rule ranges, so audit never stores a PII name prefix.
            labels.insert(placeholder.clone(), model_labels.join("+"));
        }
        output.push_str(&placeholder);
        cursor = end;
    }
    output.push_str(&text[cursor..]);
    output
}

fn pointer_key(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
pub fn collect_json_strings(body: &[u8]) -> Result<Vec<(String, String)>, serde_json::Error> {
    fn collect(value: Value, path: String, output: &mut Vec<(String, String)>) {
        match value {
            Value::String(text) => output.push((path, text)),
            Value::Array(items) => {
                for (index, item) in items.into_iter().enumerate() {
                    collect(item, format!("{path}/{index}"), output);
                }
            }
            Value::Object(items) => {
                for (key, item) in items {
                    collect(item, format!("{path}/{}", pointer_key(&key)), output);
                }
            }
            _ => {}
        }
    }
    let mut output = Vec::new();
    collect(serde_json::from_slice(body)?, String::new(), &mut output);
    Ok(output)
}

pub fn mask_body_with_detector<F>(
    body: &[u8],
    rules: &PrivacyRules,
    detector: F,
) -> Result<(Vec<u8>, MaskRecords, HashMap<String, String>), serde_json::Error>
where
    F: Fn(&str, &str) -> Vec<ModelSpan>,
{
    fn mask<F>(
        value: Value,
        path: String,
        rules: &PrivacyRules,
        detector: &F,
        records: &mut MaskRecords,
        labels: &mut HashMap<String, String>,
    ) -> Value
    where
        F: Fn(&str, &str) -> Vec<ModelSpan>,
    {
        match value {
            Value::String(text) => {
                let spans = detector(&path, &text);
                let masked = mask_text_with_labels(&text, rules, &spans, records, labels);
                Value::String(masked)
            }
            Value::Array(items) => Value::Array(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(index, item)| {
                        mask(
                            item,
                            format!("{path}/{index}"),
                            rules,
                            detector,
                            records,
                            labels,
                        )
                    })
                    .collect(),
            ),
            Value::Object(items) => Value::Object(
                items
                    .into_iter()
                    .map(|(key, item)| {
                        let child = format!("{path}/{}", pointer_key(&key));
                        (key, mask(item, child, rules, detector, records, labels))
                    })
                    .collect(),
            ),
            other => other,
        }
    }
    let mut records = MaskRecords::new();
    let mut labels = HashMap::new();
    let value = mask(
        serde_json::from_slice(body)?,
        String::new(),
        rules,
        &detector,
        &mut records,
        &mut labels,
    );
    Ok((serde_json::to_vec(&value)?, records, labels))
}

pub fn restore_placeholders(text: &str, records: &MaskRecords) -> String {
    let mut pending = String::new();
    let mut output = restore_placeholders_stream(&mut pending, text, records);
    output.push_str(&pending);
    output
}

/// Streaming restoration: hold a trailing partial placeholder until the next
/// chunk completes it. A complete placeholder is always restored atomically.
pub fn restore_placeholders_stream(
    pending: &mut String,
    chunk: &str,
    records: &MaskRecords,
) -> String {
    pending.push_str(chunk);
    let mut output = String::new();
    let mut cursor = 0usize;
    let bytes = pending.as_bytes();
    while cursor < bytes.len() {
        let mut matched = None;
        for placeholder in records.keys() {
            if pending[cursor..].starts_with(placeholder) {
                matched = Some(placeholder.len());
                break;
            }
        }
        if let Some(length) = matched {
            let placeholder = pending[cursor..cursor + length].to_string();
            if let Some(original) = records.get(&placeholder) {
                output.push_str(original);
            }
            cursor += length;
            continue;
        }
        let ch = pending[cursor..].chars().next().expect("non-empty suffix");
        // Only hold a REAL prefix of a known token. An arbitrary opening
        // bracket is user text, not permission to retain the rest of a stream.
        if records
            .keys()
            .any(|token| token.starts_with(&pending[cursor..]))
        {
            break;
        }
        output.push(ch);
        cursor += ch.len_utf8();
    }
    *pending = pending[cursor..].to_string();
    output
}

pub async fn privacy_mask_insights(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<PrivacyMaskAuditRow>, AppError> {
    sqlx::query_as::<_, PrivacyMaskAuditRow>(
        "SELECT occurred_at, platform, rule_kind, placeholder, direction, char_length, prefix
         FROM privacy_mask_audit ORDER BY occurred_at DESC, rowid DESC LIMIT ?",
    )
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await
    .map_err(|error| AppError::Database {
        code: "database.privacy_mask_insights",
        message: "Could not read masking audit".to_string(),
        details: Some(error.to_string()),
        recoverable: true,
    })
}

/// Model detections persist metadata only; rule audits retain their legacy prefix.
pub async fn record_mask_audit(
    pool: &SqlitePool,
    platform: &str,
    rule_kind: &str,
    placeholder: &str,
    direction: &str,
    original: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO privacy_mask_audit (id, occurred_at, platform, rule_kind, placeholder, direction, char_length, prefix)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .bind(platform)
    .bind(rule_kind)
    .bind(placeholder)
    .bind(direction)
    .bind(original.chars().count() as i64)
    .bind(if rule_kind.starts_with("model:") { String::new() } else { original.chars().take(2).collect::<String>() })
    .execute(pool)
    .await
    .map_err(|error| AppError::Database {
        code: "database.privacy_mask_audit",
        message: "Could not record masking audit".to_string(),
        details: Some(error.to_string()),
        recoverable: true,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_stream_placeholder_split_is_restored() {
        let mut records = MaskRecords::new();
        let masked = mask_text_with_records(
            "token sk-synthetic-abcdefgh and mail user@example.test",
            &PrivacyRules {
                mask_secrets: true,
                mask_emails: true,
                custom_words: vec![],
            },
            &mut records,
        );
        let split = masked.find('⟧').unwrap() + '⟧'.len_utf8();
        let first = &masked[..split];
        let second = &masked[split..];
        let mut pending = String::new();
        let mut output = restore_placeholders_stream(&mut pending, first, &records);
        output.push_str(&restore_placeholders_stream(&mut pending, second, &records));
        assert!(output.contains("sk-synthetic-abcdefgh"));
        assert!(output.contains("user@example.test"));
        assert!(pending.is_empty());
    }

    #[test]
    fn privacy_model_failure_obeys_configured_policy() {
        let rules = PrivacyRules {
            mask_secrets: false,
            mask_emails: false,
            custom_words: vec!["secret-word".into()],
        };
        let text = "sk-synthetic-abcdefgh user@example.test secret-word";
        let masked = mask_text(text, &rules);
        assert!(masked.contains("sk-synthetic-abcdefgh"));
        assert!(masked.contains("user@example.test"));
        assert!(!masked.contains("secret-word"));
    }

    #[tokio::test]
    async fn privacy_audit_excludes_original_values() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        let mut records = MaskRecords::new();
        let masked = mask_text_with_records(
            "sk-synthetic-abcdefgh user@example.test",
            &PrivacyRules {
                mask_secrets: true,
                mask_emails: true,
                custom_words: vec![],
            },
            &mut records,
        );
        for (placeholder, original) in &records {
            record_mask_audit(&pool, "claude", "rule", placeholder, "outbound", original)
                .await
                .unwrap();
        }
        let rows = privacy_mask_insights(&pool, 50).await.unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(!row.placeholder.contains("sk-synthetic-abcdefgh"));
            assert!(!row.prefix.contains("user@example.test"));
            assert!(row.char_length > 0);
        }
        assert!(masked.contains("⟦PM_"));
    }
}

#[cfg(test)]
mod pii_mask_regressions {
    use super::*;
    use crate::services::pii_model::decoder::ModelSpan;
    #[test]
    fn model_spans_and_rules_share_restorable_placeholders_and_audit_labels() {
        let text = "张三 与 a@b.com";
        let body =
            serde_json::to_vec(&serde_json::json!({"a/b":{"~key":[text]},"stream":true})).unwrap();
        let strings = collect_json_strings(&body).unwrap();
        assert_eq!(strings, vec![("/a~1b/~0key/0".into(), text.into())]);
        let (masked, records, labels) =
            mask_body_with_detector(&body, &PrivacyRules::from_json(None), |path, _text| {
                if path == "/a~1b/~0key/0" {
                    vec![ModelSpan {
                        start: 0,
                        end: 6,
                        label: "NAME".into(),
                        score: 0.99,
                    }]
                } else {
                    vec![]
                }
            })
            .unwrap();
        let value: Value = serde_json::from_slice(&masked).unwrap();
        let content = value["a/b"]["~key"][0].as_str().unwrap();
        assert!(!content.contains("张三"));
        assert!(!content.contains("a@b.com"));
        assert_eq!(records.len(), 2);
        assert_eq!(restore_placeholders(content, &records), text);
        assert_eq!(labels[&placeholder_for("张三")], "NAME");
        assert_eq!(value["stream"], true);
    }
    #[test]
    fn malformed_model_offsets_never_panic_or_mask_another_byte_range() {
        let text = "😀张三";
        let mut records = MaskRecords::new();
        let spans = vec![
            ModelSpan {
                start: 1,
                end: 5,
                label: "NAME".into(),
                score: 0.99,
            },
            ModelSpan {
                start: 4,
                end: 100,
                label: "NAME".into(),
                score: 0.99,
            },
        ];
        assert_eq!(
            mask_text_with_spans(text, &PrivacyRules::default(), &spans, &mut records),
            text
        );
        assert!(records.is_empty());
    }
}

#[cfg(test)]
mod pii_audit_regression {
    use super::*;
    #[tokio::test]
    async fn pii_audit_does_not_persist_a_short_persons_full_name_as_a_prefix() {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        record_mask_audit(
            &pool,
            "codex",
            "model:NAME",
            "placeholder",
            "outbound",
            "张三",
        )
        .await
        .unwrap();
        let rows = privacy_mask_insights(&pool, 50).await.unwrap();
        assert_eq!(rows[0].char_length, 2);
        assert!(
            rows[0].prefix.is_empty(),
            "PII model audit must not persist source text, even a prefix"
        );
    }
}

#[cfg(test)]
mod final_overlap_regressions {
    use super::*;
    #[test]
    fn pii_model_overlap_never_reduces_rule_protection() {
        for text in [
            "hello 张三 world",
            "sk-synthetic-abcdefgh",
            "person@example.test",
        ] {
            let rules = PrivacyRules {
                mask_secrets: true,
                mask_emails: true,
                custom_words: vec![text.into()],
            };
            let spans = [ModelSpan {
                start: 0,
                end: 5,
                label: "NAME".into(),
                score: 0.99,
            }];
            let mut records = MaskRecords::new();
            let masked = mask_text_with_spans(text, &rules, &spans, &mut records);
            assert!(
                records.values().any(|original| original == text),
                "model overlap weakened protection"
            );
            assert_eq!(restore_placeholders(&masked, &records), text);
        }
    }
}

#[cfg(test)]
mod final_bounded_restore_regressions {
    use super::*;
    #[test]
    fn pii_stream_holds_only_a_known_token_prefix_and_does_not_recursively_restore_source() {
        let records = MaskRecords::from([
            ("⟦PM_123456⟧".into(), "⟦PM_abcdef⟧".into()),
            ("⟦PM_abcdef⟧".into(), "literal".into()),
        ]);
        let mut pending = String::new();
        let source = "plain ⟦not-a-token ".repeat(1000);
        assert_eq!(
            restore_placeholders_stream(&mut pending, &source, &records),
            source
        );
        assert!(pending.is_empty());
        assert_eq!(
            restore_placeholders_stream(&mut pending, "⟦PM_123456⟧", &records),
            "⟦PM_abcdef⟧"
        );
    }
    #[test]
    fn pii_overlap_union_retains_model_audit_provenance() {
        let text = "hello 张三 world";
        let body = serde_json::to_vec(&serde_json::json!({"input":text})).unwrap();
        let rules = PrivacyRules {
            custom_words: vec![text.into()],
            ..Default::default()
        };
        let (masked, records, labels) = mask_body_with_detector(&body, &rules, |_, _| {
            vec![ModelSpan {
                start: 6,
                end: 12,
                label: "NAME".into(),
                score: 0.99,
            }]
        })
        .unwrap();
        let key = placeholder_for(text);
        assert_eq!(labels.get(&key).map(String::as_str), Some("NAME"));
        assert_eq!(records.len(), 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&masked).unwrap()["input"],
            key
        );
    }
}
