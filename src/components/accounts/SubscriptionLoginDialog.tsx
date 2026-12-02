import { useEffect, useState } from "react";
import {
  detectSubscriptionLogin,
  importSubscriptionLogin,
} from "../../lib/api/client";
import type { SubscriptionVendor } from "../../lib/api/types";

const vendors: { key: SubscriptionVendor; label: string }[] = [
  { key: "claude", label: "Claude" },
  { key: "copilot", label: "GitHub Copilot" },
  { key: "gemini", label: "Gemini" },
  { key: "grok", label: "Grok" },
];

type Props = {
  open: boolean;
  onClose: () => void;
  onImported: () => void;
};

export function SubscriptionLoginDialog({ open, onClose, onImported }: Props) {
  const [vendor, setVendor] = useState<SubscriptionVendor>("claude");
  const [batchName, setBatchName] = useState("");
  const [detected, setDetected] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    let active = true;
    setDetected(null);
    setNotice(null);
    detectSubscriptionLogin(vendor)
      .then((path) => {
        if (active) setDetected(path);
      })
      .catch((error: unknown) => {
        if (active) setNotice(error instanceof Error ? error.message : String(error));
      });
    return () => {
      active = false;
    };
  }, [open, vendor]);

  if (!open) return null;

  async function handleImport() {
    setBusy(true);
    setNotice(null);
    try {
      const imported = await importSubscriptionLogin(vendor, batchName.trim(), detected);
      setNotice(`已导入 ${imported.length} 个订阅账号。`);
      onImported();
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      aria-label="订阅登录导入"
      className="fixed inset-0 z-50 grid place-items-center bg-stone-950/40 p-4"
      role="dialog"
    >
      <div className="w-full max-w-md rounded-2xl bg-white p-4 shadow-xl">
        <h2 className="text-[14px] font-semibold text-stone-950">从本机 CLI 登录导入订阅</h2>
        <p className="mt-1 text-[12px] text-stone-500">
          仅检测已登录的凭据文件，不会改写原文件；导入需显式确认。
        </p>
        <label className="mt-3 block text-[12px] font-semibold text-stone-600">
          来源
          <select
            aria-label="订阅来源"
            className="mt-1 w-full rounded-lg border border-stone-200 px-2 py-1 text-[12px]"
            onChange={(event) => setVendor(event.target.value as SubscriptionVendor)}
            value={vendor}
          >
            {vendors.map((item) => (
              <option key={item.key} value={item.key}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        <label className="mt-3 block text-[12px] font-semibold text-stone-600">
          批次名称（必填）
          <input
            aria-label="订阅导入批次名称"
            className="mt-1 w-full rounded-lg border border-stone-200 px-2 py-1 text-[12px]"
            onChange={(event) => setBatchName(event.target.value)}
            value={batchName}
          />
        </label>
        <p className="mt-2 break-all text-[11px] text-stone-500" role="status">
          {detected ? `检测到本机凭据文件：${detected}` : "未检测到本机凭据文件"}
        </p>
        {notice ? (
          <p className="mt-2 text-[11px] text-stone-600" role="status">
            {notice}
          </p>
        ) : null}
        <div className="mt-4 flex justify-end gap-2">
          <button
            className="rounded-lg border border-stone-200 px-3 py-1 text-[12px]"
            onClick={onClose}
            type="button"
          >
            取消
          </button>
          <button
            className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
            disabled={busy || !detected || !batchName.trim()}
            onClick={handleImport}
            type="button"
          >
            显式导入
          </button>
        </div>
      </div>
    </div>
  );
}
