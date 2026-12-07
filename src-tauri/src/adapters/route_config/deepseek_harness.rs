use super::{
    existing_text, generated_invalid, invalid_existing_config, ClientModel, RouteConfigInput,
    RouteConfigPathContext, TargetAdapter, TargetInspection,
};
use crate::{error::AppError, models::platform::PlatformId};
use serde_yaml::{Mapping, Value};
use std::path::{Path, PathBuf};

pub(super) struct DeepSeekHarnessAdapter {
    platform: PlatformId,
    /// Provider ID used in the yaml file
    provider_id: &'static str,
    display_name: &'static str,
    /// Which profile this variant writes, if any.
    ///
    /// `None` keeps the legacy `~/.dsh/settings.yaml` document that dsh read up
    /// to 0.1.6. `Some(profile)` writes that profile's patch document,
    /// `~/.dsh/profiles/<profile>/cordis.patch.yml`: from 0.1.7 on dsh stopped
    /// treating `settings.yaml` as a live source — it is imported once and
    /// renamed to `settings.yaml.imported` — and persists providers as a patch
    /// entry on the running profile instead.
    ///
    /// The official desktop app is a second install with its own `desktop`
    /// profile (the CLI runs `web`), so it needs its own target rather than
    /// just a different path: the two profiles hold different documents.
    profile: Option<&'static str>,
    /// Companion writer for deepseek-acp's own settings document.
    acp: bool,
}

impl DeepSeekHarnessAdapter {
    pub(super) const fn codex() -> Self {
        Self {
            platform: PlatformId::Codex,
            provider_id: "ai-switch-codex",
            display_name: "AI Switch (Codex)",
            profile: None,
            acp: false,
        }
    }

    pub(super) const fn claude() -> Self {
        Self {
            platform: PlatformId::Claude,
            provider_id: "ai-switch-claude",
            display_name: "AI Switch (Claude)",
            profile: None,
            acp: false,
        }
    }

    /// Hidden companion targets which keep the bridge's own settings current.
    pub(super) const fn acp_codex() -> Self {
        Self {
            platform: PlatformId::Codex,
            provider_id: "ai-switch-codex",
            display_name: "AI Switch (Codex)",
            profile: None,
            acp: true,
        }
    }

    pub(super) const fn acp_claude() -> Self {
        Self {
            platform: PlatformId::Claude,
            provider_id: "ai-switch-claude",
            display_name: "AI Switch (Claude)",
            profile: None,
            acp: true,
        }
    }

    /// The CLI runs the `web` profile; DSH 0.2 no longer reads its legacy
    /// settings as a live provider source.
    pub(super) const fn web_codex() -> Self {
        Self {
            platform: PlatformId::Codex,
            provider_id: "ai-switch-codex",
            display_name: "AI Switch (Codex)",
            profile: Some("web"),
            acp: false,
        }
    }

    pub(super) const fn web_claude() -> Self {
        Self {
            platform: PlatformId::Claude,
            provider_id: "ai-switch-claude",
            display_name: "AI Switch (Claude)",
            profile: Some("web"),
            acp: false,
        }
    }

    /// The official desktop app (`apps/desktop` in
    /// deepseek-ai/deepseek-harness) runs its own `desktop` profile, so its
    /// providers live in a different document from the `web` profile the CLI
    /// uses — even though both share `~/.dsh`.
    pub(super) const fn desktop_codex() -> Self {
        Self {
            platform: PlatformId::Codex,
            provider_id: "ai-switch-codex",
            display_name: "AI Switch (Codex)",
            profile: Some("desktop"),
            acp: false,
        }
    }

    pub(super) const fn desktop_claude() -> Self {
        Self {
            platform: PlatformId::Claude,
            provider_id: "ai-switch-claude",
            display_name: "AI Switch (Claude)",
            profile: Some("desktop"),
            acp: false,
        }
    }

    fn base_url(&self, base_url: &str) -> String {
        let trimmed = base_url.trim().trim_end_matches('/');
        // Always append /v1 for OpenAI-compatible API
        if trimmed
            .rsplit('/')
            .next()
            .is_some_and(|segment| segment.eq_ignore_ascii_case("v1"))
        {
            return trimmed.to_string();
        }
        format!("{trimmed}/v1")
    }

    /// Which platform, if any, has claimed this provider entry.
    fn claimed_platform(entry: &Value) -> Option<&str> {
        entry
            .get("aiSwitch")
            .and_then(|marker| marker.get("platform"))
            .and_then(Value::as_str)
    }

    /// Which provider entry to write into: ours by marker, else an entry that
    /// already points at this proxy and no sibling platform has claimed.
    fn adoption_target(&self, providers: &Mapping, input: &RouteConfigInput) -> Option<String> {
        // First check for our managed marker
        if let Some(key) = providers.iter().find_map(|(key, entry)| {
            let managed = entry
                .get("aiSwitch")
                .and_then(|v| v.get("managed"))
                .and_then(Value::as_bool)
                == Some(true);
            let platform =
                Self::claimed_platform(entry).is_some_and(|value| value == self.platform.as_str());
            (managed && platform).then(|| key.as_str().map(str::to_string))?
        }) {
            return Some(key);
        }

        // Fall back to an entry already aimed at this proxy. Both platforms render
        // the same `/v1` base URL — unlike zcode, an OpenAI-compatible client has
        // no per-platform suffix to tell them apart — and `apiKeyEnv` is a constant
        // this adapter writes itself, so neither can disambiguate. Without the
        // platform check below, writing claude after codex adopted the codex entry
        // and rewrote it, `ai-switch-claude` never appeared, and the next codex
        // write flipped it back: the two platforms could not coexist and every
        // write silently destroyed the other one's provider.
        let expected_base = self.base_url(&input.base_url);
        providers.iter().find_map(|(key, entry)| {
            let base_matches = entry
                .get("baseURL")
                .and_then(Value::as_str)
                .map(|value| value.trim().trim_end_matches('/'))
                .is_some_and(|value| value == expected_base);
            // An unmarked entry is fair game — the user aimed it here, and the
            // write stamps it, so the sibling platform skips it from then on.
            let claimed_by_sibling =
                Self::claimed_platform(entry).is_some_and(|value| value != self.platform.as_str());
            (base_matches && !claimed_by_sibling).then(|| key.as_str().map(str::to_string))?
        })
    }

    /// One `models[]` entry per advertised model.
    ///
    /// `contextWindow` is the harness's own key for a model's capacity
    /// (`@deepseek-ai/dsh-llm-pi-ai`, `modelFields`), and it is worth writing
    /// because the harness has no other way to learn it: our route is a
    /// hand-declared provider, so nothing in its installed catalog describes
    /// these ids and every model would silently fall back to the route-level
    /// `defaultContextWindow`. A pool serving 1M would then be compacted at 256K
    /// here while the Codex CLI, which reads the same numbers from the catalog
    /// endpoint, used the full window.
    ///
    /// `maxTokens` is deliberately left out. It reads like the sibling of
    /// ZCode's `limit.output`, but the harness treats an explicitly configured
    /// `maxTokens` as that model's per-request output cap rather than as
    /// metadata — writing our generic 128K would change what goes out on the
    /// wire for every relay, including ones that cannot honour it.
    fn model_entries(&self, models: &[ClientModel]) -> Vec<Value> {
        models
            .iter()
            .map(|model| {
                let mut entry = Mapping::new();
                entry.insert(
                    Value::String("id".to_string()),
                    Value::String(model.id.clone()),
                );
                entry.insert(
                    Value::String("contextWindow".to_string()),
                    Value::Number(model.context_window.into()),
                );
                if !model.reasoning_levels.is_empty() {
                    let mut efforts = Mapping::new();
                    efforts.insert(Value::String("off".to_string()), Value::Null);
                    for level in &model.reasoning_levels {
                        let key = if level == "ultra" {
                            "max"
                        } else {
                            level.as_str()
                        };
                        efforts.insert(
                            Value::String(key.to_string()),
                            Value::String(key.to_string()),
                        );
                    }
                    entry.insert(
                        Value::String("reasoningEfforts".to_string()),
                        Value::Mapping(efforts),
                    );
                }
                Value::Mapping(entry)
            })
            .collect()
    }

    /// Build the provider record we own, preserving any user-edited
    /// `displayName`.
    ///
    /// Shared by both config stores: the record shape is identical whether it
    /// hangs off `llm-pi-ai.providers` in `settings.yaml` or off the
    /// `llm-pi-ai` patch entry's `config.providers` in a profile document.
    fn provider_record(&self, existing: Option<&Mapping>, input: &RouteConfigInput) -> Mapping {
        let mut record = existing.cloned().unwrap_or_else(Mapping::new);

        // Keep user-edited displayName if present
        let display_name = record
            .get(&Value::String("displayName".to_string()))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(self.display_name)
            .to_string();

        record.insert(
            Value::String("displayName".to_string()),
            Value::String(display_name),
        );
        // The route authenticates with an `Authorization` header rather than
        // `apiKeyEnv`.
        //
        // `apiKeyEnv` is not a literal key: it is a *credential reference*, an
        // env-var-shaped name the harness resolves per request across its `env`,
        // `file` (`~/.dsh/.credentials.yaml` `refs:`), `project-env` and
        // `user-env` layers. Writing `apiKeyEnv: AI_SWITCH_API_KEY` while nothing
        // supplies that name leaves a dangling reference, and a named-but-
        // unresolvable reference fails the request with `MISSING_CREDENTIAL`
        // before any header is tried — so the old entry could never authenticate.
        //
        // A route naming no credential is deliberately unauthenticated and hands
        // the requirement to the protocol, and pi-ai's OpenAI-compatible
        // implementation accepts an `Authorization` header of its own. Profile
        // headers reach the request with only `user-agent` reserved for the
        // harness's own attribution, so this is the one mechanism that needs
        // neither an exported variable nor a write into the harness credential
        // store.
        record.remove(&Value::String("apiKeyEnv".to_string()));
        let mut headers = record
            .get(&Value::String("headers".to_string()))
            .and_then(Value::as_mapping)
            .cloned()
            .unwrap_or_else(Mapping::new);
        headers.insert(
            Value::String("Authorization".to_string()),
            Value::String(format!("Bearer {}", input.route_proxy_key)),
        );
        record.insert(
            Value::String("headers".to_string()),
            Value::Mapping(headers),
        );
        record.insert(
            Value::String("api".to_string()),
            Value::String("openai-completions".to_string()),
        );
        record.insert(
            Value::String("baseURL".to_string()),
            Value::String(self.base_url(&input.base_url)),
        );

        // Add models
        let model_list = Value::Sequence(self.model_entries(&input.client_models));
        record.insert(Value::String("models".to_string()), model_list);

        // Add managed marker
        let mut ai_switch = Mapping::new();
        ai_switch.insert(Value::String("managed".to_string()), Value::Bool(true));
        ai_switch.insert(
            Value::String("platform".to_string()),
            Value::String(self.platform.as_str().to_string()),
        );
        record.insert(
            Value::String("aiSwitch".to_string()),
            Value::Mapping(ai_switch),
        );
        record
    }

    /// Pick the provider id to write — adopting an existing entry already aimed
    /// at this proxy — and build the record to store under it.
    fn provider_for(&self, providers: &Mapping, input: &RouteConfigInput) -> (String, Mapping) {
        let provider_id = self
            .adoption_target(providers, input)
            .unwrap_or_else(|| self.provider_id.to_string());
        let existing = providers
            .get(&Value::String(provider_id.clone()))
            .and_then(Value::as_mapping)
            .cloned();
        let record = self.provider_record(existing.as_ref(), input);
        (provider_id, record)
    }

    /// Whether an already-resolved `providers` mapping carries our managed
    /// marker for this adapter's platform.
    fn holds_managed_platform(&self, providers: &Mapping) -> bool {
        providers.values().any(|entry| {
            entry
                .get("aiSwitch")
                .and_then(|marker| marker.get("managed"))
                .and_then(Value::as_bool)
                == Some(true)
                && entry
                    .get("aiSwitch")
                    .and_then(|marker| marker.get("platform"))
                    .and_then(Value::as_str)
                    .is_some_and(|value| value == self.platform.as_str())
        })
    }

    /// The legacy `~/.dsh/settings.yaml` document: a mapping whose
    /// `llm-pi-ai.providers` holds one entry per provider.
    fn render_provider_document(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        let mut config = match existing {
            Some(bytes) => {
                let content = existing_text(path, "YAML", bytes)?;
                if content.trim().is_empty() {
                    Value::Mapping(Mapping::new())
                } else {
                    serde_yaml::from_str(content)
                        .map_err(|_| invalid_existing_config(path, "YAML", "syntax is invalid"))?
                }
            }
            None => Value::Mapping(Mapping::new()),
        };

        let root = config
            .as_mapping_mut()
            .ok_or_else(|| invalid_existing_config(path, "YAML", "root value must be a mapping"))?;

        // Ensure llm-pi-ai section exists
        if !root.contains_key(&Value::String("llm-pi-ai".to_string())) {
            root.insert(
                Value::String("llm-pi-ai".to_string()),
                Value::Mapping(Mapping::new()),
            );
        }
        let llm_pi_ai = root
            .get_mut(&Value::String("llm-pi-ai".to_string()))
            .and_then(Value::as_mapping_mut)
            .ok_or_else(|| invalid_existing_config(path, "YAML", "llm-pi-ai must be a mapping"))?;

        // Ensure providers section exists
        if !llm_pi_ai.contains_key(&Value::String("providers".to_string())) {
            llm_pi_ai.insert(
                Value::String("providers".to_string()),
                Value::Mapping(Mapping::new()),
            );
        }
        let providers = llm_pi_ai
            .get_mut(&Value::String("providers".to_string()))
            .and_then(Value::as_mapping_mut)
            .ok_or_else(|| {
                invalid_existing_config(path, "YAML", "llm-pi-ai.providers must be a mapping")
            })?;

        let (provider_id, provider_entry) = self.provider_for(providers, input);
        providers.insert(Value::String(provider_id), Value::Mapping(provider_entry));

        let rendered =
            serde_yaml::to_string(&config).map_err(|_| generated_invalid(path, "YAML"))?;
        let _validated: Value =
            serde_yaml::from_str(&rendered).map_err(|_| generated_invalid(path, "YAML"))?;
        Ok(rendered.into_bytes())
    }

    /// A profile patch document: a YAML *sequence* of cordis patch entries,
    /// where model providers hang off the `llm-pi-ai` entry's `config.providers`.
    ///
    /// The patch layer replaces the whole `config` of the row it targets, so a
    /// second `- id: llm-pi-ai` row would silently discard one of the two
    /// providers — and a save from the harness UI would drop one as well. Every
    /// write therefore merges into the single existing row rather than appending
    /// a sibling.
    fn render_profile_patch(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        let mut entries = match existing {
            Some(bytes) => {
                let content = existing_text(path, "YAML", bytes)?;
                if content.trim().is_empty() {
                    Vec::new()
                } else {
                    let parsed: Value = serde_yaml::from_str(content)
                        .map_err(|_| invalid_existing_config(path, "YAML", "syntax is invalid"))?;
                    parsed.as_sequence().cloned().ok_or_else(|| {
                        invalid_existing_config(
                            path,
                            "YAML",
                            "root value must be a sequence of cordis patch entries",
                        )
                    })?
                }
            }
            None => Vec::new(),
        };

        // A patch document may hold only one row per id.
        let index = entries
            .iter()
            .position(|entry| entry.get("id").and_then(Value::as_str) == Some("llm-pi-ai"));

        let mut entry = match index {
            Some(index) => entries.remove(index),
            None => {
                let mut created = Mapping::new();
                created.insert(
                    Value::String("id".to_string()),
                    Value::String("llm-pi-ai".to_string()),
                );
                created.insert(
                    Value::String("name".to_string()),
                    Value::String("@deepseek-ai/dsh-llm-pi-ai".to_string()),
                );
                Value::Mapping(created)
            }
        };

        {
            let entry_map = entry.as_mapping_mut().ok_or_else(|| {
                invalid_existing_config(path, "YAML", "llm-pi-ai entry must be a mapping")
            })?;
            if !entry_map.contains_key(&Value::String("config".to_string())) {
                entry_map.insert(
                    Value::String("config".to_string()),
                    Value::Mapping(Mapping::new()),
                );
            }
            let config = entry_map
                .get_mut(&Value::String("config".to_string()))
                .and_then(Value::as_mapping_mut)
                .ok_or_else(|| {
                    invalid_existing_config(path, "YAML", "llm-pi-ai.config must be a mapping")
                })?;
            if !config.contains_key(&Value::String("providers".to_string())) {
                config.insert(
                    Value::String("providers".to_string()),
                    Value::Mapping(Mapping::new()),
                );
            }
            let providers = config
                .get_mut(&Value::String("providers".to_string()))
                .and_then(Value::as_mapping_mut)
                .ok_or_else(|| {
                    invalid_existing_config(
                        path,
                        "YAML",
                        "llm-pi-ai.config.providers must be a mapping",
                    )
                })?;

            let (provider_id, provider_entry) = self.provider_for(providers, input);
            providers.insert(Value::String(provider_id), Value::Mapping(provider_entry));
        }

        // Put the row back where it was rather than at the end, so a write does
        // not reshuffle entries the user ordered by hand.
        match index {
            Some(index) => entries.insert(index, entry),
            None => entries.push(entry),
        }

        let rendered =
            serde_yaml::to_string(&entries).map_err(|_| generated_invalid(path, "YAML"))?;
        let _validated: Value =
            serde_yaml::from_str(&rendered).map_err(|_| generated_invalid(path, "YAML"))?;
        Ok(rendered.into_bytes())
    }
}

impl TargetAdapter for DeepSeekHarnessAdapter {
    fn target_key(&self) -> &'static str {
        match (self.acp, self.profile, self.platform) {
            (true, _, PlatformId::Codex) => "deepseek_harness_acp_codex",
            (true, _, PlatformId::Claude) => "deepseek_harness_acp_claude",
            (false, Some("web"), PlatformId::Codex) => "deepseek_harness_web_codex",
            (false, Some("web"), PlatformId::Claude) => "deepseek_harness_web_claude",
            (false, Some(_), PlatformId::Codex) => "deepseek_harness_desktop_codex",
            (false, Some(_), PlatformId::Claude) => "deepseek_harness_desktop_claude",
            (false, None, PlatformId::Codex) => "deepseek_harness_codex",
            (false, None, PlatformId::Claude) => "deepseek_harness_claude",
            _ => unreachable!(),
        }
    }

    fn client_key(&self) -> &'static str {
        if self.profile.is_some_and(|profile| profile != "web") {
            "deepseek_harness_desktop"
        } else {
            "deepseek_harness"
        }
    }

    fn client_display_name(&self) -> &'static str {
        if self.acp {
            "DeepSeek Harness (ACP settings)"
        } else if self.profile == Some("web") {
            "DeepSeek Harness (web profile)"
        } else if self.profile.is_some() {
            "DeepSeek Harness (Desktop)"
        } else {
            "DeepSeek Harness"
        }
    }

    fn native(&self) -> bool {
        false
    }

    fn restart_required(&self) -> bool {
        true
    }

    fn requires_client_models(&self) -> bool {
        true
    }

    fn platform(&self) -> PlatformId {
        self.platform
    }

    fn companion_target_keys(&self) -> &'static [&'static str] {
        match (self.acp, self.profile, self.platform) {
            (false, None, PlatformId::Codex) => {
                &["deepseek_harness_acp_codex", "deepseek_harness_web_codex"]
            }
            (false, None, PlatformId::Claude) => {
                &["deepseek_harness_acp_claude", "deepseek_harness_web_claude"]
            }
            _ => &[],
        }
    }

    fn visible_in_setup(&self) -> bool {
        !self.acp && self.profile != Some("web")
    }

    fn resolve_path(&self, home: &Path) -> PathBuf {
        if self.acp {
            return home.join(".dsh").join("deepseek-acp").join("settings.yaml");
        }
        match self.profile {
            // dsh 0.1.7+ keeps a profile's providers in its patch document, not
            // in the home-level `settings.yaml` it no longer reads.
            Some(profile) => home
                .join(".dsh")
                .join("profiles")
                .join(profile)
                .join("cordis.patch.yml"),
            None => home.join(".dsh").join("settings.yaml"),
        }
    }

    fn resolve_path_with_context(&self, home: &Path, paths: &RouteConfigPathContext) -> PathBuf {
        if self.acp {
            return paths
                .deepseek_harness_config_path
                .as_ref()
                .and_then(|path| path.parent())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| home.join(".dsh"))
                .join("deepseek-acp")
                .join("settings.yaml");
        }
        if self.profile.is_some() {
            return self.resolve_path(home);
        }
        paths
            .deepseek_harness_config_path
            .clone()
            .unwrap_or_else(|| self.resolve_path(home))
    }

    /// The legacy `~/.dsh/settings.yaml` document: a mapping whose
    /// `llm-pi-ai.providers` holds one entry per provider.
    fn render(
        &self,
        path: &Path,
        existing: Option<&[u8]>,
        input: &RouteConfigInput,
    ) -> Result<Vec<u8>, AppError> {
        if self.acp {
            self.render_provider_document(path, existing, input)
        } else if self.profile.is_some() {
            self.render_profile_patch(path, existing, input)
        } else {
            self.render_provider_document(path, existing, input)
        }
    }

    fn inspect(&self, _path: &Path, existing: Option<&[u8]>) -> TargetInspection {
        let Some(bytes) = existing else {
            return TargetInspection::missing();
        };
        let Ok(content) = std::str::from_utf8(bytes) else {
            return TargetInspection::invalid();
        };
        let Ok(config) = serde_yaml::from_str::<Value>(content) else {
            return TargetInspection::invalid();
        };

        // Check for the managed marker with a matching platform. The two stores
        // keep providers in different places: `settings.yaml` nests them under
        // `llm-pi-ai.providers`, a profile patch document under the `llm-pi-ai`
        // entry's `config.providers`.
        let managed = if self.profile.is_some() {
            config
                .as_sequence()
                .and_then(|entries| {
                    entries
                        .iter()
                        .find(|entry| entry.get("id").and_then(Value::as_str) == Some("llm-pi-ai"))
                })
                .and_then(|entry| entry.get("config"))
                .and_then(Value::as_mapping)
                .and_then(|patch| patch.get("providers"))
                .and_then(Value::as_mapping)
                .is_some_and(|providers| self.holds_managed_platform(providers))
        } else {
            match config.as_mapping() {
                Some(root) => root
                    .get(&Value::String("llm-pi-ai".to_string()))
                    .and_then(Value::as_mapping)
                    .and_then(|llm| llm.get(&Value::String("providers".to_string())))
                    .and_then(Value::as_mapping)
                    .is_some_and(|providers| self.holds_managed_platform(providers)),
                None => return TargetInspection::invalid(),
            }
        };

        TargetInspection::valid(managed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::route_config::{ClientModel, TargetAdapterRegistry};

    const BASE_URL: &str = "http://127.0.0.1:19527";
    const PROXY_KEY: &str = "sk-ai-switch-test";

    fn input(models: &[&str]) -> RouteConfigInput {
        RouteConfigInput {
            codex_default_model: None,
            base_url: BASE_URL.to_string(),
            route_proxy_key: PROXY_KEY.to_string(),
            route_proxy_key_aliases: Vec::new(),
            claude_env: crate::adapters::route_config::ClaudeEnvPlan::default(),
            codex_keep_login_state: false,
            client_models: models
                .iter()
                .map(|id| ClientModel {
                    id: (*id).to_string(),
                    context_window: 200_000,
                    max_output_tokens: 128_000,
                    reasoning_levels: Vec::new(),
                    supports_image_input: true,
                })
                .collect(),
        }
    }

    fn codex_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_client_and_platform("deepseek_harness", PlatformId::Codex)
            .expect("deepseek_harness codex adapter")
    }

    fn claude_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_client_and_platform("deepseek_harness", PlatformId::Claude)
            .expect("deepseek_harness claude adapter")
    }

    fn render(adapter: &dyn TargetAdapter, existing: Option<&[u8]>, models: &[&str]) -> Value {
        let bytes = adapter
            .render(Path::new("settings.yaml"), existing, &input(models))
            .expect("render");
        serde_yaml::from_slice(&bytes).expect("valid YAML")
    }

    #[test]
    fn both_platforms_coexist_instead_of_overwriting_each_other() {
        // Both platforms render the same `/v1` base URL, so before the adoption
        // fallback checked the platform marker, writing claude adopted the codex
        // entry and rewrote it in place: `ai-switch-claude` never appeared, and the
        // next codex write flipped it back. Every write destroyed the other
        // platform's provider.
        let codex = render(codex_adapter().as_ref(), None, &["gpt-5.5"]);
        let codex_bytes = serde_yaml::to_string(&codex).expect("codex yaml");
        let both = render(
            claude_adapter().as_ref(),
            Some(codex_bytes.as_bytes()),
            &["claude-opus-5"],
        );

        let providers = both["llm-pi-ai"]["providers"]
            .as_mapping()
            .expect("providers");
        assert!(
            providers.contains_key(Value::String("ai-switch-codex".into())),
            "codex provider must survive a claude write: {both:?}"
        );
        assert!(
            providers.contains_key(Value::String("ai-switch-claude".into())),
            "claude must get its own provider: {both:?}"
        );
        assert_eq!(
            both["llm-pi-ai"]["providers"]["ai-switch-codex"]["aiSwitch"]["platform"],
            "codex"
        );
        assert_eq!(
            both["llm-pi-ai"]["providers"]["ai-switch-codex"]["models"][0]["id"],
            "gpt-5.5"
        );
        assert_eq!(
            both["llm-pi-ai"]["providers"]["ai-switch-claude"]["models"][0]["id"],
            "claude-opus-5"
        );

        // And writing codex again must not disturb claude.
        let both_bytes = serde_yaml::to_string(&both).expect("both yaml");
        let again = render(
            codex_adapter().as_ref(),
            Some(both_bytes.as_bytes()),
            &["gpt-5.5"],
        );
        assert_eq!(
            again["llm-pi-ai"]["providers"]["ai-switch-claude"]["models"][0]["id"],
            "claude-opus-5"
        );
        assert_eq!(
            again["llm-pi-ai"]["providers"]["ai-switch-codex"]["models"][0]["id"],
            "gpt-5.5"
        );
    }

    #[test]
    fn render_writes_the_advertised_context_window_per_model() {
        // The harness ships no catalog entry for a hand-declared route, so an
        // entry carrying only an id inherits `defaultContextWindow` (256K) for
        // every model — truncating a 1M pool and over-claiming a 128K one.
        let models = vec![
            ClientModel {
                id: "gpt-5.6-sol".to_string(),
                context_window: 1_000_000,
                max_output_tokens: 128_000,
                reasoning_levels: Vec::new(),
                supports_image_input: true,
            },
            ClientModel {
                id: "gpt-5.5".to_string(),
                context_window: 128_000,
                max_output_tokens: 128_000,
                reasoning_levels: Vec::new(),
                supports_image_input: true,
            },
        ];
        let bytes = codex_adapter()
            .render(
                Path::new("settings.yaml"),
                None,
                &RouteConfigInput {
                    client_models: models,
                    ..input(&[])
                },
            )
            .expect("render");
        let yaml: Value = serde_yaml::from_slice(&bytes).expect("valid YAML");
        let entries = yaml["llm-pi-ai"]["providers"]["ai-switch-codex"]["models"]
            .as_sequence()
            .expect("models");

        assert_eq!(entries[0]["id"], "gpt-5.6-sol");
        assert_eq!(entries[0]["contextWindow"], 1_000_000);
        assert_eq!(entries[1]["id"], "gpt-5.5");
        assert_eq!(entries[1]["contextWindow"], 128_000);
        // An explicit `maxTokens` would become the model's per-request output
        // cap rather than metadata, so the pool's generic number stays out of it.
        assert!(entries[0].get("maxTokens").is_none());
    }

    #[test]
    fn render_writes_selectable_reasoning_efforts() {
        let bytes = codex_adapter()
            .render(
                Path::new("settings.yaml"),
                None,
                &RouteConfigInput {
                    client_models: vec![ClientModel {
                        id: "gpt-5.6-sol".to_string(),
                        context_window: 1_000_000,
                        max_output_tokens: 128_000,
                        reasoning_levels: vec![
                            "low".to_string(),
                            "medium".to_string(),
                            "high".to_string(),
                            "xhigh".to_string(),
                            "max".to_string(),
                            "ultra".to_string(),
                        ],
                        supports_image_input: true,
                    }],
                    ..input(&[])
                },
            )
            .expect("render");
        let yaml: Value = serde_yaml::from_slice(&bytes).expect("valid YAML");
        let efforts =
            &yaml["llm-pi-ai"]["providers"]["ai-switch-codex"]["models"][0]["reasoningEfforts"];

        assert_eq!(efforts["off"], Value::Null);
        assert_eq!(efforts["low"], "low");
        assert_eq!(efforts["medium"], "medium");
        assert_eq!(efforts["high"], "high");
        assert_eq!(efforts["xhigh"], "xhigh");
        assert_eq!(efforts["max"], "max");
        assert!(efforts.get("ultra").is_none());
    }

    #[test]
    fn adapter_identity_declares_deepseek_harness_as_restart_required_non_native() {
        for adapter in [codex_adapter(), claude_adapter()] {
            assert_eq!(adapter.client_key(), "deepseek_harness");
            assert!(!adapter.native());
            assert!(adapter.restart_required());
            assert!(adapter.requires_client_models());
        }
        assert_eq!(codex_adapter().target_key(), "deepseek_harness_codex");
        assert_eq!(claude_adapter().target_key(), "deepseek_harness_claude");
    }

    #[test]
    fn resolved_path_is_dsh_settings_yaml() {
        let home = Path::new("/home/user");
        assert_eq!(
            codex_adapter().resolve_path(home),
            home.join(".dsh").join("settings.yaml")
        );
    }

    #[test]
    fn render_writes_provider_with_managed_marker() {
        let yaml = render(codex_adapter().as_ref(), None, &["gpt-5.6-sol"]);
        let provider = &yaml["llm-pi-ai"]["providers"]["ai-switch-codex"];

        assert_eq!(provider["displayName"], "AI Switch (Codex)");
        // The route authenticates with a header, not a credential reference: a
        // dangling `apiKeyEnv` fails with MISSING_CREDENTIAL before any header is
        // tried, and nothing in this app supplies that reference.
        assert_eq!(
            provider["headers"]["Authorization"],
            "Bearer sk-ai-switch-test"
        );
        assert!(provider.get("apiKeyEnv").is_none());
        assert_eq!(provider["api"], "openai-completions");
        assert_eq!(provider["baseURL"], "http://127.0.0.1:19527/v1");
        assert_eq!(provider["aiSwitch"]["managed"], true);
        assert_eq!(provider["aiSwitch"]["platform"], "codex");
        assert_eq!(provider["models"][0]["id"], "gpt-5.6-sol");
    }

    #[test]
    fn render_preserves_other_providers_and_settings() {
        let existing = br#"
dsh-desktop:
  mode: compatibility
llm-pi-ai:
  providers:
    other-provider:
      displayName: Other
      api: openai-completions
      baseURL: https://example.com
"#;

        let yaml = render(codex_adapter().as_ref(), Some(existing), &["gpt-5.6-sol"]);

        assert_eq!(yaml["dsh-desktop"]["mode"], "compatibility");
        assert_eq!(
            yaml["llm-pi-ai"]["providers"]["other-provider"]["displayName"],
            "Other"
        );
        assert_eq!(
            yaml["llm-pi-ai"]["providers"]["ai-switch-codex"]["headers"]["Authorization"],
            "Bearer sk-ai-switch-test"
        );
    }

    #[test]
    fn a_legacy_dangling_credential_reference_is_replaced_by_the_header() {
        // Entries written before the header fix carry `apiKeyEnv:
        // AI_SWITCH_API_KEY`, a reference nothing in this app ever supplied. It
        // has to be removed, not merely joined by the header: a named-but-
        // unresolvable reference fails the request with MISSING_CREDENTIAL before
        // the header is consulted, so leaving it keeps the route broken.
        let existing = br#"
llm-pi-ai:
  providers:
    ai-switch-codex:
      displayName: AI Switch (Codex)
      apiKeyEnv: AI_SWITCH_API_KEY
      api: openai-completions
      baseURL: http://127.0.0.1:19527/v1
      headers:
        X-User-Added: keep-me
      aiSwitch:
        managed: true
        platform: codex
"#;

        let yaml = render(codex_adapter().as_ref(), Some(existing), &["gpt-5.6-sol"]);
        let provider = &yaml["llm-pi-ai"]["providers"]["ai-switch-codex"];

        assert!(provider.get("apiKeyEnv").is_none());
        assert_eq!(
            provider["headers"]["Authorization"],
            "Bearer sk-ai-switch-test"
        );
        // A header the user added themselves is not collateral damage.
        assert_eq!(provider["headers"]["X-User-Added"], "keep-me");
    }

    #[test]
    fn adoption_claims_managed_entry_for_matching_platform() {
        let existing = br#"
llm-pi-ai:
  providers:
    renamed-entry:
      displayName: My Custom Name
      apiKeyEnv: AI_SWITCH_API_KEY
      api: openai-completions
      baseURL: http://127.0.0.1:1/v1
      aiSwitch:
        managed: true
        platform: codex
"#;

        let yaml = render(codex_adapter().as_ref(), Some(existing), &["gpt-5.6-sol"]);
        let provider = &yaml["llm-pi-ai"]["providers"]["renamed-entry"];

        assert!(yaml["llm-pi-ai"]["providers"]
            .get("ai-switch-codex")
            .is_none());
        assert_eq!(provider["displayName"], "My Custom Name");
        assert_eq!(provider["baseURL"], "http://127.0.0.1:19527/v1");
    }

    #[test]
    fn inspection_filters_by_platform() {
        let path = Path::new("settings.yaml");
        assert_eq!(codex_adapter().inspect(path, None).file_status, "missing");

        let claude_only = br#"
llm-pi-ai:
  providers:
    ai-switch-claude:
      apiKeyEnv: AI_SWITCH_API_KEY
      baseURL: http://127.0.0.1:19527/v1
      aiSwitch:
        managed: true
        platform: claude
"#;

        assert_eq!(
            codex_adapter().inspect(path, Some(claude_only)).file_status,
            "unmanaged"
        );
        assert_eq!(
            claude_adapter()
                .inspect(path, Some(claude_only))
                .file_status,
            "managed"
        );
    }

    fn acp_codex_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_target_key("deepseek_harness_acp_codex")
            .expect("deepseek_harness ACP codex adapter")
    }

    fn acp_claude_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_target_key("deepseek_harness_acp_claude")
            .expect("deepseek_harness ACP claude adapter")
    }

    fn web_codex_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_target_key("deepseek_harness_web_codex")
            .expect("deepseek_harness web codex adapter")
    }

    fn web_claude_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_target_key("deepseek_harness_web_claude")
            .expect("deepseek_harness web claude adapter")
    }

    fn desktop_codex_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_client_and_platform("deepseek_harness_desktop", PlatformId::Codex)
            .expect("deepseek_harness_desktop codex adapter")
    }

    fn desktop_claude_adapter() -> std::sync::Arc<dyn TargetAdapter> {
        TargetAdapterRegistry::new()
            .by_client_and_platform("deepseek_harness_desktop", PlatformId::Claude)
            .expect("deepseek_harness_desktop claude adapter")
    }

    /// The desktop app runs its own `desktop` profile, and from 0.1.7 on dsh
    /// keeps a profile's providers in its patch document rather than in the
    /// home-level `settings.yaml` it no longer reads.
    #[test]
    fn deepseek_cli_companions_are_hidden_and_keep_cli_as_primary() {
        let registry = TargetAdapterRegistry::new();
        assert_eq!(
            codex_adapter().companion_target_keys(),
            &["deepseek_harness_acp_codex", "deepseek_harness_web_codex"]
        );
        assert_eq!(
            claude_adapter().companion_target_keys(),
            &["deepseek_harness_acp_claude", "deepseek_harness_web_claude"]
        );
        for adapter in [desktop_codex_adapter(), desktop_claude_adapter()] {
            assert!(adapter.companion_target_keys().is_empty());
        }
        for adapter in [
            acp_codex_adapter(),
            acp_claude_adapter(),
            web_codex_adapter(),
            web_claude_adapter(),
        ] {
            assert_eq!(adapter.client_key(), "deepseek_harness");
            assert!(!adapter.visible_in_setup());
            assert!(adapter.companion_target_keys().is_empty());
        }
        assert_eq!(
            registry
                .by_client_and_platform("deepseek_harness", PlatformId::Codex)
                .expect("primary CLI adapter")
                .target_key(),
            "deepseek_harness_codex"
        );
        assert_eq!(
            registry
                .clients_for_platform(PlatformId::Codex)
                .iter()
                .filter(|client| client.client_key == "deepseek_harness")
                .count(),
            1
        );
    }

    #[test]
    fn deepseek_acp_and_web_paths_preserve_custom_path_boundaries() {
        let home = Path::new("/home/user");
        let context = RouteConfigPathContext {
            deepseek_harness_config_path: Some(PathBuf::from("/custom/dsh/settings.yaml")),
        };
        assert_eq!(
            acp_codex_adapter().resolve_path(home),
            home.join(".dsh").join("deepseek-acp").join("settings.yaml")
        );
        assert_eq!(
            acp_codex_adapter().resolve_path_with_context(home, &context),
            PathBuf::from("/custom/dsh/deepseek-acp/settings.yaml")
        );
        let web = home.join(".dsh/profiles/web/cordis.patch.yml");
        assert_eq!(web_codex_adapter().resolve_path(home), web);
        assert_eq!(
            web_codex_adapter().resolve_path_with_context(home, &context),
            web
        );
        assert_ne!(web, desktop_codex_adapter().resolve_path(home));
    }

    #[test]
    fn deepseek_acp_render_merges_provider_document_and_keeps_user_data() {
        let existing = br#"
other:
  keeps: this
llm-pi-ai:
  extra: keep-me
  providers:
    hand-added:
      displayName: Hand added
      baseURL: https://example.com
"#;
        let bytes = acp_codex_adapter()
            .render(
                Path::new("settings.yaml"),
                Some(existing),
                &input(&["gpt-6.1-sol"]),
            )
            .expect("render ACP settings");
        let yaml: Value = serde_yaml::from_slice(&bytes).expect("valid YAML");
        assert_eq!(yaml["other"]["keeps"], "this");
        assert_eq!(yaml["llm-pi-ai"]["extra"], "keep-me");
        assert_eq!(
            yaml["llm-pi-ai"]["providers"]["hand-added"]["baseURL"],
            "https://example.com"
        );
        assert_eq!(
            yaml["llm-pi-ai"]["providers"]["ai-switch-codex"]["models"][0]["id"],
            "gpt-6.1-sol"
        );
    }

    #[test]
    fn deepseek_web_patch_merges_codex_and_claude_into_one_plugin_row() {
        let existing = b"- id: some-plugin\n  name: '@deepseek-ai/dsh-schedule'\n";
        let codex = web_codex_adapter()
            .render(
                Path::new("cordis.patch.yml"),
                Some(existing),
                &input(&["gpt-6.1-sol"]),
            )
            .expect("render web profile");
        let claude = web_claude_adapter()
            .render(
                Path::new("cordis.patch.yml"),
                Some(&codex),
                &input(&["claude-opus-5"]),
            )
            .expect("merge claude provider");
        let yaml: Value = serde_yaml::from_slice(&claude).expect("valid YAML");
        let entries = yaml.as_sequence().expect("patch sequence");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["id"], "some-plugin");
        assert_eq!(entries[1]["id"], "llm-pi-ai");
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry["id"] == "llm-pi-ai")
                .count(),
            1
        );
        assert_eq!(
            entries[1]["config"]["providers"]["ai-switch-codex"]["models"][0]["id"],
            "gpt-6.1-sol"
        );
        assert_eq!(
            entries[1]["config"]["providers"]["ai-switch-claude"]["models"][0]["id"],
            "claude-opus-5"
        );
    }

    #[test]
    fn desktop_resolves_to_the_desktop_profile_patch_document() {
        let home = Path::new("/home/user");
        assert_eq!(
            desktop_codex_adapter().resolve_path(home),
            home.join(".dsh")
                .join("profiles")
                .join("desktop")
                .join("cordis.patch.yml")
        );
        // The web/CLI variant keeps writing the legacy document.
        assert_eq!(
            codex_adapter().resolve_path(home),
            home.join(".dsh").join("settings.yaml")
        );
    }

    #[test]
    fn desktop_render_writes_one_cordis_patch_entry() {
        let bytes = desktop_codex_adapter()
            .render(
                Path::new("cordis.patch.yml"),
                None,
                &input(&["gpt-5.6-sol"]),
            )
            .expect("render");
        let parsed: Value = serde_yaml::from_slice(&bytes).expect("valid YAML");
        let entries = parsed.as_sequence().expect("a sequence of patch entries");

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["id"], "llm-pi-ai");
        assert_eq!(entries[0]["name"], "@deepseek-ai/dsh-llm-pi-ai");

        let provider = &entries[0]["config"]["providers"]["ai-switch-codex"];
        assert_eq!(provider["api"], "openai-completions");
        assert_eq!(provider["baseURL"], "http://127.0.0.1:19527/v1");
        assert_eq!(
            provider["headers"]["Authorization"],
            "Bearer sk-ai-switch-test"
        );
        assert_eq!(provider["models"][0]["id"], "gpt-5.6-sol");
        assert_eq!(provider["aiSwitch"]["managed"], true);
        assert_eq!(provider["aiSwitch"]["platform"], "codex");
    }

    /// The patch layer replaces the whole `config` of the row it targets, so a
    /// second `llm-pi-ai` row would silently discard one of the two providers.
    #[test]
    fn desktop_render_merges_into_the_existing_llm_pi_ai_row() {
        let existing = br#"
- id: some-plugin
  name: '@deepseek-ai/dsh-schedule'
- id: llm-pi-ai
  name: '@deepseek-ai/dsh-llm-pi-ai'
  config:
    providers:
      hand-added:
        displayName: Hand added
        baseURL: https://example.com
"#;
        let bytes = desktop_codex_adapter()
            .render(
                Path::new("cordis.patch.yml"),
                Some(existing),
                &input(&["gpt-5.6-sol"]),
            )
            .expect("render");
        let parsed: Value = serde_yaml::from_slice(&bytes).expect("valid YAML");
        let entries = parsed.as_sequence().expect("a sequence of patch entries");

        // Still exactly one llm-pi-ai row, and the sibling row survives.
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.get("id").and_then(Value::as_str) == Some("llm-pi-ai"))
                .count(),
            1
        );
        assert_eq!(entries[0]["id"], "some-plugin");

        let providers = &entries[1]["config"]["providers"];
        assert_eq!(providers["hand-added"]["displayName"], "Hand added");
        assert_eq!(
            providers["ai-switch-codex"]["baseURL"],
            "http://127.0.0.1:19527/v1"
        );
    }

    #[test]
    fn desktop_inspection_reads_the_managed_marker_from_the_patch_entry() {
        let path = Path::new("cordis.patch.yml");
        assert_eq!(
            desktop_codex_adapter().inspect(path, None).file_status,
            "missing"
        );

        let managed = br#"
- id: llm-pi-ai
  config:
    providers:
      ai-switch-codex:
        aiSwitch:
          managed: true
          platform: codex
"#;
        assert_eq!(
            desktop_codex_adapter()
                .inspect(path, Some(managed))
                .file_status,
            "managed"
        );
        assert_eq!(
            desktop_claude_adapter()
                .inspect(path, Some(managed))
                .file_status,
            "unmanaged"
        );
    }
}
