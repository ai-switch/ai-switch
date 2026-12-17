import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { setBuiltinAccountPlugin } from "../../lib/api/client";
import type { BuiltinAccountToggle, BuiltinPluginDescriptor, PluginAccountUsage } from "../../lib/api/types";
import { useI18n } from "../../lib/i18n";
import { accountSourceFilters } from "../../lib/accountProviders";
import { matches } from "./catalog";

export function PluginAccounts({ plugin, accounts, onOpenProvider }: {
  plugin: BuiltinPluginDescriptor;
  accounts: PluginAccountUsage[];
  onOpenProvider?: (provider: string) => void;
}) {
  const { t } = useI18n();
  const client = useQueryClient();
  const [query, setQuery] = useState("");
  const usageKey = ["plugin-account-usage"];
  const change = useMutation({
    mutationFn: (input: BuiltinAccountToggle) => setBuiltinAccountPlugin(input),
    retry: false,
    onSuccess: (saved) => {
      client.setQueryData<PluginAccountUsage[]>(usageKey, (prev) => prev?.map((row) => row.id === saved.id ? saved : row));
      for (const prefix of ["route-credential-page", "route-credentials-all", "route-pool", "route-config-stale"]) {
        void client.invalidateQueries({ queryKey: [prefix] });
      }
    },
    onError: () => client.invalidateQueries({ queryKey: usageKey }),
  });
  const shown = accounts.filter((a) => matches(`${a.name} ${a.provider}`, query));
  const sources = new Set(shown.map((account) => account.provider));
  const stale = (change.error as {code?: string} | null)?.code === "plugin.account_stale";
  return (
    <section aria-label={t("plugins.detail", { name: plugin.name })} className="mt-3 space-y-3 rounded-lg bg-stone-50 p-3 text-xs text-stone-700">
      {plugin.limitations && <p className="whitespace-pre-line leading-5">{plugin.limitations}</p>}
      {plugin.capabilities?.length ? <p className="break-words text-stone-600">{t("plugins.permissions")} · {plugin.capabilities.join(", ")}</p> : null}
      <p className="font-medium leading-5">{t("plugins.perAccount")}</p>
      {change.error && <p role="alert" className="text-red-700">{t(stale ? "plugins.conflict" : "plugins.failed")}</p>}
      {accounts.length > 5 && <input className="h-8 w-full rounded-md bg-white px-2 ring-1 ring-stone-200" type="search"
        aria-label={t("plugins.filterAccounts")} placeholder={t("plugins.filterAccounts")} value={query} onChange={(e) => setQuery(e.target.value)} />}
      {onOpenProvider && <div className="flex flex-wrap gap-3">
        {accountSourceFilters.map(({ provider, label }) => provider && sources.has(provider) && (
          <button type="button" key={provider} className="font-semibold text-blue-700 underline"
            aria-label={t("plugins.providerAccounts", { name: label })} onClick={() => onOpenProvider(provider)}>{label}</button>
        ))}
      </div>}
      <div className="max-h-64 space-y-1 overflow-y-auto p-0.5">
        {shown.length === 0 && <p>{t("plugins.noAccounts")}</p>}
        {shown.map((account) => {
          const bypassed = account.bypassed.some((lane) => plugin.lane === lane || (plugin.lane === "both" && lane !== "recovery"));
          const enabled = account.enabled.includes(plugin.id);
          const pending = change.isPending && change.variables?.id === account.id;
          const status = !account.editable ? "plugins.invalid" : bypassed ? "plugins.bypass" : pending ? "plugins.saving"
            : enabled ? "settings.plugins.enabled" : "settings.plugins.disabled";
          return <label key={account.id} className="flex flex-wrap items-center gap-2 rounded-md bg-white px-3 py-2">
            <span className="min-w-0 flex-1 break-words font-medium">{account.name}<span className="ml-2 text-stone-500">{account.provider}</span></span>
            <span className="text-stone-600">{t(status)}</span>
            <input type="checkbox" role="switch" aria-label={account.name} checked={enabled} className="h-4 w-4 cursor-pointer accent-stone-900 disabled:cursor-not-allowed"
              disabled={bypassed || !account.editable || change.isPending}
              onChange={(e) => change.mutate({ id: account.id, revision: account.revision, plugin_id: plugin.id, enabled: e.target.checked })} />
          </label>;
        })}
      </div>
    </section>
  );
}
