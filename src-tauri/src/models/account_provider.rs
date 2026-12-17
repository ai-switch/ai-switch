//! A provider is the value of an API account's `provider` column. Manifests
//! declare only package-local names; availability and ownership are host data.
use crate::error::AppError;
use crate::models::plugin::PluginManifest;
use crate::models::route_credential::AccountProvider;
use crate::models::route_relay_balance::RelayBalanceProvider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProviderHost {
    pub hostname: String,
    #[serde(default)]
    pub include_subdomains: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FeatureLane {
    Request,
    Response,
    Recovery,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PipelineTarget {
    pub lane: FeatureLane,
    pub plugin_id: String,
    #[serde(default)]
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RequestTemplate {
    pub id: String,
    pub method: String,
    pub origin: String,
    pub path: String,
    pub auth: String,
    #[serde(default)]
    pub params: std::collections::BTreeMap<String, Vec<String>>,
    pub response_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProviderFeature {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<RequestTemplate>,
    /// Public, finite choices only. No free text or arbitrary account JSON.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub setting_choices: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<PipelineTarget>,
    #[serde(default)]
    pub enabled_by_default: bool,
    #[serde(default)]
    pub drivers: Vec<String>,
    #[serde(default)]
    pub recommended: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProviderDeclaration {
    pub id: String,
    pub label: String,
    pub template_version: u32,
    #[serde(default)]
    pub hosts: Vec<ProviderHost>,
    #[serde(default)]
    pub presets: Vec<String>,
    #[serde(default)]
    pub features: Vec<ProviderFeature>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegisteredProvider {
    pub id: String,
    pub label: String,
    pub kind: &'static str,
    pub pack_id: Option<String>,
    pub available: bool,
    #[serde(skip)]
    pub middleware: Option<crate::services::builtin_plugins::BuiltinPluginDescriptor>,
    pub hosts: Vec<ProviderHost>,
    pub presets: Vec<String>,
    pub features: Vec<ProviderFeature>,
    pub template_version: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCatalog {
    pub revision: String,
    pub providers: Vec<RegisteredProvider>,
    pub warnings: Vec<String>,
    pub stored_ids: Vec<String>,
}

fn invalid(message: &str) -> AppError {
    AppError::Validation {
        code: "plugin.provider_invalid",
        message: message.into(),
        details: None,
        recoverable: true,
    }
}

fn valid_pack(id: &str) -> bool {
    crate::models::plugin::validate_pack_id(id).is_ok()
        && id.len() <= 64
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && !id.bytes().any(|ch| ch.is_ascii_uppercase())
}

fn valid_slug(id: &str) -> bool {
    !id.contains('.') && valid_pack(id)
}

fn valid_provider_slug(id: &str) -> bool {
    valid_slug(id)
        && AccountProvider::parse_api(id).is_none()
        && AccountProvider::parse_official(id).is_none()
}

/// Import may preserve an absent package, but never an official or malformed ID.
pub fn is_pack_provider(id: &str) -> bool {
    id.split_once(':')
        .is_some_and(|(pack, slug)| valid_pack(pack) && valid_provider_slug(slug))
}

/// Parse a bare DNS name, never a URL, port, wildcard, IP address or path.
pub fn normalize_hostname(name: &str) -> Option<String> {
    if name.contains('%') || name.chars().any(char::is_whitespace) {
        return None;
    }
    let url::Host::Domain(domain) = url::Host::parse(name).ok()? else {
        return None;
    };
    let name = domain.strip_suffix('.').unwrap_or(&domain);
    if name.len() > 253
        || !name.contains('.')
        || !name.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(name.to_owned())
}

// A recipe owns an instance's switch, not just the editable fields. Two
// switches for the same (lane, id) would silently change each other.
fn validate_recipe<'a>(
    manifest: &PluginManifest,
    feature: &'a ProviderFeature,
    claimed: &mut BTreeSet<(FeatureLane, &'a str)>,
    builtins: &[crate::services::builtin_plugins::BuiltinPluginDescriptor],
) -> Result<(), AppError> {
    use crate::services::builtin_plugins::PluginLane;
    if feature.targets.is_empty()
        || feature.targets.len() > 32
        || !feature.drivers.is_empty()
        || feature.recommended.is_some()
    {
        return Err(invalid(
            "处理功能需声明 1–32 个目标，不能同时声明余额驱动。",
        ));
    }
    let own = manifest.middleware_descriptor();
    for target in &feature.targets {
        let descriptor = builtins
            .iter()
            .chain(own.iter())
            .find(|d| d.id == target.plugin_id)
            .ok_or_else(|| invalid("只能引用内置或本包已声明的中间件。"))?;
        let allowed = matches!(
            (&descriptor.lane, target.lane),
            (PluginLane::Request | PluginLane::Both, FeatureLane::Request)
                | (
                    PluginLane::Response | PluginLane::Both,
                    FeatureLane::Response
                )
                | (PluginLane::Recovery, FeatureLane::Recovery)
        );
        if !allowed || !claimed.insert((target.lane, &target.plugin_id)) {
            return Err(invalid("处理方向不匹配或多个功能争用同一个插件开关。"));
        }
        // Default-on is opt-in for known local transforms, never inferred from
        // a third-party descriptor or a newly added capability.
        if feature.enabled_by_default
            && !matches!(
                target.plugin_id.as_str(),
                "builtin.request.compression"
                    | "builtin.request.forceReasoning"
                    | "builtin.request.customToolCompat"
                    | "builtin.request.plaintextReasoning"
                    | "builtin.request.crossResourceStrip"
                    | "builtin.request.encryptedContentCleanup"
            )
        {
            return Err(invalid("只有内置的本地协议兼容功能可以默认开启。"));
        }
        let mut fields = BTreeSet::new();
        for key in &target.fields {
            if !fields.insert(key) || !descriptor.config_fields.iter().any(|f| f.key == *key) {
                return Err(invalid("处理功能引用了未声明或重复的参数。"));
            }
        }
    }
    Ok(())
}

fn field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "authorization"
                | "cookie"
                | "password"
                | "token"
                | "api_key"
                | "apikey"
                | "access_token"
                | "secret"
                | "url"
                | "host"
                | "headers"
                | "__proto__"
                | "prototype"
                | "constructor"
        )
}

fn validate_requests(feature: &ProviderFeature) -> Result<(), AppError> {
    let mut ids = BTreeSet::new();
    if feature.enabled_by_default
        || feature.handler.as_deref().is_none_or(|v| !valid_slug(v))
        || !matches!(
            feature.kind.as_str(),
            "balance" | "models" | "usage" | "action"
        )
        || !(1..=8).contains(&feature.requests.len())
        || !feature.targets.is_empty()
    {
        return Err(invalid("专属功能必须声明入口和请求模板，且不可默认启用。"));
    }
    for request in &feature.requests {
        let origin = url::Url::parse(&request.origin).map_err(|_| invalid("无效的请求来源。"))?;
        if !valid_slug(&request.id)
            || !ids.insert(&request.id)
            || origin.scheme() != "https"
            || origin.origin().ascii_serialization() != request.origin
            || origin.domain().and_then(normalize_hostname).is_none()
            || origin.port().is_some()
            || !request.path.starts_with('/')
            || request.path.contains("//")
            || request.path.len() > 512
            || request.path.split('/').any(|s| matches!(s, "." | ".."))
            || !request
                .path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-_.~".contains(&b))
            || !matches!(request.auth.as_str(), "none" | "api_key")
            || request.method
                != if feature.kind == "action" {
                    "POST"
                } else {
                    "GET"
                }
        {
            return Err(invalid(
                "请求模板只接受固定 HTTPS 来源、固定路径和受支持的认证方式。",
            ));
        }
        if request.params.len() > 16
            || request.params.iter().any(|(k, vs)| {
                !field_name(k)
                    || !(1..=32).contains(&vs.len())
                    || vs
                        .iter()
                        .any(|v| v.len() > 128 || v.chars().any(char::is_control))
            })
            || !(1..=48).contains(&request.response_fields.len())
            || request.response_fields.iter().any(|p| {
                p.split('.').count() > 8
                    || p.split('.')
                        .any(|s| !field_name(s.strip_suffix("[]").unwrap_or(s)))
            })
        {
            return Err(invalid("参数需要枚举允许值，响应只允许列出的业务字段。"));
        }
    }
    Ok(())
}

pub fn validate_declarations(manifest: &PluginManifest) -> Result<(), AppError> {
    if manifest.schema_version == 2 && !valid_pack(&manifest.id) {
        return Err(invalid("V2 插件 ID 无效。"));
    }
    let script = manifest.contributes.provider_script.as_ref();
    if script.is_some_and(|s| {
        manifest.schema_version != 2 || s.file != "provider.js" || s.api_version != 1
    }) {
        return Err(invalid(
            "供应商脚本只支持 V2 的 provider.js，API 版本为 1。",
        ));
    }
    let mut uses_script = false;
    let providers = match (manifest.schema_version, &manifest.contributes.providers) {
        (1, None) => return Ok(()),
        (2, Some(items)) if (1..=50).contains(&items.len()) => items,
        _ => return Err(invalid("只有 V2 插件可以注册供应商，须声明 1–50 个。")),
    };
    let builtins = crate::services::builtin_plugins::list();
    let mut ids = BTreeSet::new();
    let mut presets = BTreeSet::new();
    for p in providers {
        if !valid_provider_slug(&p.id)
            || !ids.insert(&p.id)
            || p.template_version == 0
            || p.label.trim().is_empty()
            || p.label.len() > 120
            || p.label.chars().any(char::is_control)
        {
            return Err(invalid("供应商标识重复、保留或名称、模板版本无效。"));
        }
        let mut hosts = BTreeSet::new();
        for rule in &p.hosts {
            let name =
                normalize_hostname(&rule.hostname).ok_or_else(|| invalid("供应商域名无效。"))?;
            if !hosts.insert(name) {
                return Err(invalid("供应商域名重复。"));
            }
        }
        for id in &p.presets {
            if !presets.insert(id)
                || !manifest
                    .contributes
                    .provider_presets
                    .iter()
                    .any(|preset| &preset.id == id)
            {
                return Err(invalid("供应商引用了不存在或重复的预设。"));
            }
        }
        let mut features = BTreeSet::new();
        let mut claimed = BTreeSet::new();
        let mut has_balance = false;
        for f in &p.features {
            if !valid_slug(&f.id)
                || f.id == "provider"
                || f.help.len() > 1000
                || f.help.chars().any(char::is_control)
                || !features.insert(&f.id)
                || f.label
                    .as_ref()
                    .is_some_and(|l| l.trim().is_empty() || l.len() > 120)
            {
                return Err(invalid("功能标识或名称无效，或重复声明。"));
            }
            if !f.setting_choices.is_empty()
                && (f.kind != "balance"
                    || f.handler.is_none()
                    || f.setting_choices.len() > 16
                    || f.setting_choices.iter().any(|(name, values)| {
                        !field_name(name)
                            || !(1..=32).contains(&values.len())
                            || values.iter().any(|s| {
                                s.is_empty()
                                    || s.len() > 48
                                    || !s
                                        .bytes()
                                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                            })
                            || values.iter().collect::<BTreeSet<_>>().len() != values.len()
                    }))
            {
                return Err(invalid("仅专属余额驱动可声明有限的公开选项。"));
            }
            if f.handler.is_some() || !f.requests.is_empty() {
                if script.is_none() {
                    return Err(invalid("专属功能需要声明 provider.js。"));
                }
                validate_requests(f)?;
                uses_script = true;
                if f.kind != "balance" {
                    if !f.drivers.is_empty() || f.recommended.is_some() {
                        return Err(invalid("只有余额功能可以声明驱动。"));
                    }
                    continue;
                }
            }
            if f.kind == "pipeline" {
                validate_recipe(manifest, f, &mut claimed, &builtins)?;
                continue;
            }
            if f.kind != "balance"
                || !f.targets.is_empty()
                || has_balance
                || f.enabled_by_default
                || f.drivers.is_empty()
                || f.drivers.iter().collect::<BTreeSet<_>>().len() != f.drivers.len()
                || f.drivers.iter().any(|id| id == "self") != f.handler.is_some()
                || f.drivers.iter().any(|id| {
                    id != "self" && RelayBalanceProvider::parse(id).is_none_or(|d| d.as_str() != id)
                })
                || f.recommended
                    .as_ref()
                    .is_some_and(|id| !f.drivers.contains(id))
            {
                return Err(invalid("不支持的功能或余额驱动；余额查询不能默认启用。"));
            }
            has_balance = true;
        }
    }
    if script.is_some() && !uses_script {
        return Err(invalid("供应商脚本没有对应的功能。"));
    }
    Ok(())
}
