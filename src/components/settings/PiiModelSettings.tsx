import { useCallback, useEffect, useRef, useState } from "react";
import {
  cancelPiiModelDownload,
  deletePiiModel,
  getPiiModelStatus,
  startPiiModelDownload,
  warmPiiModel,
} from "../../lib/api/client";
import type { AppSettings, PiiModelStatusView } from "../../lib/api/types";

function formatBytes(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let unit = 0;
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return `${bytes.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function validMirror(value: string) {
  if (!value) return true;
  try {
    const url = new URL(value);
    return ["http:", "https:"].includes(url.protocol) && !url.username && !url.password
      && !value.includes("?") && !value.includes("#");
  } catch {
    return false;
  }
}

const buttonClass = "rounded-xl border bg-white px-3 py-2 text-[12px] font-semibold motion-control disabled:opacity-40";

type Notice = { error?: boolean; text: string };

type Props = {
  settings?: AppSettings;
  onSave?: (settings: Partial<AppSettings>) => Promise<unknown>;
};

export function PiiModelSettings({ settings, onSave }: Props = {}) {
  const [status, setStatus] = useState<PiiModelStatusView | null>(null);
  const [readFailed, setReadFailed] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);
  const [starting, setStarting] = useState(false);
  const [thresholdDraft, setThresholdDraft] = useState<number | null>(null);
  const [mirrorDraft, setMirrorDraft] = useState<string | null>(null);
  const readId = useRef(0);
  const actionId = useRef(0);
  const download = status?.download;
  const progress = typeof download === "object" && "downloading" in download ? download.downloading : null;
  const downloading = starting || progress !== null;
  const ready = status?.file_state === "ready";
  const locked = busy || downloading;
  const mirror = mirrorDraft ?? settings?.pii_model_mirror_base_url ?? "";
  const threshold = thresholdDraft ?? settings?.pii_model_threshold_percent ?? 80;

  const refresh = useCallback(async () => {
    const id = ++readId.current;
    try {
      const next = await getPiiModelStatus();
      if (id !== readId.current) return;
      setStatus(next);
      setReadFailed(false);
    } catch {
      if (id === readId.current) setReadFailed(true);
    }
  }, []);

  useEffect(() => {
    void refresh();
    return () => { readId.current++; actionId.current++; };
  }, [refresh]);

  // Both desktop and Web await the entire download. Poll even when another window started it.
  useEffect(() => {
    let active = true;
    const schedule = () => window.setTimeout(async () => {
      await refresh();
      if (active) timer = schedule();
    }, downloading ? 750 : 5000);
    let timer = schedule();
    return () => { active = false; window.clearTimeout(timer); };
  }, [downloading, refresh]);

  async function run(action: () => Promise<unknown>, success: string, failure: string, isDownload = false) {
    // A later cancel owns the notice, even if the original blocking call rejects afterwards.
    const id = ++actionId.current;
    const setPending = isDownload ? setStarting : setBusy;
    setPending(true);
    setNotice(null);
    try {
      await action();
      if (id === actionId.current) setNotice({ text: success });
    } catch {
      if (id === actionId.current) setNotice({ error: true, text: failure });
    } finally {
      setPending(false);
      if (id === actionId.current || isDownload) void refresh();
    }
  }

  function checkMirror() {
    if (validMirror(mirror.trim())) return true;
    setNotice({ error: true, text: "模型镜像必须为不含凭据、查询或片段的 HTTP(S) 地址。" });
    return false;
  }

  const percent = progress && progress.total > 0 ? Math.min(100, Math.round(progress.bytes * 100 / progress.total)) : null;
  const failed = typeof download === "object" && "failed" in download;
  const degraded = status?.last_error || status?.runtime_state === "degraded";
  return (
    <section aria-label="隐私脱敏模型" className="mt-4 space-y-3 border-t border-stone-200 pt-4">
      <div>
        <h3 className="text-[13px] font-semibold text-stone-950">本地 PII 模型（可选）</h3>
        <p className="mt-1 text-[11px] leading-5 text-stone-500">
          AstrLink Guard int8 在本地使用 CPU 识别中英文姓名和地址。可独立启用，也可与密钥、邮箱等规则一起使用。启用不会自动下载。
        </p>
      </div>
      {settings && onSave && (
        <label className="flex items-center gap-2 text-[13px] font-medium text-stone-700">
          <input type="checkbox" className="accent-blue-600" checked={settings.pii_model_enabled ?? false} disabled={busy}
            onChange={(event) => {
              const enabled = event.target.checked;
              void run(() => onSave({ pii_model_enabled: enabled }), "模型开关已保存。", "模型开关保存失败，请重试。");
            }} />
          启用本地 PII 模型
        </label>
      )}
      {readFailed ? (
        <div className="flex items-center gap-2 text-[12px]">
          <p role="alert">无法读取模型状态。</p>
          <button type="button" className={buttonClass} onClick={() => void refresh()}>重试读取模型状态</button>
        </div>
      ) : !status ? <p role="status">正在读取模型状态…</p> : (
        <>
          <div className="grid gap-2 rounded-xl border border-stone-200 bg-stone-50 p-3 text-[12px] text-stone-600 sm:grid-cols-2">
            <p>支持状态：{status.supported ? "当前平台可下载" : "当前平台不支持"}</p>
            <p>文件状态：{status.file_state}</p>
            <p>运行状态：{status.runtime_state}{status.device ? `（${status.device}）` : ""}</p>
            <p>已下载：{formatBytes(progress?.bytes ?? status.downloaded_bytes)} / {formatBytes(progress?.total ?? status.total_bytes)}</p>
            <p>加载耗时：{status.load_ms ? `${status.load_ms} ms` : "—"}</p>
            <p>下载进度：{downloading ? `下载中${percent === null ? "" : ` ${percent}%`}` : download === "ready" ? "就绪" : failed ? "失败" : "—"}</p>
          </div>
          <p role="status" className="text-[12px] text-stone-500">
            {degraded ? "本地模型暂不可用，请检查文件并重新加载。" : status.message}
          </p>
        </>
      )}
      {settings?.pii_model_enabled && status && (!ready || degraded) && (
        <p className="text-[12px] text-amber-800">{ready ? "模型运行异常" : "模型文件尚未就绪"}，需要模型脱敏的请求会被拦截。</p>
      )}
      {settings && onSave && (
        <>
          <label className="flex flex-col gap-1.5 text-[12px] font-semibold text-stone-600">
            下载镜像地址（可选）
            <input aria-label="下载镜像地址" className="rounded-xl border border-stone-200 bg-white px-3 py-2 text-[12px] focus:border-blue-400"
              disabled={locked} onChange={(event) => setMirrorDraft(event.target.value)} placeholder="留空使用官方源" value={mirror} />
            <span className="text-[11px] font-normal text-stone-500">镜像只替换下载地址，文件仍按固定大小和 SHA-256 校验。</span>
          </label>
          <label className="flex flex-col gap-1.5 text-[12px] font-semibold text-stone-600">
            置信度阈值：{threshold}%
            <input aria-label="模型置信度阈值" className="accent-blue-600" type="range" min={50} max={99} step={1}
              disabled={busy} onChange={(event) => setThresholdDraft(Number(event.target.value))} value={threshold} />
            <span className="text-[11px] font-normal text-stone-500">阈值越高越保守，可能漏掉更多真实信息。默认 80%。</span>
          </label>
        </>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={`${buttonClass} border-blue-200 text-blue-900 hover:bg-blue-50`}
          disabled={!status?.supported || locked || readFailed} onClick={() => {
            if (checkMirror()) void run(() => startPiiModelDownload(mirror.trim() || null), "下载和校验已完成。", "下载失败，请检查镜像地址和网络后重试。", true);
          }}>
          {downloading ? "下载中…" : ready ? "重新校验/补齐" : "下载模型与运行时"}
        </button>
        <button type="button" className={buttonClass} disabled={!downloading || busy}
          onClick={() => void run(cancelPiiModelDownload, "已请求取消下载。", "取消下载失败，请重试。")}>取消下载</button>
        <button type="button" className={buttonClass} disabled={!ready || locked || readFailed || !status?.supported}
          onClick={() => void run(warmPiiModel, "模型已加载。", "模型加载失败，请检查本地文件。")}>立即加载</button>
        <button type="button" className={`${buttonClass} border-red-200 text-red-700 hover:bg-red-50`}
          disabled={(!ready && status?.file_state !== "partial") || locked || readFailed}
          onClick={() => void run(deletePiiModel, "已删除本地模型与运行时文件。", "删除失败，请稍后重试。")}>删除本地文件</button>
        {settings && onSave && (
          <button type="button" className={buttonClass} disabled={locked} onClick={() => {
            if (!checkMirror()) return;
            void run(async () => {
              await onSave({ pii_model_mirror_base_url: mirror.trim() || null, pii_model_threshold_percent: threshold });
              setMirrorDraft(null);
              setThresholdDraft(null);
            }, "镜像与阈值已保存。", "保存失败，请稍后重试。");
          }}>保存镜像与阈值</button>
        )}
      </div>
      {notice && <p className={notice.error ? "text-[12px] text-red-700" : "text-[12px] text-stone-600"}
        role={notice.error ? "alert" : "status"}>{notice.text}</p>}
      {failed && !downloading && !notice?.error && <p className="text-[12px] text-red-700" role="alert">下载失败，请检查镜像地址和网络后重试。</p>}
      <p className="text-[11px] leading-5 text-stone-500">
        Windows 需要 Visual C++ 2019 运行库。启用后如果模型缺失或推理失败，网关会拦截需要模型脱敏的请求，不会退回仅使用规则。
      </p>
    </section>
  );
}
