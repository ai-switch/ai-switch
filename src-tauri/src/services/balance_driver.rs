//! Resolve the saved selection, never a recommendation. Third-party IDs are
//! scoped to a registered provider, not variants of the legacy panel enum.
use crate::error::AppError;
use crate::models::account_provider::ProviderCatalog;
use crate::models::route_relay_balance::{
    RelayBalanceConfig, RelayBalanceProvider, RELAY_BALANCE_CONFIG_KEY,
};
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub enum BalanceSelection {
    Off,
    Builtin(RelayBalanceConfig),
    Plugin { driver_id: String, settings: Value },
    Unavailable { driver_id: String },
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::Validation {
        code: "validation.route_relay_balance_config",
        message: message.into(),
        details: None,
        recoverable: true,
    }
}

/// Only small, flat, public options are visible to the provider callback.
/// Authentication stays in the host request template, never in this object.
pub(super) fn public_settings(
    feature: &crate::models::account_provider::ProviderFeature,
    raw: Option<&Value>,
) -> Result<Value, AppError> {
    let Some(raw) = raw else {
        return Ok(serde_json::json!({}));
    };
    if !raw.as_object().is_some_and(|map| {
        map.iter().all(|(name, value)| {
            feature
                .setting_choices
                .get(name)
                .is_some_and(|choices| choices.iter().any(|item| value.as_str() == Some(item)))
        })
    }) {
        return Err(invalid("余额选项必须来自此驱动声明的公开选项。"));
    }
    Ok(raw.clone())
}

pub fn resolve_balance(
    config: &Value,
    provider: &str,
    catalog: &ProviderCatalog,
) -> Result<BalanceSelection, AppError> {
    let block = &config[RELAY_BALANCE_CONFIG_KEY];
    if let Some(id) = block.get("driver_id") {
        let driver_id = id
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| invalid("余额驱动标识无效。"))?
            .to_owned();
        if block.get("provider").is_some() {
            return Err(invalid("余额配置不能同时含 provider 和 driver_id。"));
        }
        let feature = catalog
            .providers
            .iter()
            .find(|p| p.available && p.id == provider && p.pack_id.is_some())
            .and_then(|p| {
                p.features.iter().find(|f| {
                    f.kind == "balance"
                        && f.handler.is_some()
                        && driver_id == format!("{}:{}", p.id, f.id)
                        && f.drivers.contains(&driver_id)
                })
            });
        let Some(feature) = feature else {
            return Ok(BalanceSelection::Unavailable { driver_id });
        };
        let settings = public_settings(feature, block.get("settings"))?;
        return Ok(BalanceSelection::Plugin {
            driver_id,
            settings,
        });
    }
    if let Some(id) = block.get("provider").and_then(Value::as_str) {
        if !id.trim().is_empty()
            && !id.trim().eq_ignore_ascii_case("none")
            && RelayBalanceProvider::parse(id).is_none()
        {
            return Ok(BalanceSelection::Unavailable {
                driver_id: id.to_owned(),
            });
        }
    }
    Ok(
        match RelayBalanceConfig::from_config_value(config).map_err(invalid)? {
            Some(config) => BalanceSelection::Builtin(config),
            None => BalanceSelection::Off,
        },
    )
}

/// A raw edit can preserve an opaque future selection. It cannot mint a new
/// plugin binding or transfer the panel token to a different adapter or host.
pub(super) fn prepare_edit(
    previous: &Value,
    next: &mut Value,
    old_secret: &str,
    new_secret: &mut String,
    provider: &str,
    catalog: &ProviderCatalog,
    allow_reviewed_plugin: bool,
) -> Result<(), AppError> {
    use crate::models::route_relay_balance::{
        RELAY_BALANCE_ACCESS_TOKEN_KEY as TOKEN, RELAY_BALANCE_ACCESS_TOKEN_USER_ID_KEY as USER,
        RELAY_BALANCE_SNAPSHOT_KEY as SNAPSHOT,
    };
    let changed = previous[RELAY_BALANCE_CONFIG_KEY] != next[RELAY_BALANCE_CONFIG_KEY];
    let url_changed = previous["base_url"] != next["base_url"];
    let panel = |cfg: &Value| {
        cfg[RELAY_BALANCE_CONFIG_KEY]["provider"]
            .as_str()
            .and_then(RelayBalanceProvider::parse)
    };
    let mut turning_off = false;
    if changed {
        match resolve_balance(next, provider, catalog)? {
            BalanceSelection::Off => turning_off = true,
            BalanceSelection::Builtin(_) => {}
            BalanceSelection::Plugin { .. } if allow_reviewed_plugin => {}
            _ => return Err(invalid("不能直接写入未知或未授权的余额驱动。")),
        }
    }
    let old = serde_json::from_str::<Value>(old_secret).unwrap_or_default();
    let mut new = serde_json::from_str::<Value>(new_secret).unwrap_or_default();
    let key_changed = old["api_key"] != new["api_key"];
    if changed || url_changed || key_changed || old[TOKEN] != new[TOKEN] || old[USER] != new[USER] {
        if let Some(obj) = next.as_object_mut() {
            obj.remove(SNAPSHOT);
        }
    }
    if !changed && !url_changed {
        return Ok(());
    }
    // A local draft has no effect on resolution. Reviewed toggles already
    // store it under the feature id. Legacy accounts use a reserved key.
    let feature = catalog
        .providers
        .iter()
        .find(|p| p.id == provider)
        .and_then(|p| p.features.iter().find(|f| f.kind == "balance"));
    let slot = feature.map_or("$balance", |f| f.id.as_str());
    let saved = &previous["provider_options"]["disabled_drafts"][slot];
    let was = panel(previous).or_else(|| {
        saved["provider"]
            .as_str()
            .and_then(RelayBalanceProvider::parse)
    });
    if turning_off && next.is_object() && !previous[RELAY_BALANCE_CONFIG_KEY].is_null() {
        let opts = &mut next["provider_options"];
        if opts.is_null() {
            *opts = serde_json::json!({"version":1});
        }
        if opts.is_object()
            && (opts["disabled_drafts"].is_null() || opts["disabled_drafts"].is_object())
        {
            opts["disabled_drafts"][slot] = previous[RELAY_BALANCE_CONFIG_KEY].clone();
        }
    } else if changed {
        if let Some(drafts) = next
            .get_mut("provider_options")
            .and_then(|v| v.get_mut("disabled_drafts"))
            .and_then(Value::as_object_mut)
        {
            drafts.remove(slot);
        }
    }
    if url_changed || (!turning_off && was != panel(next)) {
        if let Some(values) = new.as_object_mut() {
            let same_token = values.get(TOKEN).and_then(Value::as_str).map(str::trim)
                == old[TOKEN].as_str().map(str::trim);
            if same_token {
                values.remove(TOKEN);
            }
            if same_token || panel(next) != Some(RelayBalanceProvider::NewApi) {
                values.remove(USER);
            }
            *new_secret = new.to_string();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::provider_registry::catalog;
    use serde_json::json;

    #[test]
    fn balance_driver_builtin_matrix() {
        let registry = catalog(vec![], vec![]);
        let resolve = |cfg: Value| resolve_balance(&cfg, "demo-relay:main", &registry).unwrap();
        for config in [
            json!({}),
            json!({"relay_balance":null}),
            json!({"relay_balance":"none"}),
            json!({"relay_balance":{"provider":"NONE"}}),
        ] {
            assert!(matches!(resolve(config), BalanceSelection::Off));
        }
        for (alias, canonical) in [
            ("new_api", "new_api"),
            ("newapi", "new_api"),
            ("new-api", "new_api"),
            ("sub2api", "sub2api"),
            ("sub_2_api", "sub2api"),
            ("ai_switch_saas", "ai-switch-saas"),
            ("ai-switch-saas", "ai-switch-saas"),
            ("custom", "custom"),
        ] {
            let BalanceSelection::Builtin(b) = resolve(
                json!({"relay_balance":{"provider":alias,"endpoint":"https://example.test/usage","remaining_path":"data.amount","divisor":100}}),
            ) else {
                panic!("{alias}")
            };
            assert_eq!(b.provider.as_str(), canonical);
            assert_eq!(b.divisor, Some(100.0));
        }
        assert!(resolve_balance(
            &json!({"relay_balance":{"provider":"custom"}}),
            "custom",
            &registry
        )
        .is_err());
    }

    #[test]
    fn balance_driver_missing_is_not_off() {
        let registry = catalog(vec![], vec![]);
        let resolve = |block: Value| {
            resolve_balance(
                &json!({"relay_balance":block}),
                "demo-relay:main",
                &registry,
            )
        };
        let id = "demo-relay:main:wallet";
        for block in [
            json!({"driver_id":id,"settings":{"v":1}}),
            json!({"provider":id}),
        ] {
            assert!(
                matches!(resolve(block).unwrap(), BalanceSelection::Unavailable { driver_id } if driver_id == id)
            );
        }
        assert!(resolve(json!({"driver_id":id,"provider":"new_api"})).is_err());
        assert!(resolve(json!({"driver_id":id,"provider":"none"})).is_err());
        assert!(resolve(json!({"driver_id":""})).is_err());
    }
}
