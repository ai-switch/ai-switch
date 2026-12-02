//! Rule-based in-process prompt masking. Deterministic placeholders let the
//! same value map to the same token for a whole request, and the reply is
//! restored from a per-request map that never enters logs or audit rows.

use crate::error::AppError;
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
        let flag = |key: &str, default: bool| {
            object.get(key).and_then(Value::as_bool).unwrap_or(default)
        };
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

pub fn mask_text_with_records(text: &str, rules: &PrivacyRules, records: &mut MaskRecords) -> String {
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
pub fn mask_body(body: &[u8], rules: &PrivacyRules) -> Result<(Vec<u8>, MaskRecords), serde_json::Error> {
    let value: Value = serde_json::from_slice(body)?;
    let mut records = HashMap::new();
    let masked = mask_value(value, rules, &mut records);
    Ok((serde_json::to_vec(&masked)?, records))
}

pub fn restore_placeholders(text: &str, records: &MaskRecords) -> String {
    let mut output = text.to_string();
    for (placeholder, original) in records {
        output = output.replace(placeholder, original);
    }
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
        if ch == '⟦' || pending[cursor..].starts_with("⟦PM_") {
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

/// Record only allowed metadata. `original` is never persisted.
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
    .bind(original.chars().take(2).collect::<String>())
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
            &PrivacyRules { mask_secrets: true, mask_emails: true, custom_words: vec![] },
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
        let rules = PrivacyRules { mask_secrets: false, mask_emails: false, custom_words: vec!["secret-word".into()] };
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
            &PrivacyRules { mask_secrets: true, mask_emails: true, custom_words: vec![] },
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
