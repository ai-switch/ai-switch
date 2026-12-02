import { useEffect, useState } from "react";
import {
  cancelPiiModelDownload,
  deletePiiModel,
  getPiiModelStatus,
  startPiiModelDownload,
  warmPiiModel,
} from "../../lib/api/client";
import type { PiiModelStatusView } from "../../lib/api/types";

export function PiiModelSettings() {
  const [status, setStatus] = useState<PiiModelStatusView | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    getPiiModelStatus()
      .then((value) => {
        if (active) setStatus(value);
      })
      .catch(() => {
        if (active) setStatus(null);
      });
    return () => {
      active = false;
    };
  }, []);

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setNotice(null);
    try {
      await action();
      setStatus(await getPiiModelStatus());
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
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
      <div className="flex flex-wrap gap-2">
        <button
          className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          disabled={busy}
          onClick={() => run(() => startPiiModelDownload())}
          type="button"
        >
          下载模型
        </button>
        <button
          className="rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50"
          disabled={busy}
          onClick={() => run(() => cancelPiiModelDownload())}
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
