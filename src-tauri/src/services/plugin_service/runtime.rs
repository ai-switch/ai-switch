//! Installed middleware bindings for the current process. No directory scans or disk reads
//! on the gateway hot path; an invocation keeps one immutable script/descriptor pair.
use super::{
    invalid, packs_dir, read_file, AppError, AppPaths, BuiltinPluginDescriptor, InstallInfo,
    InstalledPack, PluginManifest,
};
use crate::services::{plugin_actions, plugin_contract, plugin_host, plugin_js_host};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Default)]
struct Bindings {
    root: PathBuf,
    active: HashMap<String, Arc<Package>>,
}
static BINDINGS: LazyLock<RwLock<Bindings>> = LazyLock::new(Default::default);

pub(crate) struct Package {
    pub descriptor: BuiltinPluginDescriptor,
    script: String,
}

pub(super) fn fingerprint(manifest: &[u8], script: &[u8]) -> String {
    let mut hash = Sha256::new();
    for bytes in [manifest, script] {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    format!("{:x}", hash.finalize())
}

pub(super) fn verified(
    dir: &Path,
    bytes: &[u8],
    manifest: &PluginManifest,
    info: &InstallInfo,
) -> Result<Package, AppError> {
    let changed = || invalid("本地中间件内容已变化，请核对后重新安装。");
    if info.source != "local" {
        return Err(changed());
    }
    let descriptor = manifest.middleware_descriptor().ok_or_else(changed)?;
    let script = read_file(dir, "middleware.js", plugin_actions::MAX_SCRIPT_BYTES)?;
    if info.fingerprint.as_ref() != Some(&fingerprint(bytes, &script)) {
        return Err(changed());
    }
    Ok(Package {
        descriptor,
        script: String::from_utf8(script).map_err(|_| changed())?,
    })
}

fn load(paths: &AppPaths, id: &str) -> Option<Arc<Package>> {
    let pack = InstalledPack::read(paths, id).ok()?;
    if !pack.info.enabled {
        return None;
    }
    if pack.manifest.schema_version == 1 {
        if super::has_pin(&super::trust_file(paths, id)).ok()? || pack.info.installation.is_some() {
            return None;
        }
        return verified(&pack.dir, &pack.bytes, &pack.manifest, &pack.info)
            .ok()
            .map(Arc::new);
    }
    let mut descriptor = pack.manifest.middleware_descriptor()?;
    let pinned = pack.verify(paths, true).ok()??;
    // Provider defaults are materialized when a new instance is added. Only
    // the runtime copy is stripped; the catalog still serves the new defaults.
    descriptor.defaults.clear();
    for field in &mut descriptor.config_fields {
        field.default = None;
    }
    Some(Arc::new(Package {
        descriptor,
        script: String::from_utf8(pinned.middleware?).ok()?,
    }))
}

pub(super) fn configure(paths: &AppPaths) {
    let root = packs_dir(paths);
    let mut active = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if let Some(package) = load(paths, &id) {
                active.insert(id, package);
            }
        }
    }
    *BINDINGS.write().unwrap_or_else(|e| e.into_inner()) = Bindings { root, active };
}

pub(super) fn refresh(paths: &AppPaths, id: &str) {
    let root = packs_dir(paths);
    if BINDINGS.read().unwrap_or_else(|e| e.into_inner()).root != root {
        return;
    }
    let package = load(paths, id);
    let mut bindings = BINDINGS.write().unwrap_or_else(|e| e.into_inner());
    if let Some(package) = package {
        bindings.active.insert(id.to_owned(), package);
    } else {
        bindings.active.remove(id);
    }
}

pub(crate) fn loaded(id: &str) -> Option<Arc<Package>> {
    let key = id.strip_prefix("pack:")?;
    BINDINGS.read().ok()?.active.get(key).cloned()
}

impl Package {
    pub(crate) fn invoke(
        &self,
        hook: &str,
        event: &Value,
        context: &Value,
        config: &Value,
    ) -> Option<plugin_js_host::OtHookResult> {
        let d = &self.descriptor;
        if !d.hooks.as_ref()?.iter().any(|h| h == hook) || config.get("script").is_some() {
            return None;
        }
        let required = match hook {
            "onRequest" | "onRequestHeaders" => "request.transform",
            "onResponse" | "onResponseHeaders" => "response.transform",
            "onStreamEvent" => "stream.transform",
            "policy" => "policy.configure",
            // Lifecycle commands are checked against this exact binding before use.
            "onFailure" | "onComplete" => "",
            _ => return None,
        };
        let capabilities = d.capabilities.as_deref().unwrap_or_default();
        if !required.is_empty() && !capabilities.iter().any(|c| c == required) {
            return None;
        }
        let mut merged = d.defaults.clone();
        if let Some(cfg) = config.as_object() {
            merged.extend(cfg.clone());
        }
        plugin_contract::validate_config(d, &merged).ok()?;
        if let (Some(editor), Some(rules)) = (d.rule_editor.as_deref(), merged.get("rules")) {
            crate::services::failure_rules::ot::validate_for_editor(editor, rules).ok()?;
        }
        plugin_js_host::execute_ot_hook_with_capabilities(
            &self.script,
            hook,
            event,
            context,
            &Value::Object(merged),
            &d.id,
            capabilities,
        )
        .map_err(|_| plugin_host::record_host_diagnostic(&d.id, "middleware", "hook failed"))
        .ok()
    }
}
