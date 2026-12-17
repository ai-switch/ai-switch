import type { BuiltinPluginDescriptor, PipelineConfig, PipelineTarget, RegisteredProvider } from "./api/types";

export type FeatureRecipe = {
  id: string;
  label: string;
  help: string;
  targets: PipelineTarget[];
  provider?: string;
  recommended?: boolean;
};
export type FeatureView = Omit<FeatureRecipe, "targets"> & {
  state: "on" | "off" | "mixed" | "bypassed" | "unavailable";
  conflict: boolean;
  customized: boolean;
  group: "compat" | "retry" | "stream" | "health" | "extensions";
  targets: (PipelineTarget & { descriptor?: BuiltinPluginDescriptor })[];
};
export type FeatureEdit = { enabled: boolean } | (Pick<PipelineTarget, "lane" | "plugin_id"> & { field: string; value: unknown });
const lanes = ["request", "response", "recovery"] as const;
const targetKey = (target: PipelineTarget) => `${target.lane}:${target.plugin_id}`;
const common: Record<string, readonly string[]> = {
  "builtin.recovery.retry": ["retry_count", "retry_interval_ms", "failover_enabled"],
  "builtin.recovery.stream": ["stream_continue_enabled", "stream_continue_max", "stream_salvage_enabled"],
  "builtin.recovery.accountHealth": ["cooldown_enabled", "cooldown_seconds", "error_status_enabled"],
};

export function featureRecipes(pipeline: PipelineConfig, catalog: BuiltinPluginDescriptor[], provider?: RegisteredProvider): FeatureRecipe[] {
  const recipes: FeatureRecipe[] = [];
  if (provider?.available) {
    for (const f of provider.features) {
      if (f.kind !== "pipeline") continue;
      recipes.push({ id: f.id, label: f.label || f.id, help: f.help || "", targets: f.targets,
        provider: provider.label, recommended: f.enabled_by_default });
    }
  }
  const claimed = new Set(recipes.flatMap(r => r.targets.map(targetKey)));
  // Project unclaimed targets (including missing packs) once. Never add a
  // second switch for an instance already owned by a provider recipe.
  const remaining = new Map<string, FeatureRecipe>();
  const add = (lane: PipelineTarget["lane"], id: string, d?: BuiltinPluginDescriptor) => {
    if (claimed.has(`${lane}:${id}`)) return;
    claimed.add(`${lane}:${id}`);
    if (!remaining.has(id)) remaining.set(id, { id, label: d?.name || id, help: d?.description || "", targets: [] });
    const fields = (d?.config_fields ?? []).map(f => f.key).filter(key => !common[id] || common[id].includes(key));
    remaining.get(id)!.targets.push({ lane, plugin_id: id, fields });
  };
  for (const d of catalog) {
    if (d.lane === "both") { add("request", d.id, d); add("response", d.id, d); }
    else add(d.lane, d.id, d);
  }
  for (const lane of lanes) for (const p of pipeline[lane]?.chain ?? []) add(lane, p.id);
  return [...recipes, ...remaining.values()];
}

function groupFor(targets: FeatureView["targets"]): FeatureView["group"] {
  for (const target of targets) {
    const domain = target.descriptor?.policy_domain || target.descriptor?.rule_editor;
    if (domain === "retry" || target.plugin_id === "builtin.recovery.retry") return "retry";
    if (domain === "stream" || target.plugin_id === "builtin.recovery.stream") return "stream";
    if (domain === "health" || target.plugin_id === "builtin.recovery.accountHealth") return "health";
  }
  return targets.some(t => t.plugin_id.startsWith("builtin.")) ? "compat" : "extensions";
}

/** No persisted feature state: the current chain is the source of truth on every render. */
export function describeFeatures(pipeline: PipelineConfig, catalog: BuiltinPluginDescriptor[], recipes: FeatureRecipe[]): FeatureView[] {
  const descriptors = new Map(catalog.map(d => [d.id, d]));
  const claims = new Map<string, number>();
  for (const r of recipes) for (const t of r.targets) claims.set(targetKey(t), (claims.get(targetKey(t)) ?? 0) + 1);
  return recipes.map(recipe => {
    let enabled = 0, bypassed = false, missing = false, conflict = false, customized = false;
    const targets = recipe.targets.map(t => {
      const descriptor = descriptors.get(t.plugin_id);
      const lane = pipeline[t.lane];
      const items = lane?.chain.filter(p => p.id === t.plugin_id) ?? [];
      const item = items[0];
      if (item?.enabled) enabled++;
      if (lane?.mode === "passthrough") bypassed = true;
      if (items.length > 1 || claims.get(targetKey(t)) !== 1 || new Set(t.fields).size !== t.fields.length) conflict = true;
      if (!descriptor || (descriptor.lane !== t.lane && !(descriptor.lane === "both" && t.lane !== "recovery")) ||
          t.fields.some(key => !descriptor.config_fields.some(f => f.key === key))) missing = true;
      if (item && Object.keys(item.config).some(key => {
        if (t.fields.includes(key)) return false;
        const value = item.config[key];
        if (key === "retry_class_limits" && value && typeof value === "object" && Object.values(value).every(n => n == null)) return false;
        if (key === "legacy_matching" && !value) return false;
        return JSON.stringify(value) !== JSON.stringify(descriptor?.defaults?.[key]);
      })) customized = true;
      return { ...t, descriptor };
    });
    const state = missing || conflict || !targets.length ? "unavailable" : bypassed ? "bypassed"
      : !enabled ? "off" : enabled === targets.length ? "on" : "mixed";
    return { ...recipe, targets, state, conflict, customized, group: groupFor(targets) };
  });
}

/** Only replace the changed direction/instance; unknown config, disabled
 * instances and the order of all other stages survive the round trip. */
export function editFeature(pipeline: PipelineConfig, view: FeatureView, edit: FeatureEdit): PipelineConfig {
  if (view.state === "unavailable" || view.state === "bypassed") return pipeline;
  let next = pipeline;
  for (const target of view.targets) {
    const { lane, plugin_id: id } = target;
    const direction = next[lane] ?? { mode: "process", chain: [] };
    if (direction.mode === "passthrough") return pipeline;
    const item = direction.chain.find(p => p.id === id);
    let chain;
    if ("enabled" in edit) {
      if (!!item?.enabled === edit.enabled) continue;
      chain = item ? direction.chain.map(p => p === item ? { ...p, enabled: edit.enabled } : p)
        : [...direction.chain, { id, enabled: true, config: structuredClone(target.descriptor?.defaults ?? {}) }];
    } else {
      if (!item || edit.lane !== lane || edit.plugin_id !== id || !target.fields.includes(edit.field)) continue;
      chain = direction.chain.map(p => p === item ? { ...p, config: { ...p.config, [edit.field]: edit.value } } : p);
    }
    next = { ...next, [lane]: { ...direction, chain } };
  }
  return next;
}
