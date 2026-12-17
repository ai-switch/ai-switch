import { useQuery } from "@tanstack/react-query";
import { Boxes, ChevronDown, Compass, Download, Package, Puzzle, Search, Trophy, X } from "lucide-react";
import { useMemo, useState } from "react";
import { accountProviderCatalog, listBuiltinPlugins, pluginAccountUsage, pluginPackList } from "../lib/api/client";
import { useI18n } from "../lib/i18n";
import { PluginsSettings } from "../components/settings/PluginsSettings";
import { PluginAccounts } from "../components/plugins/PluginAccounts";
import { CommunityRow, Discovery, usePluginDirectory } from "../components/plugins/PluginDirectory";
import { localPlugins, matches, matchesRegistry } from "../components/plugins/catalog";

const views = [
  ["library", Boxes], ["discover", Compass], ["rank", Trophy], ["install", Download],
] as const;
type View = typeof views[number][0];
type Ranking = "localRank" | "week" | "total";
const menu = "inline-flex min-h-8 items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs font-semibold motion-control focus-visible:outline-blue-500";
const active = "bg-stone-900 text-white";
const inactive = "text-stone-600 hover:bg-stone-100 hover:text-stone-900";
const action = `${menu} bg-white text-stone-700 ring-1 ring-stone-200 hover:bg-stone-50`;

export function PluginsScreen({ onOpenProvider }: { onOpenProvider?: (provider: string) => void }) {
  const { t, language } = useI18n();
  const [view, setView] = useState<View>("library");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("all");
  const [rank, setRank] = useState<Ranking>("localRank");
  const [expanded, setExpanded] = useState<string>();
  const [packId, setPackId] = useState<string>();
  const directory = usePluginDirectory();
  const builtins = useQuery({ queryKey: ["builtin-plugins"], queryFn: listBuiltinPlugins });
  const packs = useQuery({ queryKey: ["plugin-packs"], queryFn: pluginPackList });
  const catalog = useQuery({ queryKey: ["account-provider-catalog"], queryFn: accountProviderCatalog });
  const usage = useQuery({ queryKey: ["plugin-account-usage"], queryFn: pluginAccountUsage, staleTime: 0 });
  const queries = [builtins, packs, catalog, usage];
  const failed = queries.filter((q) => q.isError);
  const loading = queries.some((q) => q.isPending);
  const { items, references } = useMemo(() => localPlugins(builtins.data ?? [], packs.data ?? [], catalog.data?.providers ?? [], usage.data ?? []),
    [builtins.data, packs.data, catalog.data, usage.data]);
  const installed = new Set(packs.data?.map((p) => p.id));
  const visible = items.filter((p) => matches(p.search, query) && (view !== "library" || filter === "all" || (filter === "builtins" ? p.builtin : p.pack)));
  const ranked = items.filter((item) => item.count > 0).sort((a, b) => b.count - a.count || a.key.localeCompare(b.key));
  const metric = rank === "week" ? "downloads_7d" : "downloads";
  const community = (directory.current?.index.plugins ?? []).filter((entry) => entry[metric] != null)
    .sort((a, b) => b[metric]! - a[metric]! || a.id.localeCompare(b.id));
  const local = view === "library" || (view === "rank" && rank === "localRank");
  const display = view === "rank" ? ranked.filter((p) => matches(p.search, query)) : visible;
  const navigate = (next: View, id?: string) => {
    setView(next);
    setPackId(id);
    setExpanded(undefined);
    if (next === "rank" && !directory.current) setRank("localRank");
  };

  return <section className="mx-auto max-w-6xl space-y-3 pb-6" aria-label={t("plugins.title")}>
    <header className="space-y-4 rounded-xl bg-white p-4 shadow-sm ring-1 ring-stone-200">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <span className="grid h-10 w-10 shrink-0 place-items-center rounded-xl bg-stone-900 text-white"><Puzzle size={20} aria-hidden /></span>
          <div><h1 className="text-base font-semibold text-stone-950">{t("plugins.title")}</h1>
            <p className="mt-0.5 text-xs leading-5 text-stone-600">{t("plugins.subtitle")}</p></div>
        </div>
        {view !== "install" && <div className="flex h-9 min-w-0 flex-1 basis-60 items-center gap-2 rounded-lg bg-stone-50 px-3 text-stone-500 ring-1 ring-stone-200 focus-within:ring-2 focus-within:ring-blue-400 sm:max-w-sm">
          <Search size={15} aria-hidden />
          <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} aria-label={t("plugins.search")}
            placeholder={t("plugins.hint")} className="min-w-0 flex-1 border-0 bg-transparent text-xs text-stone-900 outline-none" />
          {query && <button type="button" aria-label={t("plugins.clear")} onClick={() => setQuery("")}><X size={14} aria-hidden /></button>}
        </div>}
      </div>
      <nav aria-label={t("plugins.title")} className="flex flex-wrap items-center gap-1">
        {views.map(([key, Icon]) => <button type="button" key={key} aria-pressed={view === key} onClick={() => navigate(key)}
          className={`${menu} ${view === key ? active : inactive}`}><Icon size={15} aria-hidden/>{t(`plugins.${key}`)}</button>)}
      </nav>
    </header>
    {!!failed.length && <div className="flex items-center gap-3 rounded-lg bg-amber-50 p-3 text-xs text-amber-900" role="alert">
      {t("plugins.loadError")}<button type="button" className="font-semibold underline" onClick={() => failed.forEach((q) => void q.refetch())}>{t("plugins.retry")}</button>
    </div>}
    {view === "install" && <PluginsSettings initialId={packId} usage={usage.isSuccess && catalog.isSuccess ? references : undefined}/>}
    {view === "discover" && <Discovery directory={directory} installed={installed} query={query}/>}
    {view === "library" && <div className="flex flex-wrap items-center gap-1" role="group" aria-label={t("plugins.filter")}>
      {(["all", "builtins", "packs"] as const).map((key) => <button type="button" key={key} aria-pressed={filter === key}
        className={`${menu} ${filter === key ? "bg-white text-stone-900 shadow-sm ring-1 ring-stone-200" : inactive}`}
        onClick={() => setFilter(key)}>{t(`plugins.${key}`)}<span aria-hidden className="font-mono text-stone-500">{key === "all" ? items.length : items.filter((p) => key === "packs" ? p.pack : p.builtin).length}</span></button>)}
    </div>}
    {view === "rank" && <div className="space-y-3 rounded-xl bg-white p-3 text-xs leading-5 text-stone-600 ring-1 ring-stone-200">
      <div role="group" aria-label={t("plugins.rank")} className="flex flex-wrap gap-1">
        {(["localRank", "week", "total"] as const).map((key) => <button type="button" key={key} aria-pressed={rank === key}
          className={`${menu} ${rank === key ? active : inactive}`} onClick={() => setRank(key)}>{t(`plugins.${key}`)}</button>)}
      </div>
      <p>{t(rank === "localRank" ? "plugins.localMetric" : "plugins.rankHint")}</p>
      {directory.current ? rank !== "localRank" && <p className="break-words">{t("plugins.asOf", {repo:directory.current.repo, time:new Date(directory.current.index.generated_at).toLocaleString(language)})}</p>
        : <button type="button" className="text-left font-medium text-blue-700 underline" onClick={() => navigate("discover")}>{t("plugins.noRegistry")}</button>}
    </div>}
    {view === "rank" && rank !== "localRank" && directory.current && <>
      <ol className="list-none space-y-2 p-0" aria-label={t("plugins.remoteRank")}>
        {community.map((entry, i) => matchesRegistry(entry, query) && <CommunityRow key={entry.id} entry={entry} installed={installed.has(entry.id)} rank={i+1} count={entry[metric]!} />)}
      </ol>
      {!community.some((entry) => matchesRegistry(entry, query)) && <p className="p-4 text-center text-sm text-stone-600">{t(community.length ? "plugins.empty" : "plugins.noStats")}</p>}
    </>}
    {local && <>
      {loading && <p role="status" className="text-xs text-stone-600">{t("plugins.loading")}</p>}
      {!loading && !display.length && !failed.length && <p className="rounded-xl bg-white p-6 text-center text-sm text-stone-600">{t(view === "rank" && !ranked.length ? "plugins.noUsage" : "plugins.empty")}</p>}
      <ol aria-label={t(view === "rank" ? "plugins.localRank" : "plugins.library")} className="list-none space-y-2 p-0">
        {display.map((item) => {
          const { builtin, pack } = item;
          const open = expanded === item.key;
          return <li key={item.key} className="rounded-xl bg-white p-4 text-xs text-stone-600 ring-1 ring-stone-200">
            <div className="flex flex-wrap items-center gap-3">
              {view === "rank" ? <span className="w-6 text-center font-mono text-base text-stone-500">{ranked.indexOf(item)+1}</span>
                : <span className="grid h-9 w-9 shrink-0 place-items-center rounded-lg bg-stone-100 text-stone-600">{builtin ? <Puzzle size={17} aria-hidden/> : <Package size={17} aria-hidden/>}</span>}
              <div className="min-w-0 flex-1 basis-56 space-y-1 break-words">
                <div className="flex flex-wrap items-center gap-2"><strong className="text-sm text-stone-950">{item.name}</strong>
                  <span className="rounded-md bg-stone-100 px-2 py-0.5 text-[11px] text-stone-600">{builtin ? t("plugins.builtins") : [pack.author, `v${pack.version}`].filter(Boolean).join(" · ")}</span>
                  {pack && <span className={pack.enabled ? "text-emerald-700" : "text-stone-500"}>{t(pack.enabled ? "settings.plugins.enabled" : "settings.plugins.disabled")}</span>}
                </div>
                <p className="leading-5">{item.description}</p>
                {item.providers.map((p) => <div className="flex flex-wrap items-center gap-2" key={p.id}>
                  <button type="button" className="text-left font-semibold text-blue-700 underline" aria-label={t("plugins.providerAccounts", {name:p.label})}
                    disabled={!onOpenProvider} onClick={() => onOpenProvider?.(p.id)}>{p.label}</button>
                  <span>{[...p.hosts.map((h) => h.include_subdomains ? `*.${h.hostname}` : h.hostname), ...p.features.flatMap((f) => f.kind === "balance" ? f.drivers : [f.label || f.id])].join(" · ")}</span>
                </div>)}
              </div>
              {usage.isSuccess && <span className="font-medium tabular-nums text-stone-700">{t("plugins.count", {count:item.count})}</span>}
              {builtin ? <button type="button" className={action} aria-expanded={open} aria-label={t("plugins.manage", {name:item.name})}
                onClick={() => setExpanded(open ? undefined : item.key)}>{t("plugins.manageLabel")}<ChevronDown aria-hidden size={14} className={open ? "rotate-180" : ""}/></button>
                : <button type="button" className={action} onClick={() => navigate("install",pack.id)} aria-label={t("plugins.manage", {name:item.name})}>{t("account.pipeline.configure")}</button>}
            </div>
            {builtin && open && usage.isSuccess && <PluginAccounts plugin={builtin} accounts={usage.data} onOpenProvider={onOpenProvider}/>}
          </li>;
        })}
      </ol>
    </>}
  </section>;
}
