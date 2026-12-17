import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { applyAccountProvider, matchAccountProvider, previewAccountProvider } from "../../lib/api/client";
import type { ProviderCatalog, ProviderDraft, RouteCredential } from "../../lib/api/types";
import { accountProvider } from "../../lib/accountProviders";
import { draftForSave, templateInput } from "../../lib/providerDraft";
import { QuickEditDialog } from "./QuickEditDialog";

type Props = {
  accounts: RouteCredential[];
  selectedIds: ReadonlySet<string>;
  catalog: ProviderCatalog;
  onApplied: () => Promise<void>;
};

type Review = { id: string; name: string; summary: string; draft?: ProviderDraft; result?: string };

async function reviewRow(row: RouteCredential, catalog: ProviderCatalog): Promise<Review> {
  const item = { id: row.id, name: row.display_name };
  if (row.kind !== "api" || row.status === "revoked") return { ...item, summary: "不适用于此账号" };
  try {
    const config = JSON.parse(row.config_json);
    if (typeof config?.base_url !== "string") return { ...item, summary: "缺少接口地址" };
    const match = await matchAccountProvider({ base_url: config.base_url, manual: null });
    if (match.revision !== catalog.revision) return { ...item, summary: "供应商目录已变化，请重新预览" };
    if (match.status === "ambiguous") return { ...item, summary: "匹配多个供应商，请在账号中手选" };
    const next = catalog.providers.find((p) => p.available && p.pack_id && p.id === match.selected);
    if (match.status !== "unique" || !next) return { ...item, summary: "未匹配供应商插件" };
    const before = accountProvider(row);
    const version = config.provider_options?.template_version;
    if (before === next.id && version === next.template_version) return { ...item, summary: "已使用当前模板" };
    // Batch review changes identity/template only. No task, query or permission is opted in.
    const input = templateInput(next, config.base_url, false, row.id);
    const preview = await previewAccountProvider(input);
    if (preview.revision !== catalog.revision) return { ...item, summary: "供应商目录已变化，请重新预览" };
    const change = preview.changes.find((c) => c.id === "provider");
    const origin = change?.before ?? before;
    const label = catalog.providers.find((p) => p.id === origin)?.label ?? origin;
    const summary = `${label}${version ? ` v${version}` : ""} → ${next.label} v${next.template_version}`;
    return { ...item, summary, draft: draftForSave(input, preview) };
  } catch {
    return { ...item, summary: "无法预览，请单独检查配置" };
  }
}

export function ProviderBatchReview({ accounts, selectedIds, catalog, onApplied }: Props) {
  const [open, setOpen] = useState(false);
  const selected = accounts.filter((row) => selectedIds.has(row.id));
  if (!selected.some((row) => row.kind === "api")) return null;
  return <>
    <button type="button" aria-label="预览供应商配置" disabled={selected.length !== selectedIds.size}
      className="rounded-lg bg-white px-2.5 py-1.5 text-xs font-semibold text-stone-700 ring-1 ring-amber-200 hover:bg-amber-50 disabled:opacity-50"
      onClick={() => setOpen(true)}>供应商配置</button>
    {open && createPortal(<ReviewDialog accounts={selected} catalog={catalog} onApplied={onApplied} onClose={() => setOpen(false)} />, document.body)}
  </>;
}

function ReviewDialog({ accounts, catalog, onApplied, onClose }: Omit<Props, "selectedIds"> & { onClose: () => void }) {
  const [snapshot] = useState(() => ({ accounts, catalog }));
  const [rows, setRows] = useState<Review[]>([]);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);
  const pending = rows.length !== snapshot.accounts.length;
  useEffect(() => {
    let active = true;
    void (async () => {
      for (const row of snapshot.accounts) {
        const review = await reviewRow(row, snapshot.catalog);
        if (!active) return;
        setRows((items) => [...items, review]);
      }
    })();
    return () => { active = false; };
  }, [snapshot]);

  const submit = async () => {
    const targets = rows.filter((r) => checked.has(r.id) && r.draft && !r.result);
    if (pending || saving || targets.length === 0) return;
    setSaving(true);
    try {
      for (const row of targets) {
        let result: string;
        try {
          const id = await applyAccountProvider(row.draft!);
          result = id === row.id ? "已应用" : "应用失败，请重新预览";
        } catch (error) {
          result = (error as { code?: string } | null)?.code === "provider.preview_stale"
            ? "配置已变化，请重新预览" : "应用失败，请单独检查";
        }
        setRows((items) => items.map((item) => item.id === row.id ? { ...item, result } : item));
      }
      setChecked(new Set());
      await onApplied();
    } finally { setSaving(false); }
  };
  return (
    <QuickEditDialog title="预览供应商配置" subtitle={`已选择 ${snapshot.accounts.length} 个账号`} saving={saving}
      submitLabel={`应用到 ${checked.size} 个账号`} submitDisabled={pending || !checked.size} onClose={onClose} onSubmit={submit}>
      <p className="text-xs leading-5 text-stone-600">仅变更勾选账号的来源与模板版本，不开启查询。更换来源会清除旧供应商授权、专属查询与余额快照。</p>
      <div className="max-h-[48vh] space-y-1 overflow-y-auto" aria-live="polite">
        {rows.map((row) => <label key={row.id} className="flex items-start gap-2 rounded-lg bg-stone-50 p-2 text-xs text-stone-800">
          <input type="checkbox" aria-label={`应用到 ${row.name}`} disabled={!row.draft || !!row.result || saving || pending}
            checked={checked.has(row.id)} onChange={(e) => {
              const next = new Set(checked);
              if (e.currentTarget.checked) next.add(row.id); else next.delete(row.id);
              setChecked(next);
            }} />
          <span className="grid min-w-0 gap-1 break-words"><strong>{row.name}</strong>{row.summary}
            {row.result && <span className={row.result === "已应用" ? "text-emerald-800" : "text-amber-900"}>{row.result}</span>}
          </span>
        </label>)}
        {pending && <p className="text-xs text-stone-500">正在预览… {rows.length} / {snapshot.accounts.length}</p>}
      </div>
    </QuickEditDialog>
  );
}
