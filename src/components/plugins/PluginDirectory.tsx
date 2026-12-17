import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, Github, LoaderCircle } from "lucide-react";
import { useState, type FormEvent } from "react";
import { readPluginRegistry } from "../../lib/api/client";
import type { PluginRegistryEntry, PluginRegistryIndex } from "../../lib/api/types";
import { useI18n } from "../../lib/i18n";
import { openExternal } from "../../lib/openExternal";
import { matches, matchesRegistry, samples } from "./catalog";

type Directory = { repo: string; index: PluginRegistryIndex };
const directoryKey = ["plugin-directory"];
const storageKey = "ai-switch.plugin-registry.repository";
const action = "inline-flex items-center justify-center gap-1.5 rounded-lg bg-white px-3 py-2 text-xs font-semibold text-stone-700 ring-1 ring-stone-200 hover:bg-stone-50 disabled:opacity-50";

function lastRepository() {
  try { return window.localStorage.getItem(storageKey) ?? ""; } catch { return ""; }
}

export function usePluginDirectory() {
  const client = useQueryClient();
  // One in-memory snapshot across screen visits. Persist only the repository
  // name, never fetch remotely until the user requests a refresh.
  const [current, setCurrent] = useState(() => client.getQueryData<Directory>(directoryKey));
  const [repository, setRepository] = useState(() => current?.repo ?? lastRepository());
  const read = useMutation({
    mutationFn: (repo: string) => readPluginRegistry(repo), retry: false,
    onSuccess(index, repo) {
      const next = { index, repo };
      setCurrent(next);
      client.setQueryData(directoryKey, next);
      try { localStorage.setItem(storageKey, repo); } catch { /* Session-only if storage is disabled. */ }
    },
  });
  const disconnect = () => {
    read.reset();
    setCurrent(undefined);
    setRepository("");
    client.removeQueries({queryKey: directoryKey});
    try { localStorage.removeItem(storageKey); } catch { /* No persistent state available. */ }
  };
  return { current, repository, setRepository, read, disconnect };
}

export function ProjectLink({ name, url }: { name: string; url: string }) {
  const { t } = useI18n();
  const [failed, setFailed] = useState(false);
  return <div className="flex shrink-0 flex-col gap-1">
    <button className={action} type="button" aria-label={t("plugins.source", { name })}
      onClick={async () => {
        setFailed(false);
        try { await openExternal(url); } catch { setFailed(true); }
      }}>{t("plugins.view")}<ExternalLink size={13} aria-hidden /></button>
    {failed && <span className="text-xs text-red-700" role="alert">{t("plugins.linkFail")}</span>}
  </div>;
}

export function CommunityRow({ entry, count, rank, installed }: {
  entry: PluginRegistryEntry; count?: number; rank?: number; installed: boolean;
}) {
  const { t, language } = useI18n();
  return <li className="flex flex-wrap items-center gap-3 rounded-xl bg-white p-4 text-xs text-stone-600 ring-1 ring-stone-200">
    {rank !== undefined && <span className="w-6 text-center font-mono text-base text-stone-500">{rank}</span>}
    <div className="min-w-0 flex-1 basis-44 space-y-1 break-words">
      <div className="flex flex-wrap items-center gap-2">
        <strong className="text-sm text-stone-900">{entry.name}</strong><span>v{entry.version}</span>
        {installed && <span className="text-emerald-700">{t("plugins.packs")}</span>}
      </div>
      <p>{entry.description}</p><p className="text-stone-500">{[entry.repository, ...entry.tags].join(" · ")}</p>
    </div>
    {count !== undefined && <span className="font-medium tabular-nums text-stone-800">{t("plugins.downloads", {count: count.toLocaleString(language)})}</span>}
    <ProjectLink name={entry.name} url={`https://github.com/${entry.repository}`} />
  </li>;
}

export function Discovery({ directory, query, installed }: {
  directory: ReturnType<typeof usePluginDirectory>; query: string; installed: Set<string>;
}) {
  const { t, language } = useI18n();
  const { current, repository, setRepository, read, disconnect } = directory;
  const load = (event: FormEvent) => {
    event.preventDefault();
    if (!repository.trim() || read.isPending) return;
    read.mutate(repository.trim());
  };
  const entries = current?.index.plugins.filter((entry) => matchesRegistry(entry, query)) ?? [];
  const examples = samples.filter(([, sample]) => matches([sample.id, sample.name, sample.author, sample.description,
    ...sample.contributes.middleware.descriptor.capabilities, ...sample.contributes.middleware.descriptor.hooks].join(" "), query));
  return <div className="space-y-4">
    <section className="space-y-2 rounded-xl bg-white p-4 ring-1 ring-stone-200">
      <h2 className="flex items-center gap-2 text-sm font-semibold text-stone-900"><Github size={17} aria-hidden />{t("plugins.community")}</h2>
      <p className="text-xs leading-5 text-stone-600">{t("plugins.indexHint")}</p>
      <form className="flex flex-wrap items-center gap-2" onSubmit={load}>
        <input type="text" className="h-9 min-w-0 flex-1 basis-52 rounded-lg bg-stone-50 px-3 text-xs text-stone-900 ring-1 ring-stone-200" aria-label={t("plugins.registry")}
          autoCapitalize="none" spellCheck={false} value={repository} disabled={read.isPending} placeholder="owner/repository" maxLength={140}
          onChange={(e) => { setRepository(e.target.value); read.reset(); }} />
        <button className="inline-flex items-center gap-2 rounded-lg bg-stone-900 px-3 py-2 text-xs font-semibold text-white disabled:opacity-50" type="submit" disabled={read.isPending || !repository.trim()}>
          {read.isPending && <LoaderCircle size={14} className="animate-spin" aria-hidden />}{t("plugins.load")}
        </button>
        {current && <button type="button" onClick={disconnect} disabled={read.isPending} className={action}>{t("plugins.unlink")}</button>}
      </form>
      {read.error && <p role="alert" className="text-xs text-red-700">{t((read.error as {code?:string}).code === "plugin.registry_invalid" ? "plugins.invalidRepo" : "plugins.loadFail")}</p>}
      {current && <p className="break-words text-xs text-stone-600">{t("plugins.asOf",{ repo:current.repo, time:new Date(current.index.generated_at).toLocaleString(language) })}</p>}
    </section>
    {current && <ul className="list-none space-y-2 p-0" aria-label={t("plugins.community")}>
      {entries.map((entry) => <CommunityRow key={entry.id} entry={entry} installed={installed.has(entry.id)} count={entry.downloads ?? undefined} />)}
      {!entries.length && <li className="text-xs text-stone-500">{t("plugins.empty")}</li>}
    </ul>}
    {examples.length > 0 && <section className="space-y-2">
      <h2 className="text-sm font-semibold text-stone-900">{t("plugins.examples")}</h2>
      <p className="text-xs text-stone-600">{t("plugins.sampleHint")}</p>
      <div className="grid gap-3 md:grid-cols-2">
        {examples.map(([path, sample]) => <article className="flex flex-col items-start gap-2 rounded-xl bg-white p-4 ring-1 ring-stone-200" key={sample.id}>
          <h3 className="text-sm font-semibold text-stone-900">{sample.name}</h3>
          <p className="flex-1 text-xs leading-5 text-stone-600">{sample.description}</p>
          <p className="break-all font-mono text-[11px] text-stone-500">examples/middleware/{path}</p>
          <ProjectLink name={sample.name} url={`https://github.com/ootools/otools-ai-switch/tree/main/examples/middleware/${path}`} />
        </article>)}
      </div>
    </section>}
    {!examples.length && !current && <p className="text-xs text-stone-500">{t("plugins.empty")}</p>}
  </div>;
}
