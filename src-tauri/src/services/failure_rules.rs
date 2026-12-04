//! Declarative failure rules used by the recovery stage. Rules are data, not
//! code: a rule can only name a known action and never reads credentials.

pub(super) mod ot;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureCondition {
    pub status: Option<u16>,
    pub transport: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureRule {
    pub id: String,
    pub condition: FailureCondition,
    pub action: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureDecision {
    pub action: String,
    pub rule_id: String,
}

pub fn defaults() -> Vec<FailureRule> {
    vec![
        FailureRule {
            id: "retry-transport".into(),
            condition: FailureCondition { status: None, transport: true },
            action: "retry".into(),
            enabled: true,
        },
        FailureRule {
            id: "cooldown-rate-limit".into(),
            condition: FailureCondition { status: Some(429), transport: false },
            action: "cooldown".into(),
            enabled: true,
        },
        FailureRule {
            id: "failover-server-error".into(),
            condition: FailureCondition { status: Some(500), transport: false },
            action: "failover".into(),
            enabled: true,
        },
    ]
}

pub fn validate(rules: &[FailureRule]) -> Result<(), String> {
    for rule in rules {
        if !matches!(rule.action.as_str(), "retry" | "cooldown" | "failover" | "continue") {
            return Err(format!("unknown failure action: {}", rule.action));
        }
    }
    Ok(())
}

pub fn decide(rules: &[FailureRule], status: Option<u16>, transport: bool) -> Option<FailureDecision> {
    validate(rules).ok()?;
    rules.iter().find(|rule| {
        rule.enabled
            && rule.condition.transport == transport
            && rule.condition.status == status
    }).map(|rule| FailureDecision {
        action: rule.action.clone(),
        rule_id: rule.id.clone(),
    })
}

pub fn event(status: Option<u16>, transport: bool) -> Value {
    serde_json::json!({"status": status, "transport": transport})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_rules_decide_in_order() {
        let rules = defaults();
        assert_eq!(decide(&rules, Some(429), false).unwrap().action, "cooldown");
        assert_eq!(decide(&rules, Some(500), false).unwrap().action, "failover");
        assert_eq!(decide(&rules, None, true).unwrap().action, "retry");
        assert!(decide(&rules, Some(200), false).is_none());
    }

    #[test]
    fn unknown_rule_action_is_rejected() {
        let mut rules = defaults();
        rules[0].action = "credentials.read".into();
        assert!(validate(&rules).is_err());
        assert!(decide(&rules, None, true).is_none());
    }
}
