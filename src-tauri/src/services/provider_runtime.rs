//! A step is pure computation: no host functions, native modules or ambient
//! account state. Even the response step gets a fresh JS global object.
use crate::error::AppError;
use crate::models::route_pool::FetchedRouteModel;
pub use crate::models::route_relay_balance::ProviderBalance;
use rquickjs::{Context, Function, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(super) fn failure(code: &'static str, message: &str) -> AppError {
    AppError::Validation {
        code,
        message: message.into(),
        details: None,
        recoverable: true,
    }
}
fn invalid() -> AppError {
    failure("provider.output_invalid", "插件未返回有效的业务数据。")
}
fn script_failure() -> AppError {
    failure("provider.script_failed", "供应商脚本运行失败或入口不正确。")
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderEvent {
    Start {
        settings: Value,
    },
    Response {
        template_id: String,
        data: Value,
        settings: Value,
    },
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum StepResult {
    Request {
        template_id: String,
        #[serde(default)]
        params: BTreeMap<String, String>,
    },
    Done {
        value: Value,
    },
    Error {
        code: String,
    },
}

pub struct ProviderRuntime<'a> {
    script: &'a str,
    handler: &'a str,
}
impl<'a> ProviderRuntime<'a> {
    pub fn new(script: &'a str, handler: &'a str) -> Self {
        Self { script, handler }
    }
    pub fn validate(script: &str) -> Result<(), AppError> {
        Self::evaluate(script, None).map(|_| ())
    }
    pub fn step(&self, event: &ProviderEvent) -> Result<StepResult, AppError> {
        let input = serde_json::to_string(event).map_err(|_| invalid())?;
        let result = Self::evaluate(self.script, Some((input, self.handler)))?;
        if result.len() > 256 * 1024 {
            return Err(invalid());
        }
        let step: StepResult = serde_json::from_str(&result).map_err(|_| invalid())?;
        if let StepResult::Error { code } = &step {
            if code.is_empty()
                || code.len() > 64
                || !code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                return Err(invalid());
            }
        }
        Ok(step)
    }
    fn evaluate(script: &str, input: Option<(String, &str)>) -> Result<String, AppError> {
        if script.len() > 256 * 1024 {
            return Err(script_failure());
        }
        let runtime = Runtime::new().map_err(|_| script_failure())?;
        runtime.set_memory_limit(64 * 1024 * 1024);
        let context = Context::full(&runtime).map_err(|_| script_failure())?;
        let deadline = Instant::now() + Duration::from_millis(50);
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
        let result = context.with(|ctx| {
            // Compile host glue separately. Script source cannot close a host
            // wrapper or replace the intrinsics which interpret the event.
            let bind: Function = ctx.eval(
                r#"
                ((parse, stringify, proto, normal) => step => {
                    if (typeof step !== 'function' || proto(step) !== normal) throw Error();
                    return (event, handler) => {
                        const value = step(parse(event), {handler});
                        if (!value || typeof value.then === 'function') throw Error();
                        return stringify(value);
                    };
                })(JSON.parse, JSON.stringify, Object.getPrototypeOf, Function.prototype)
            "#,
            )?;
            ctx.eval::<(), _>(format!("'use strict';\n{script}\n"))?;
            let entry: Function = ctx.eval("providerStep")?;
            let runner: Function = bind.call((entry,))?;
            match input {
                Some((json, id)) => runner.call::<_, String>((json, id)),
                None => Ok(String::new()),
            }
        });
        runtime.set_interrupt_handler(None);
        if Instant::now() >= deadline {
            return Err(failure("provider.script_timeout", "供应商脚本计算超时。"));
        }
        result.map_err(|_| script_failure())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BalanceFields {
    remaining: Option<f64>,
    used: Option<f64>,
    limit: Option<f64>,
    unit: String,
    plan_name: Option<String>,
    group_name: Option<String>,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    unlimited: bool,
    #[serde(default)]
    account_level: bool,
    expires_at: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageReading {
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub scope: String,
    pub start: String,
    pub end: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionResult {
    pub status: String,
}
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ProviderOutput {
    Balance(ProviderBalance),
    Models(Vec<FetchedRouteModel>),
    Usage(UsageReading),
    Action(ActionResult),
}
fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.len() <= max
        && !value.chars().any(char::is_control)
}
impl ProviderOutput {
    pub fn parse(
        kind: &str,
        value: Value,
        driver_id: &str,
        origin: &str,
    ) -> Result<Self, AppError> {
        match kind {
            "balance" => {
                let v: BalanceFields = serde_json::from_value(value).map_err(|_| invalid())?;
                if v.remaining.is_some() == v.unlimited
                    || !text(&v.unit, 16)
                    || v.plan_name.as_ref().is_some_and(|s| !text(s, 120))
                    || v.group_name.as_ref().is_some_and(|s| !text(s, 120))
                    || v.notes.len() > 16
                    || v.notes.iter().any(|s| !text(s, 256))
                    || [v.remaining, v.used, v.limit]
                        .into_iter()
                        .flatten()
                        .any(|n| !n.is_finite())
                    || v.expires_at
                        .as_ref()
                        .is_some_and(|t| chrono::DateTime::parse_from_rfc3339(t).is_err())
                {
                    return Err(invalid());
                }
                Ok(Self::Balance(ProviderBalance {
                    driver_id: driver_id.to_owned(),
                    plan_name: v.plan_name,
                    group_name: v.group_name,
                    remaining: v.remaining,
                    used: v.used,
                    limit: v.limit,
                    unit: v.unit,
                    unlimited: v.unlimited,
                    account_level: v.account_level,
                    expires_at: v.expires_at,
                    source_url: origin.to_owned(),
                    checked_at: chrono::Utc::now().to_rfc3339(),
                    notes: v.notes,
                }))
            }
            "models" => {
                // The shared wire type tolerates extra fields on legacy API
                // responses. Scripts must return exactly the host contract.
                if value.as_array().is_none_or(|items| {
                    !(1..=1000).contains(&items.len())
                        || items.iter().any(|item| {
                            item.as_object().is_none_or(|obj| {
                                obj.keys().any(|k| {
                                    !matches!(k.as_str(), "id" | "owned_by" | "supports_1m")
                                })
                            })
                        })
                }) {
                    return Err(invalid());
                }
                let models: Vec<FetchedRouteModel> =
                    serde_json::from_value(value).map_err(|_| invalid())?;
                let mut seen = BTreeSet::new();
                if models.iter().any(|m| {
                    !text(&m.id, 256)
                        || !seen.insert(&m.id)
                        || m.owned_by.as_deref().is_some_and(|s| !text(s, 128))
                }) {
                    return Err(invalid());
                }
                Ok(Self::Models(models))
            }
            "usage" => {
                let u: UsageReading = serde_json::from_value(value).map_err(|_| invalid())?;
                if !matches!(
                    u.metric.as_str(),
                    "tokens" | "requests" | "cost" | "billing" | "quota"
                ) || !matches!(u.scope.as_str(), "account" | "key" | "workspace" | "plan")
                    || !text(&u.unit, 24)
                    || !u.value.is_finite()
                    || chrono::DateTime::parse_from_rfc3339(&u.start).map_err(|_| invalid())?
                        >= chrono::DateTime::parse_from_rfc3339(&u.end).map_err(|_| invalid())?
                {
                    return Err(invalid());
                }
                Ok(Self::Usage(u))
            }
            "action" => {
                let action: ActionResult = serde_json::from_value(value).map_err(|_| invalid())?;
                if !matches!(
                    action.status.as_str(),
                    "completed" | "already_done" | "rejected"
                ) {
                    return Err(invalid());
                }
                Ok(Self::Action(action))
            }
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_runtime_limits_and_rejects_ambient_effects() {
        let eval = |js: &str| {
            ProviderRuntime::new(js, "wallet").step(&ProviderEvent::Start {
                settings: serde_json::json!({}),
            })
        };
        let good = r#"function providerStep(event,ctx){
          if(typeof fetch!=='undefined'||typeof process!=='undefined'||typeof __host!=='undefined') throw Error();
          return {type:'done',value:[ctx.handler,event.type]};
        }"#;
        assert!(
            matches!(eval(good).unwrap(),StepResult::Done{value} if value == json!(["wallet","start"]))
        );
        for script in ["function providerStep(){while(true){}}", "while(true){}", "function providerStep(){throw Error('fixture-private')}",
           "function providerStep(){return {type:'request',template_id:'one',headers:{authorization:'bad'}}}",
           "function providerStep(){return {type:'request',template_id:'one',url:'https://other.example'}}",
           "function providerStep(){return {type:'done',value:0,account_id:'other'}}",
           "async function providerStep(){return {type:'done',value:0}}", "function onRequest(){}"] {
            let error = eval(script).unwrap_err();
            assert!(!error.to_string().contains("fixture-private"));
            assert!(error.details().is_none());
        }
    }

    #[test]
    fn provider_runtime_requires_a_synchronous_entry_and_strict_results() {
        for script in [
            "async function providerStep() {}",
            "function* providerStep() {}",
            "return () => ({type:'done',value:1});",
        ] {
            assert!(ProviderRuntime::validate(script).is_err(), "{script}");
        }
        assert!(ProviderRuntime::validate(
            "const providerStep = e => ({type:'error',code:'offline'});"
        )
        .is_ok());
        let bad = "function providerStep(){return {type:'error',code:'invalid\\nprivate text'}}";
        assert!(ProviderRuntime::new(bad, "read")
            .step(&ProviderEvent::Start {
                settings: serde_json::json!({})
            })
            .is_err());
        assert!(
            ProviderOutput::parse("models", json!([{"id":"model","headers":{}}]), "p:m:m", "")
                .is_err()
        );
    }

    #[test]
    fn provider_runtime_validates_output_shapes() {
        let parse =
            |v| ProviderOutput::parse("balance", v, "pack:main:wallet", "https://site.test");
        for bad in [
            json!({"unit":"USD"}),
            json!({"remaining":null,"unit":"USD"}),
            json!({"remaining":"NaN","unit":"USD"}),
            json!({"remaining":0,"unit":""}),
            json!({"remaining":0,"unit":"USD","unlimited":true}),
            json!({"remaining":5,"unit":"USD","source_url":"file:///tmp"}),
            json!({"remaining":0,"unit":"USD","expires_at":"yesterday"}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
        let ProviderOutput::Balance(zero) = parse(json!({"remaining":0,"unit":"CNY"})).unwrap()
        else {
            panic!()
        };
        assert_eq!(zero.remaining, Some(0.0));
        let ProviderOutput::Balance(infinite) =
            parse(json!({"unlimited":true,"unit":"USD"})).unwrap()
        else {
            panic!()
        };
        assert!(infinite.remaining.is_none() && infinite.unlimited);
        assert!(
            ProviderOutput::parse("usage", json!({"remaining":10,"unit":"USD"}), "p:m:u", "")
                .is_err()
        );
        assert!(
            ProviderOutput::parse("models", json!([{"id":"m"},{"id":"m"}]), "p:m:m", "").is_err()
        );
    }
}
