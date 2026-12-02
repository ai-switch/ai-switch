//! Provider-aware OAuth launch plans. Plans are data: they describe how a
//! provider would be started without containing tokens, callbacks or secrets,
//! and are validated before a staged session is created.

use crate::services::staged_oauth::StagedVendor;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderLaunchPlan {
    pub vendor: StagedVendor,
    pub method: String,
    /// Executable name, not an absolute path supplied by a remote caller.
    pub executable: Option<&'static str>,
    pub callback_mode: &'static str,
    pub pkce_required: bool,
    pub notes: &'static str,
}

pub fn provider_launch_plan(
    vendor: StagedVendor,
    method: &str,
) -> Result<ProviderLaunchPlan, String> {
    let plan = match (vendor, method) {
        (StagedVendor::Codex, "browser" | "cli") => ProviderLaunchPlan {
            vendor,
            method: method.to_string(),
            executable: Some("codex"),
            callback_mode: "loopback",
            pkce_required: false,
            notes: "Codex uses the official CLI login protocol; no third party token is read.",
        },
        (StagedVendor::Claude, "setup-token" | "browser") => ProviderLaunchPlan {
            vendor,
            method: method.to_string(),
            executable: None,
            callback_mode: "browser",
            pkce_required: false,
            notes: "Claude uses the official setup-token browser flow.",
        },
        (StagedVendor::Gemini, "installed-app" | "browser") => ProviderLaunchPlan {
            vendor,
            method: method.to_string(),
            executable: None,
            callback_mode: "loopback",
            pkce_required: true,
            notes: "Gemini uses an installed-app PKCE loopback callback.",
        },
        (StagedVendor::Grok, "terminal") => ProviderLaunchPlan {
            vendor,
            method: method.to_string(),
            executable: None,
            callback_mode: "terminal",
            pkce_required: false,
            notes: "Grok is isolated from inherited GROK_AUTH environment variables.",
        },
        _ => return Err(format!("unsupported oauth method for {}: {method}", vendor.as_str())),
    };
    Ok(plan)
}

/// Session input must name a supported provider/method pair; this is checked
/// before any state is allocated.
pub fn validate_launch_request(vendor: StagedVendor, method: &str) -> Result<(), String> {
    provider_launch_plan(vendor, method).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_plans_are_specific() {
        let gemini = provider_launch_plan(StagedVendor::Gemini, "installed-app").unwrap();
        assert!(gemini.pkce_required);
        assert_eq!(gemini.callback_mode, "loopback");
        let grok = provider_launch_plan(StagedVendor::Grok, "terminal").unwrap();
        assert_eq!(grok.executable, None);
        assert!(!grok.notes.contains("sk-"));
    }

    #[test]
    fn unsupported_methods_are_rejected() {
        assert!(validate_launch_request(StagedVendor::Codex, "installed-app").is_err());
        assert!(validate_launch_request(StagedVendor::Grok, "browser").is_err());
        assert!(validate_launch_request(StagedVendor::Claude, "setup-token").is_ok());
    }
}
