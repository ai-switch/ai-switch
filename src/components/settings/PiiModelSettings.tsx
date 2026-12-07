import { useEffect, useRef, useState } from "react";
import {
  cancelPiiModelDownload,
  deletePiiModel,
  getPiiModelStatus,
  startPiiModelDownload,
  warmPiiModel,
} from "../../lib/api/client";
import type { AppSettings, PiiModelStatusView } from "../../lib/api/types";

export function PiiModelSettings({ settings, onSave }: {
  settings?: AppSettings; onSave?: (settings: Partial<AppSettings>) => Promise<unknown>;
} = {}) {
  const [status, setStatus] = useState<PiiModelStatusView | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [thresholdDraft, setThresholdDraft] = useState<string | null>(null);
  const [mirrorDraft, setMirrorDraft] = useState<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  useEffect(() => {
    let active = true;
    getPiiModelStatus()
      .then((value) => {
        if (active) setStatus(value);
      })
      .catch(() => {
        if (active) { setStatus(null); setNotice("无法读取模型状态，请稍后重试。"); }
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!downloading && !(status?.download && typeof status.download === "object" && "downloading" in status.download)) return;
    let active = true;
    const timer = window.setInterval(() => {
      void getPiiModelStatus().then((value) => { if (active) setStatus(value); }).catch(() => {});
    }, 750);
    return () => { active = false; window.clearInterval(timer); };
  }, [downloading, status?.download]);

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setNotice(null);
    try {
      await action();
      const next = await getPiiModelStatus();
      if (mounted.current) setStatus(next);
    } catch {
      if (mounted.current) setNotice("操作失败，请检查模型状态后重试。");
    } finally {
      if (mounted.current) setBusy(false);
    }
  }

  return (
    <section aria-label="隐私脱敏模型" className="space-y-2 rounded-2xl border border-stone-200 bg-white/82 p-4 shadow-sm">
      <h2 className="text-[15px] font-semibold text-stone-950">隐私脱敏模型（可选）</h2>
      <p className="text-[12px] text-stone-500" role="status">
        {status?.message ?? "正在读取模型状态…"}
      </p>
      {status?.download && typeof status.download === "object" && "downloading" in status.download ? (
        <p className="text-[11px] text-stone-400">
          下载中：{status.download.downloading.bytes} / {status.download.downloading.total}
        </p>
      ) : null}
      {notice ? (
        <p className="text-[11px] text-red-600" role="alert">
          {notice}
        </p>
      ) : null}
      {settings && onSave ? <div className="space-y-2">
        <label className="flex items-center gap-2 text-[12px]">
          <input type="checkbox" checked={settings.pii_model_enabled ?? false} disabled={busy}
            onChange={(event) => { void run(() => onSave({ pii_model_enabled: event.target.checked })); }} />
          启用本地 PII 模型识别
        </label>
        <p className="text-[11px] text-stone-500">仅在本地处理文本；缺少模型或推理失败时保留已有规则脱敏，不会自动下载。</p>
        <label className="block text-[12px]">PII 识别置信度（%）
          <input type="number" min={50} max={99} step={1} className="ml-2 w-20 rounded border px-2 py-1"
            value={thresholdDraft ?? String(settings.pii_model_threshold_percent ?? 80)} disabled={busy}
            onChange={(event) => setThresholdDraft(event.target.value)} />
        </label>
        <label className="block text-[12px]">PII 模型下载镜像
          <input type="text" className="mt-1 block w-full rounded border px-2 py-1" placeholder="留空使用官方源"
            value={mirrorDraft ?? settings.pii_model_mirror_base_url ?? ""} disabled={busy}
            onChange={(event) => setMirrorDraft(event.target.value)} />
        </label>
        <button type="button" disabled={busy} className="rounded-lg border px-3 py-1 text-[12px]"
          onClick={() => {
            const raw = thresholdDraft ?? String(settings.pii_model_threshold_percent ?? 80);
            const threshold = Number(raw);
            if (!raw.trim() || !Number.isInteger(threshold) || threshold < 50 || threshold > 99) {
              setNotice("PII 识别置信度必须为 50–99 的整数。"); return;
            }
            const mirror = (mirrorDraft ?? settings.pii_model_mirror_base_url ?? "").trim();
            if (mirror) {
              try {
                const url = new URL(mirror);
                if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error();
              } catch { setNotice("镜像必须为不含凭据、查询或片段的 HTTP(S) 地址。"); return; }
            }
            void run(async () => {
              await onSave({ pii_model_threshold_percent: threshold, pii_model_mirror_base_url: mirror || null });
              if (mounted.current) { setThresholdDraft(null); setMirrorDraft(null); }
            });
          }}>保存模型设置</button>
      </div> : null}
      <div className="flex flex-wrap gap-2">
        <button
          className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          disabled={busy}
          onClick={() => {
            setDownloading(true);
            void run(() => startPiiModelDownload(mirrorDraft ?? settings?.pii_model_mirror_base_url))
              .finally(() => { if (mounted.current) setDownloading(false); });
          }}
          type="button"
        >
          下载模型
        </button>
        <button
          className="rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50"
          disabled={!downloading && !(status?.download && typeof status.download === "object" && "downloading" in status.download)}
          onClick={() => {
            void cancelPiiModelDownload().catch(() => { if (mounted.current) setNotice("取消下载失败，请稍后重试。"); });
          }}
          type="button"
        >
          取消下载
        </button>
        <button
          className="rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50"
          disabled={busy}
          onClick={() => run(async () => {
            await warmPiiModel();
          })}
          type="button"
        >
          预热
        </button>
        <button
          className="rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50"
          disabled={busy}
          onClick={() => run(() => deletePiiModel())}
          type="button"
        >
          删除模型
        </button>
      </div>
    </section>
  );
}
