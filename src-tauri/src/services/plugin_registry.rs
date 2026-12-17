//! Read-only community index. Unlike plugin.json, this can never contribute
//! executable code, settings, hosts, or providers to the user's accounts.
use crate::error::AppError;
use crate::models::plugin::validate_pack_id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_COUNT: u64 = 9_007_199_254_740_991;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryIndex {
    schema_version: u32,
    generated_at: String,
    plugins: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    name: String,
    version: String,
    description: String,
    repository: String,
    #[serde(default)]
    tags: Vec<String>,
    downloads: Option<u64>,
    downloads_7d: Option<u64>,
}

fn invalid() -> AppError {
    AppError::Validation {
        code: "plugin.registry_invalid",
        message: "插件目录或 GitHub 仓库格式无效。".into(),
        details: None,
        recoverable: true,
    }
}
fn unavailable() -> AppError {
    AppError::Validation {
        code: "plugin.registry_unavailable",
        message: "无法读取插件目录，请检查仓库与网络。".into(),
        details: None,
        recoverable: true,
    }
}

fn valid_repository(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    (1..=39).contains(&owner.len())
        && (1..=100).contains(&name.len())
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !name.starts_with('.')
        && owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

pub(crate) fn parse_index(bytes: &[u8]) -> Result<RegistryIndex, AppError> {
    if bytes.len() > MAX_BYTES {
        return Err(invalid());
    }
    let index: RegistryIndex = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if index.schema_version != 1
        || index.plugins.len() > 2000
        || chrono::DateTime::parse_from_rfc3339(&index.generated_at).is_err()
    {
        return Err(invalid());
    }
    let valid =
        |s: &str, max| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control);
    let mut ids = BTreeSet::new();
    for p in &index.plugins {
        if validate_pack_id(&p.id).is_err()
            || p.id.starts_with("builtin.")
            || !ids.insert(&p.id)
            || !valid_repository(&p.repository)
            || !valid(&p.name, 160)
            || !valid(&p.version, 64)
            || !valid(&p.description, 1024)
            || p.tags.len() > 24
            || p.tags.iter().any(|tag| !valid(tag, 90))
            || p.downloads.is_some_and(|n| n > MAX_COUNT)
            || p.downloads_7d.is_some_and(|n| n > p.downloads.unwrap_or(0))
        {
            return Err(invalid());
        }
    }
    Ok(index)
}

pub async fn read(repository: &str) -> Result<RegistryIndex, AppError> {
    if !valid_repository(repository) {
        return Err(invalid());
    }
    let client = crate::services::http_client::registry_client().map_err(|_| unavailable())?;
    let mut response = client
        .get(format!(
            "https://raw.githubusercontent.com/{repository}/main/registry.json"
        ))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !response.status().is_success() {
        return Err(unavailable());
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BYTES as u64)
    {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return Err(invalid());
        }
        bytes.extend_from_slice(&chunk);
    }
    parse_index(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugin_registry_only_accepts_bounded_metadata_and_consistent_download_counts() {
        let entry = json!({"id":"demo", "name":"Demo", "version":"1", "description":"test",
            "repository":"org/demo", "downloads":20, "downloads_7d":6});
        let mut index = json!({"schema_version":1,"generated_at":"2026-12-13T00:00:00Z","plugins":[entry.clone()]});
        assert!(parse_index(index.to_string().as_bytes()).is_ok());
        for (key, value) in [
            ("repository", json!("../bad")),
            ("downloads_7d", json!(21)),
            ("script", json!("ignored")),
        ] {
            index["plugins"][0] = entry.clone();
            index["plugins"][0][key] = value;
            assert!(parse_index(index.to_string().as_bytes()).is_err());
        }
        index["plugins"] = json!([entry.clone(), entry]);
        assert!(parse_index(index.to_string().as_bytes()).is_err());
        assert!(parse_index(&vec![b' '; MAX_BYTES + 1]).is_err());
    }
}
