//! OT OR/AND error rules for the restricted JS host. This deliberately does
//! not replace the independent version's persisted legacy recovery schema.
//! Matching and validation follow the frozen OT baseline.
use crate::models::route_credential::RouteFailureClass;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct FailureCondition {
    field: String,
    op: String,
    value: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct FailureRule {
    id: String,
    name: String,
    #[serde(default = "yes")]
    enabled: bool,
    /// OR groups containing AND conditions.
    groups: Vec<Vec<FailureCondition>>,
    #[serde(default)]
    exclude: Vec<FailureCondition>,
    action: String,
    class: RouteFailureClass,
}
fn yes() -> bool {
    true
}
#[derive(Debug, Clone, Serialize)]
struct FailureDecision {
    rule_id: Option<String>,
    rule_name: String,
    action: String,
    class: RouteFailureClass,
    observed: Value,
}

fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}
fn matches(c: &FailureCondition, observed: &Value) -> bool {
    if c.field == "code_or_type" {
        return ["code", "type"].iter().any(|f| {
            matches(
                &FailureCondition {
                    field: (*f).into(),
                    ..c.clone()
                },
                observed,
            )
        });
    }
    if matches!(c.op.as_str(), "equals_any" | "contains_any") {
        return c
            .value
            .lines()
            .filter(|line| !line.trim().is_empty())
            .any(|line| {
                matches(
                    &FailureCondition {
                        field: c.field.clone(),
                        op: c.op.trim_end_matches("_any").into(),
                        value: line.into(),
                    },
                    observed,
                )
            });
    }
    let Some(actual) = observed.get(&c.field).filter(|v| !v.is_null()) else {
        return false;
    };
    let actual = normalize(
        actual
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| actual.to_string())
            .as_str(),
    );
    let expected = normalize(&c.value);
    if expected.is_empty() {
        return false;
    }
    match c.op.as_str() {
        "present" => !actual.is_empty(),
        "equals" => actual == expected,
        "contains" => actual.contains(&expected),
        "starts_with" => actual.starts_with(&expected),
        "range" => expected
            .split_once('-')
            .and_then(|(a, b)| {
                Some((
                    a.trim().parse::<u16>().ok()?,
                    b.trim().parse::<u16>().ok()?,
                    actual.parse::<u16>().ok()?,
                ))
            })
            .is_some_and(|(a, b, x)| a <= x && x <= b),
        _ => false,
    }
}

fn validate(rules: &[FailureRule]) -> Result<(), String> {
    if rules.len() > 64 {
        return Err("最多 64 条错误规则".into());
    }
    let mut ids = std::collections::HashSet::new();
    for r in rules {
        if r.id.is_empty()
            || !ids.insert(&r.id)
            || r.name.len() > 200
            || !["retry", "next_account", "return", "record", "ignore"].contains(&r.action.as_str())
        {
            return Err("规则 ID、名称或动作无效".into());
        }
        if r.groups.is_empty()
            || r.groups.len() > 128
            || r.groups.iter().any(|g| g.is_empty() || g.len() > 16)
            || r.exclude.len() > 64
        {
            return Err("条件组不能为空或过多".into());
        }
        for c in r.groups.iter().flatten().chain(r.exclude.iter()) {
            if ![
                "status",
                "code",
                "type",
                "code_or_type",
                "message",
                "transport",
            ]
            .contains(&c.field.as_str())
                || ![
                    "equals",
                    "contains",
                    "equals_any",
                    "contains_any",
                    "starts_with",
                    "range",
                    "present",
                ]
                .contains(&c.op.as_str())
                || c.value.trim().is_empty()
                || c.value.len() > 1024
            {
                return Err("匹配字段、运算符或内容无效".into());
            }
            if c.op == "range"
                && (c.field != "status"
                    || !c.value.split_once('-').is_some_and(|(a, b)| {
                        match (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                            (Ok(a), Ok(b)) => (100..=599).contains(&a) && a <= b && b <= 599,
                            _ => false,
                        }
                    }))
            {
                return Err("状态范围必须是 100–599 之间，例如 500-599".into());
            }
        }
    }
    Ok(())
}

/// The policy editor allows different actions for each recovery stage.
pub(crate) fn validate_for_editor(editor: &str, value: &Value) -> Result<(), String> {
    let rules: Vec<FailureRule> = serde_json::from_value(value.clone())
        .map_err(|error| format!("错误规则格式无效：{error}"))?;
    validate(&rules)?;
    let allowed: &[&str] = match editor {
        "health" => &["record", "ignore"],
        "stream" => &["retry", "return"],
        _ => &["retry", "return", "next_account"],
    };
    if rules
        .iter()
        .any(|rule| !allowed.contains(&rule.action.as_str()))
    {
        return Err("此插件不支持所选规则动作".into());
    }
    Ok(())
}

/// Called only after the host's JSON byte limits have been checked.
pub(crate) fn match_json(rules_json: &str, event_json: &str) -> Option<String> {
    let rules: Vec<FailureRule> = serde_json::from_str(rules_json).ok()?;
    validate(&rules).ok()?;
    let event: Value = serde_json::from_str(event_json).ok()?;
    // Same observation shape as OT's SemanticResponseFailure adapter. Unknown
    // keys (including credentials and request bodies) must not be echoed.
    let observed = json!({
        "status": event["status"].as_u64().and_then(|v| u16::try_from(v).ok()),
        "code": event["code"].as_str(),
        "type": event["type"].as_str(),
        "message": event["message"].as_str().unwrap_or(""),
        "transport": event["transport"].as_bool().unwrap_or(false),
    });
    let found = rules.iter().find(|rule| {
        rule.enabled
            && !rule
                .exclude
                .iter()
                .any(|condition| matches(condition, &observed))
            && rule.groups.iter().any(|group| {
                !group.is_empty() && group.iter().all(|condition| matches(condition, &observed))
            })
    });
    let decision = match found {
        Some(rule) => FailureDecision {
            rule_id: Some(rule.id.clone()),
            rule_name: rule.name.clone(),
            action: rule.action.clone(),
            class: rule.class,
            observed,
        },
        None => FailureDecision {
            rule_id: None,
            rule_name: "未匹配错误规则".into(),
            action: "return".into(),
            class: RouteFailureClass::Other,
            observed,
        },
    };
    serde_json::to_string(&decision).ok()
}
