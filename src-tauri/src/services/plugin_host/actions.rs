//! OT SDK commands (`type`), distinct from legacy host effects (`action`).
use super::{log, record_host_diagnostic};
use crate::models::route_credential::RouteFailureClass;
use serde_json::Value;

/// Validate every command before accepting even a single decision or log. The
/// limit on returned commands is independent of the native API call budget.
pub(in crate::services) fn checked_actions<'a>(
    id: &str,
    capabilities: &[String],
    hook: &str,
    phase: &str,
    result: &'a Value,
) -> Option<&'a [Value]> {
    let actions = result.get("actions")?.as_array()?;
    if actions.len() > 32
        || actions
            .iter()
            .any(|a| !valid_action(capabilities, hook, phase, a))
    {
        record_host_diagnostic(id, "actions", "invalid action batch");
        return None;
    }
    for action in actions.iter().filter(|a| a["type"] == "log") {
        log(id, action["level"].as_str().unwrap_or("info"), "");
    }
    Some(actions)
}

fn valid_action(caps: &[String], hook: &str, phase: &str, action: &Value) -> bool {
    let Some(fields) = action.as_object() else {
        return false;
    };
    let Some(kind) = action["type"].as_str() else {
        return false;
    };
    let account_event = phase == "account_event" && matches!(hook, "onComplete" | "onFailure");
    let recovery = hook == "onFailure" && matches!(phase, "before_output" | "stream");
    let (capability, allowed): (&str, &[&str]) = match kind {
        "account.update" if account_event => ("account.write", &["status", "cooldown_seconds"]),
        "account.success" if account_event => ("account.write", &[]),
        "account.failure" if hook == "onFailure" && phase == "account_failure" => (
            "account.write",
            &[
                "cooldown_seconds",
                "error_status_enabled",
                "threshold",
                "rule_id",
                "rule_name",
                "message",
            ],
        ),
        "state.set" if account_event => ("state.write", &["key", "value"]),
        "state.increment" if account_event => ("state.write", &["key", "amount"]),
        "request.replace" if hook == "onFailure" && phase == "request_recovery" => {
            ("request.transform", &["body"])
        }
        "retry" | "next_account" | "return" | "continue"
            if recovery && (kind != "continue" || phase == "stream") =>
        {
            let cap = if kind == "continue" {
                "stream.continue"
            } else {
                "retry.request"
            };
            (
                cap,
                &["rule_id", "rule_name", "action", "class", "observed"],
            )
        }
        "log" => ("diagnostics.log", &["level", "message"]),
        _ => return false,
    };
    if !caps.iter().any(|c| c == capability)
        || fields
            .keys()
            .any(|key| key != "type" && !allowed.contains(&key.as_str()))
    {
        return false;
    }
    if fields
        .get("cooldown_seconds")
        .is_some_and(|v| !v.is_null() && !v.as_u64().is_some_and(|s| s <= 86400))
    {
        return false;
    }
    match kind {
        "account.update" => fields
            .get("status")
            .is_none_or(|s| matches!(s.as_str(), Some("ok" | "error"))),
        "account.failure" => {
            fields
                .get("threshold")
                .is_none_or(|v| v.as_u64().is_some_and(|n| (1..=1000).contains(&n)))
                && fields
                    .get("error_status_enabled")
                    .is_none_or(Value::is_boolean)
        }
        "state.set" | "state.increment" => {
            action["key"]
                .as_str()
                .is_some_and(|s| (1..=128).contains(&s.len()))
                && action.to_string().len() <= 65536
                && if kind == "state.set" {
                    fields.contains_key("value")
                } else {
                    action["amount"]
                        .as_i64()
                        .is_some_and(|n| (-1_000_000..=1_000_000).contains(&n))
                }
        }
        "request.replace" => action["body"].is_object(),
        _ => fields
            .get("class")
            .is_none_or(|v| serde_json::from_value::<RouteFailureClass>(v.clone()).is_ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn account_event_permissions_options_and_budgets_are_enforced_together() {
        let caps = ["state.write", "account.write", "retry.request"].map(String::from);
        let ok = json!({"type":"state.increment","key":"ok","amount":-1000000});
        let check = |actions: Vec<Value>| {
            checked_actions(
                "pack:fixture",
                &caps,
                "onComplete",
                "account_event",
                &json!({"actions":actions}),
            )
            .is_some()
        };
        assert!(check(vec![ok.clone(); 32]));
        assert!(!check(vec![ok.clone(); 33]));
        assert!(!valid_action(&[], "onFailure", "account_event", &ok));
        assert!(!valid_action(&caps, "onFailure", "stream", &ok));
        assert!(valid_action(&caps, "onFailure", "account_event", &ok));
        for invalid in [
            json!({"type":"state.set","key":"a","value":null,"plugin_id":"provider-task:test"}),
            json!({"type":"state.set","key":"a","value":"x".repeat(65536)}),
            json!({"type":"state.set","key":"字".repeat(43),"value":0}),
            json!({"type":"state.increment","key":"a","amount":1000001}),
            json!({"type":"state.increment","key":"a","amount":1.5}),
            json!({"type":"account.update","status":"revoked"}),
            json!({"type":"account.update","cooldown_seconds":86401}),
            json!({"type":"account.success","account_id":"other"}),
            json!({"type":"retry"}),
            json!({"type":"log"}),
            json!({"type":"account.failure"}),
        ] {
            assert!(!check(vec![ok.clone(), invalid.clone()]), "{invalid}");
        }
        assert!(valid_action(
            &caps,
            "onFailure",
            "account_failure",
            &json!({"type":"account.failure","threshold":1})
        ));
        assert!(!valid_action(
            &caps,
            "onFailure",
            "account_event",
            &json!({"type":"account.failure"})
        ));
    }
}
