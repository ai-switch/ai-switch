//! Restricted QuickJS hook host. Scripts run with a stack limit, a wall-clock
//! interrupt and a bounded effect queue; only the `host.log` capability is
//! exposed. No filesystem, network or credential API exists in the sandbox.

use super::plugin_actions::{self, HostEffect};
use super::plugin_host::HookOutcome;
use rquickjs::{Context, Runtime};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const HOOK_TIMEOUT: Duration = Duration::from_millis(50);

fn js_literal(value: &Value) -> Result<String, String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    serde_json::to_string(&text).map_err(|error| error.to_string())
}

/// Run a middleware script. The script must define `handle(event, config, host)`.
pub fn execute_script(
    script: &str,
    hook: &str,
    event: &Value,
    config: &Value,
) -> Result<HookOutcome, String> {
    if script.len() > plugin_actions::MAX_SCRIPT_BYTES {
        return Err("middleware script exceeds 256 KiB".to_string());
    }
    if !super::plugin_contract::stage_matches(
        hook,
        hook.split('.').next().unwrap_or(hook),
    ) {
        return Err(format!("hook {hook} is not allowed"));
    }
    let runtime = Runtime::new().map_err(|error| format!("JS runtime unavailable: {error}"))?;
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + HOOK_TIMEOUT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime)
        .map_err(|error| format!("JS context unavailable: {error}"))?;

    let event_literal = js_literal(event)?;
    let config_literal = js_literal(config)?;
    let wrapped = format!(
        "const __event = JSON.parse({event_literal});\n\
         const __config = JSON.parse({config_literal});\n\
         const __effects = [];\n\
         const host = {{ log: (message) => {{ if (__effects.length < {max}) __effects.push({{action:'log', target:String(message)}}); }} }};\n\
         {script}\n\
         const __result = (typeof handle === 'function') ? handle(__event, __config, host) : __event;\n\
         JSON.stringify({{ value: __result === undefined ? null : __result, effects: __effects }});",
        max = plugin_actions::MAX_EFFECTS_PER_HOOK,
    );

    let output: String = context.with(|ctx| ctx.eval(wrapped))
        .map_err(|error| format!("middleware script failed: {error}"))?;
    let parsed: Value = serde_json::from_str(&output)
        .map_err(|error| format!("middleware returned invalid JSON: {error}"))?;
    let effects: Vec<HostEffect> = serde_json::from_value(
        parsed.get("effects").cloned().unwrap_or(json!([])),
    )
    .map_err(|error| format!("invalid middleware effects: {error}"))?;
    let capabilities: Vec<String> = config
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    plugin_actions::validate_effects(&effects, &capabilities)
        .map_err(|error| format!("effect rejected: {error}"))?;
    Ok(HookOutcome {
        value: parsed.get("value").cloned().unwrap_or(Value::Null),
        effects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_host_runs_a_bounded_script() {
        let outcome = execute_script(
            "function handle(event, config, host) { host.log('ok'); return { ...event, tagged: true }; }",
            "request.transform",
            &json!({"a": 1}),
            &json!({"capabilities": ["log"]}),
        )
        .unwrap();
        assert_eq!(outcome.value["tagged"], true);
        assert_eq!(outcome.effects.len(), 1);
    }

    #[test]
    fn js_host_rejects_unauthorized_effect() {
        let outcome = execute_script(
            "function handle(event, config, host) { host.log('x'); return event; }",
            "request.transform",
            &json!({}),
            &json!({}),
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn js_host_bounds_infinite_loop() {
        let outcome = execute_script(
            "function handle() { while (true) {} }",
            "response.transform",
            &json!({}),
            &json!({}),
        );
        assert!(outcome.is_err());
    }

    #[test]
    fn js_host_rejects_oversized_script() {
        let script = " ".repeat(plugin_actions::MAX_SCRIPT_BYTES + 1);
        assert!(execute_script(&script, "request.transform", &json!({}), &json!({})).is_err());
    }
}
