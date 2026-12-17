import { useEffect, useState } from "react";
import { matchAccountProvider, previewAccountProvider } from "../../lib/api/client";
import type { ProviderCatalog, ProviderDraft, ProviderDraftInput, ProviderMatch, ProviderPreview, RegisteredProvider } from "../../lib/api/types";
import { balanceDraftChange, isBuiltinDriver, type RelayBalanceFormState } from "../../lib/relayBalanceForm";
import { draftForSave, initialProviderDraft, providerChoices, reduceProviderDraft, templateInput } from "../../lib/providerDraft";

// Never cache a raw account URL in a shared query key. The scope is private to
// this form and effect cleanup rejects answers after editing, closing or switching.
export function useProviderPicker(catalog: ProviderCatalog | undefined, formId: string | null, baseUrl: string, current?: string) {
  const [manual, setManual] = useState<string | null>(null);
  const [answer, setAnswer] = useState<{ scope: string; result: ProviderMatch }>();
  const [selection, setSelection] = useState<{ scope: string; provider: string; ids: string[] }>();
  const [reviewed, setReviewed] = useState<ProviderDraft>();
  const initial = initialProviderDraft(formId ?? "", baseUrl.trim(), catalog?.revision ?? "", current);
  const scope = initial.scope;
  useEffect(() => { setReviewed(undefined); setSelection(undefined); }, [scope]);
  const canMatch = !!formId && !!catalog?.providers.length && !!initial.baseUrl && manual === null;
  useEffect(() => {
    setManual(null);
    setReviewed(undefined);
    setAnswer(undefined);
  }, [formId]);
  useEffect(() => {
    if (!canMatch) return;
    let active = true;
    const timer = setTimeout(() => {
      matchAccountProvider({ base_url: baseUrl.trim(), manual: null })
        .then((result) => { if (active) setAnswer({ scope, result }); })
        .catch(() => { if (active) setAnswer(undefined); });
    }, 160);
    return () => { active = false; clearTimeout(timer); };
  }, [scope, canMatch, baseUrl]);
  const state = manual !== null ? reduceProviderDraft(initial, { type: "manual", value: manual })
    : answer ? reduceProviderDraft(initial, { type: "match", ...answer }) : initial;
  const selected = state.selected;
  const active = catalog?.providers.find((p) => p.available && p.id === selected);
  const suggestion = catalog?.providers.find((p) => p.available && p.pack_id && p.id === state.suggestion);
  const candidate = state.manual ? active : suggestion ?? active;
  const review = reviewed && reviewed.revision === initial.revision && reviewed.credential_id === formId && reviewed.provider === selected && reviewed?.base_url === initial.baseUrl ? reviewed : undefined;
  const choose = (value: string | null) => {
    setManual(value);
    setSelection(undefined);
    setReviewed(undefined);
    if (value === null) setAnswer(undefined);
  };
  return {
    ...state, active, candidate, review, choose, catalog, current, formId,
    selectedFeatures: active && selection?.scope === scope && selection.provider === active.id ? selection.ids
      : active?.features.filter(f => f.kind === "pipeline" && f.enabled_by_default).map(f => f.id) ?? [],
    selectFeatures(ids: string[]) { if (active) setSelection({ scope, provider: active.id, ids }); },
    apply(draft: ProviderDraft) { setManual(draft.provider); setReviewed(draft); },
    async forEdit(balance: RelayBalanceFormState, changed: boolean, switches: Record<string, boolean>) {
      if (!formId || !active?.pack_id) return review;
      const additions = active.features.filter(f => f.kind !== "pipeline" && f.kind !== "balance" && f.id in switches)
        .map(f => ({ id: f.id, enabled: switches[f.id] }));
      const input = templateInput(active, baseUrl, true, formId);
      input.changes = [...(review?.changes ?? []), ...additions];
      const driver = changed && balance.provider.includes(":") ? balanceDraftChange(active, balance) : undefined;
      if (driver) input.changes.push(driver);
      if (!driver && !additions.length) return review;
      const info = await previewAccountProvider(input);
      if (info.revision !== catalog?.revision) throw new Error("供应商已更新，请重新预览。");
      const next = draftForSave(input, info);
      const details = info.changes.map(c => `${c.id}：${c.before ?? "未设置"} → ${c.after}`).join("\n");
      if (!window.confirm(`仅修改当前账号，联网权限仍需单独确认。\n${details}`)) throw new Error("已取消供应商变更，账号未保存。");
      return { ...next, pipeline_materialized: review?.pipeline_materialized };
    },
    async forCreate(balance: RelayBalanceFormState) {
      // An immediate submit can beat the debounce. Resolve the submitted URL,
      // never reuse a result belonging to an older input or catalog revision.
      if (!catalog && manual === null) {
        throw new Error("供应商目录尚未就绪，请稍后重试或手动选择账号来源。");
      }
      let provider = active;
      if (canMatch) {
        const result = answer?.scope === scope && answer.result.revision === initial.revision
          ? answer.result : await matchAccountProvider({ base_url: initial.baseUrl, manual: null });
        if (result.revision !== initial.revision) throw new Error("供应商已更新，请重新识别。");
        if (result.status === "ambiguous") throw new Error("多个供应商匹配此域名，请手动选择账号来源后再保存。");
        provider = catalog?.providers.find((p) => p.available && p.id === result.selected && result.status === "unique");
      }
      const change = provider?.pack_id ? balanceDraftChange(provider, balance) : undefined;
      if (balance.provider !== "none" && !isBuiltinDriver(balance.provider) && !change) throw new Error("请重新选择当前供应商的余额查询方式。");
      if (balance.provider === "custom" && !change) {
        throw new Error("当前供应商未声明自定义余额查询，请重新选择查询方式。");
      }
      if (!provider?.pack_id) return undefined;
      const ids = selection?.scope === scope && selection.provider === provider.id ? selection.ids : undefined;
      const input = templateInput(provider, baseUrl, state.manual, undefined, ids);
      if (change) input.changes.push(change);
      const info = await previewAccountProvider(input);
      if (info.revision !== catalog?.revision) throw new Error("供应商已更新，请重新识别。");
      return draftForSave(input, info);
    },
  };
}

type Picker = ReturnType<typeof useProviderPicker>;
type StageReview = (draft: ProviderDraft, provider: RegisteredProvider) => boolean;
export function ProviderPicker({ picker, fieldClass, labelClass, savedVersion, stage }: {
  stage?: StageReview;
  picker: Picker; fieldClass: string; labelClass: string; savedVersion?: number;
}) {
  const { catalog, current, selected, existing, active, candidate, choose } = picker;
  const items = providerChoices(catalog, current ? [current] : []);
  const showReview = existing && candidate?.pack_id && (candidate.id !== current || savedVersion !== candidate.template_version);
  return (
    <div className="grid min-w-0 gap-1.5">
      <label className={labelClass}>
        API 账号来源
        <select aria-label={`${existing ? "编辑 " : ""}API 账号来源`} className={`${fieldClass} w-full min-w-0`}
          value={selected ?? ""} onChange={(e) => choose(e.target.value || null)}>
          {!existing && <option value="">自动识别</option>}
          {items.map((item) => <option key={item.value} value={item.value} disabled={!item.available}>{item.label}</option>)}
        </select>
      </label>
      <div className="flex flex-wrap items-center gap-2 text-xs text-stone-600" aria-live="polite">
        {!existing && !picker.manual && active && <span>已根据接口域名识别为 {active.label}</span>}
        {!existing && active && <TemplateOptions provider={active} selected={picker.selectedFeatures} onChange={picker.selectFeatures} />}
        {picker.ambiguous && <span>多个供应商匹配此域名，请手动选择。</span>}
        {picker.manual && <button type="button" className="py-1 font-semibold text-blue-700 underline" onClick={() => choose(null)}>重新识别</button>}
        {picker.review ? <span>已应用到当前草稿，保存修改后生效。</span> : showReview ? (
          <Review stage={stage} key={`${picker.scope}:${candidate.id}`} picker={picker} />
        ) : null}
      </div>
    </div>
  );
}

function TemplateOptions({ provider, selected, onChange, disabled }: {
  provider: RegisteredProvider; selected: string[]; onChange: (next: string[]) => void; disabled?: boolean;
}) {
  const features = provider.features.filter(f => f.kind === "pipeline");
  if (!features.length) return null;
  return <fieldset className="grid w-full gap-1" disabled={disabled}>
    <legend className="mb-1 font-semibold">此账号要启用的处理功能</legend>
    {features.map(f => <label key={f.id} className="flex cursor-pointer items-start gap-2 py-1">
      <input type="checkbox" aria-label={`启用 ${f.label || f.id}`} checked={selected.includes(f.id)}
        onChange={e => onChange(e.currentTarget.checked ? [...selected, f.id] : selected.filter(id => id !== f.id))} />
      <span className="min-w-0 break-words">{f.label || f.id}{f.enabled_by_default && " · 推荐"}
        {f.help && <span className="block">{f.help}</span>}
        {f.targets.some(t => t.plugin_id.startsWith("pack:")) && <span className="block">启用后，该插件可处理此账号的请求或响应。</span>}
      </span>
    </label>)}
  </fieldset>;
}

const stateLabels: Record<string, string> = { on: "已启用", off: "已停用", mixed: "部分启用" };
function Review({ picker, stage }: { picker: Picker; stage?: StageReview }) {
  const [selected, setSelected] = useState<string[]>([]);
  const [stageError, setStageError] = useState(false);
  const [result, setResult] = useState<{ input: ProviderDraftInput; preview: ProviderPreview }>();
  const [error, setError] = useState(false);
  const [busy, setBusy] = useState(false);
  const provider = picker.candidate!;
  const view = async () => {
    setBusy(true);
    setStageError(false);
    setError(false);
    try {
      const input = templateInput(provider, picker.baseUrl, true, picker.formId!, selected);
      const preview = await previewAccountProvider(input);
      if (preview.revision !== picker.revision) throw new Error();
      setResult({ input, preview });
    } catch { setError(true); } finally { setBusy(false); }
  };
  return (
    <div className="grid w-full gap-1 rounded-lg bg-stone-50 p-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span>发现可用配置：{provider.label} · v{provider.template_version}</span>
        {!result && <button type="button" disabled={busy} className="py-1 font-semibold text-blue-700" onClick={view}>查看差异</button>}
      </div>
      {!result && <TemplateOptions provider={provider} selected={selected} onChange={setSelected} disabled={busy} />}
      {stageError && <span role="alert">处理插件不可用、配置冲突或已透传，请在请求处理中检查。</span>}
      {error && <span role="alert">无法预览，请刷新供应商目录后重试。</span>}
      {result && <>
        {result.preview.changes.map(change => {
          const feature = provider.features.find(f => f.id === change.id);
          const text = (value: string | null) => value && feature?.kind === "pipeline" ? stateLabels[value] ?? value : value || "—";
          return <span key={change.id}>{change.id === "provider" ? "账号来源" : feature?.label || change.id}：{text(change.before)} → {text(change.after)}</span>;
        })}
        <span>仅应用到此账号，未勾选的处理功能保持原状。</span>
        {provider.id !== picker.current && <span>更换来源将清除原供应商授权、专属查询与余额快照。</span>}
        {result.preview.conflicts.map((c) => <span key={c} role="alert">{c}</span>)}
        <div className="flex items-center gap-3">
          <button type="button" className="py-1 font-semibold text-blue-700" disabled={!!result.preview.conflicts.length}
            onClick={() => {
              const draft = draftForSave(result.input, result.preview);
              if (draft.changes.length && !stage?.(draft, provider)) { setStageError(true); return; }
              picker.apply(draft.changes.length ? { ...draft, pipeline_materialized: true } : draft);
            }}>应用到此账号</button>
          <button type="button" className="py-1" onClick={() => setResult(undefined)}>取消预览</button>
        </div>
      </>}
    </div>
  );
}
