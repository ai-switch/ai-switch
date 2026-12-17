import type {
  BuiltinPluginDescriptor, PluginAccountUsage, PluginRegistryEntry, PluginSummary, RegisteredProvider,
} from "../../lib/api/types";
import accountHealth from "../../../examples/middleware/account-health/plugin.json";
import requestHeader from "../../../examples/middleware/request-header/plugin.json";
import responseTransform from "../../../examples/middleware/response-transform/plugin.json";
import retry from "../../../examples/middleware/retry-on-custom-error/plugin.json";

// Only display manifest data. Scripts in examples are never imported or run.
export const samples = [
  ["account-health", accountHealth], ["request-header", requestHeader],
  ["response-transform", responseTransform], ["retry-on-custom-error", retry],
] as const;

export type LocalPlugin = {
  key: string;
  name: string;
  description: string;
  search: string;
  count: number;
  providers: RegisteredProvider[];
} & ({ builtin: BuiltinPluginDescriptor; pack?: never } | { pack: PluginSummary; builtin?: never });

export function localPlugins(builtins: BuiltinPluginDescriptor[], packs: PluginSummary[], providers: RegisteredProvider[], accounts: PluginAccountUsage[]) {
  const byProvider = new Map(providers.map((p) => [p.id, p.pack_id]));
  const counts = new Map<string, number>();
  const references = new Map<string, number>();
  for (const account of accounts) {
    const enabled = new Set(account.enabled);
    const owner = byProvider.get(account.provider);
    if (owner) enabled.add(`pack:${owner}`);
    for (const id of enabled) counts.set(id, (counts.get(id) ?? 0) + 1);
    for (const id of new Set([...enabled, ...account.disabled])) {
      if (id.startsWith("pack:")) references.set(id.slice(5), (references.get(id.slice(5)) ?? 0) + 1);
    }
  }
  const items: LocalPlugin[] = [];
  for (const builtin of builtins) {
    const { id, name, description, lane, capabilities, hooks, config_fields, limitations } = builtin;
    const search = [name, id, description, lane, limitations, ...capabilities ?? [], ...hooks ?? [],
      ...config_fields.map((f) => `${f.label} ${f.key}`)].join(" ");
    items.push({ key: id, name, description, builtin, providers: [], search, count: counts.get(id) ?? 0 });
  }
  for (const pack of packs) {
    const { id, name, description = "", author, middleware_descriptor: middleware } = pack;
    const key = `pack:${id}`;
    const contributed = providers.filter((p) => p.pack_id === id);
    const search = [name, id, description, author, ...middleware?.capabilities ?? [], ...middleware?.hooks ?? [],
      ...contributed.flatMap((p) => [p.label, p.id, ...p.hosts.map((h) => h.hostname),
        ...p.features.flatMap((f) => [f.id, f.kind, f.label,
          ...(f.kind === "pipeline" ? f.targets.map(t => t.plugin_id) : f.requests?.map(r => r.origin) ?? []),
          ...(f.kind === "balance" ? f.drivers : []),
        ])])].join(" ");
    items.push({ key, name, description, pack, providers: contributed, search, count: pack.enabled ? counts.get(key) ?? 0 : 0 });
  }
  return { items, references };
}

export function matches(search: string, query: string) {
  const text = search.toLowerCase();
  return query.trim().toLowerCase().split(/\s+/).every((part) => text.includes(part));
}
export function matchesRegistry(entry: PluginRegistryEntry, query: string) {
  return matches([entry.id, entry.name, entry.description, entry.repository, ...entry.tags].join(" "), query);
}
