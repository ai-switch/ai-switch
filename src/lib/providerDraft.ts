import type { ProviderCatalog, ProviderDraft, ProviderDraftInput, ProviderMatch, ProviderPreview, RegisteredProvider } from "./api/types";
import { accountSourceFilters, apiAccountProviders } from "./accountProviders";

export type ProviderChoice = { value: string; label: string; kind: "api"; available: boolean };

export function providerChoices(catalog: ProviderCatalog | undefined, storedIds: readonly string[]): ProviderChoice[] {
  const choices = new Map<string, ProviderChoice>();
  for (const item of apiAccountProviders) choices.set(item.value, { ...item, kind: "api", available: true });
  for (const p of catalog?.providers ?? []) {
    if (p.kind === "api" && p.available) choices.set(p.id, { value: p.id, label: p.label, kind: "api", available: true });
  }
  for (const id of storedIds) {
    if (!id || choices.has(id)) continue;
    const known = catalog?.providers.find((p) => p.id === id);
    choices.set(id, { value: id, label: `${known?.label ?? id}（不可用）`, kind: "api", available: false });
  }
  return [...choices.values()];
}

export function sourceFilters(choices: ProviderChoice[]) {
  return [
    ...accountSourceFilters,
    ...choices.filter((c) => !accountSourceFilters.some((f) => f.provider === c.value))
      .map((c) => ({ key: c.value, kind: c.kind, provider: c.value, label: c.label })),
  ];
}

export type ProviderDraftState = {
  scope: string;
  baseUrl: string;
  revision: string;
  selected: string | null;
  suggestion: string | null;
  existing: boolean;
  manual: boolean;
  ambiguous: boolean;
};

export function initialProviderDraft(id: string, baseUrl: string, revision: string, current?: string): ProviderDraftState {
  return { scope: JSON.stringify([id, baseUrl, revision]), baseUrl, revision, selected: current ?? null,
    suggestion: null, existing: current !== undefined, manual: false, ambiguous: false };
}

type ProviderDraftEvent =
  | { type: "manual"; value: string }
  | { type: "match"; scope: string; result: ProviderMatch };

export function reduceProviderDraft(state: ProviderDraftState, event: ProviderDraftEvent): ProviderDraftState {
  if (event.type === "manual") return { ...state, manual: true, selected: event.value, suggestion: null, ambiguous: false };
  if (state.manual || state.scope !== event.scope || event.result.revision !== state.revision) return state;
  const suggestion = event.result.status === "unique" ? event.result.selected : null;
  return { ...state, selected: state.existing ? state.selected : suggestion, suggestion, ambiguous: event.result.status === "ambiguous" };
}

export function draftForSave(input: ProviderDraftInput, preview: ProviderPreview): ProviderDraft {
  if (preview.conflicts.length || input.template_version !== preview.template_version) {
    throw new Error("供应商配置存在冲突，请重新预览。");
  }
  return { ...structuredClone(input), revision: preview.revision, base_revision: preview.base_revision };
}

export function templateInput(provider: RegisteredProvider, baseUrl: string, manual: boolean, credentialId?: string, selected?: readonly string[]): ProviderDraftInput {
  return {
    provider: provider.id, selection: manual ? "manual" : "auto", template_version: provider.template_version,
    base_url: baseUrl.trim(), ...(credentialId ? { credential_id: credentialId } : {}),
    // A recommendation is copied only at creation; an existing account must
    // explicitly opt into each change, including on a template version bump.
    changes: provider.features.filter((f) => f.kind === "pipeline" &&
      (selected ? selected.includes(f.id) : !credentialId && f.enabled_by_default))
      .map(({ id }) => ({ id, enabled: true })),
  };
}
