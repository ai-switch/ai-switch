import { useEffect, useState } from "react";
import {
  getPluginPackDetail,
  getSettings,
  saveSettings,
  installPluginPackUrl,
  listBuiltinPlugins,
  listPluginPacks,
  setPluginPackEnabled,
  uninstallPluginPack,
} from "../../lib/api/client";
import type { AppSettings, BuiltinPluginDescriptor, PluginPackSummary } from "../../lib/api/types";
import { resolvePipeline } from "../../lib/pipeline";
import { FailureRulesEditor } from "../FailureRulesEditor";
import { HeaderRulesField } from "../HeaderRulesField";
import { MiddlewareDiagnostics } from "../MiddlewareDiagnostics";
import { PipelineFlowEditor } from "../PipelineFlowEditor";

export function PluginsSettings() {
  const [builtins, setBuiltins] = useState<BuiltinPluginDescriptor[]>([]);
  const [packs, setPacks] = useState<PluginPackSummary[]>([]);
  const [config, setConfig] = useState<Record<string, unknown>>({});
  const [url, setUrl] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [detail, setDetail] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function refresh() {
    const [b, p, loaded] = await Promise.all([
      listBuiltinPlugins(),
      listPluginPacks(),
      getSettings(),
    ]);
    setBuiltins(b ?? []);
    setPacks(p ?? []);
    if (loaded && typeof loaded === "object") {
      setConfig({ ...(loaded as Record<string, unknown>) });
    }
  }

  useEffect(() => {
    let active = true;
    refresh().catch((error: unknown) => {
      if (active) setNotice(error instanceof Error ? error.message : String(error));
    });
    return () => {
      active = false;
    };
  }, []);

  async function save() {
    setSaving(true);
    setNotice(null);
    try {
      await saveSettings({ ...config } as AppSettings);
      setNotice("流水线设置已保存。");
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setSaving(false);
    }
  }

  async function act(work: () => Promise<unknown>, message: string) {
    setNotice(null);
    try {
      await work();
      await refresh();
      setNotice(message);
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    }
  }

  const pipeline = resolvePipeline(JSON.stringify(config));

  return (
    <section aria-label="路由插件包" className="space-y-3 rounded-2xl border border-stone-200 bg-white/82 p-4 shadow-sm">
      <div>
        <h2 className="text-[15px] font-semibold text-stone-950">路由插件包</h2>
        <p className="text-[12px] text-stone-500">
          这里管理路由流水线的插件包；应用插件请在“应用插件”入口管理，两者互不影响。
        </p>
        <button
          aria-label="保存流水线设置"
          className="mt-2 rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          disabled={saving}
          onClick={save}
          type="button"
        >
          {saving ? "保存中..." : "保存流水线设置"}
        </button>
      </div>

      <PipelineFlowEditor config={config} onChange={setConfig} pipeline={pipeline} />
      <HeaderRulesField headers={(config.headers as Record<string, string>) ?? {}} onSave={(headers) => setConfig((current) => ({ ...current, headers }))} />
      <FailureRulesEditor value={config.failure_rules ?? []} onSave={(rules) => setConfig((current) => ({ ...current, failure_rules: rules }))} />
      <MiddlewareDiagnostics rows={[]} />

      <div className="space-y-2 rounded-xl border border-stone-200 p-3">
        <h3 className="text-[13px] font-semibold">已安装插件包</h3>
        {packs.length === 0 ? <p className="text-[12px] text-stone-400">尚未安装路由插件包。</p> : null}
        {packs.map((pack) => (
          <div className="flex flex-wrap items-center gap-2 text-[12px]" key={pack.id}>
            <span className="min-w-0 flex-1 truncate">{pack.name} ({pack.id})</span>
            <input
              aria-label={`启用 ${pack.id}`}
              checked={pack.enabled}
              onChange={() => act(() => setPluginPackEnabled(pack.id, !pack.enabled), "已更新启用状态")}
              type="checkbox"
            />
            <button className="rounded border border-stone-200 px-2 py-0.5" onClick={() => act(() => getPluginPackDetail(pack.id).then((value) => setDetail(JSON.stringify(value, null, 2))), "已读取详情")} type="button">
              详情
            </button>
            <button className="rounded border border-stone-200 px-2 py-0.5" onClick={() => act(() => uninstallPluginPack(pack.id), "已卸载")} type="button">
              卸载
            </button>
          </div>
        ))}
        {detail ? <pre aria-label="插件包详情" className="max-h-32 overflow-auto rounded bg-stone-50 p-2 font-mono text-[11px]">{detail}</pre> : null}
      </div>

      <div className="flex flex-wrap gap-2">
        <input
          aria-label="插件包下载 URL"
          className="min-w-0 flex-1 rounded-lg border border-stone-200 px-2 py-1 text-[12px]"
          onChange={(event) => setUrl(event.target.value)}
          placeholder="http://127.0.0.1:…/plugin.zip"
          value={url}
        />
        <button
          className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          disabled={!url.trim()}
          onClick={() => act(() => installPluginPackUrl(url.trim()), "已安装")}
          type="button"
        >
          从 URL 安装
        </button>
      </div>
      <p className="text-[11px] text-stone-400">内置实例 {builtins.length} 个 · Web 端不允许选择浏览器本地文件夹。</p>
      {notice ? <p className="text-[11px] text-stone-600" role="status">{notice}</p> : null}
    </section>
  );
}
