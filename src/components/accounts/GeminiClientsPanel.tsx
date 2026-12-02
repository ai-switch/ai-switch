import { useState } from "react";

type Props = {
  gatewayUrl: string;
  clientTagKey: string;
  model?: string;
  onWrite?: () => Promise<void>;
};

export function GeminiClientsPanel({ gatewayUrl, clientTagKey, model, onWrite }: Props) {
  const [copied, setCopied] = useState<string | null>(null);
  const [writeError, setWriteError] = useState<string | null>(null);

  const entries = [
    { key: "url", label: "网关地址", value: gatewayUrl },
    { key: "key", label: "客户端标记 Key", value: clientTagKey },
    { key: "model", label: "可用模型", value: model || "由账号映射决定" },
  ];

  return (
    <section aria-label="Gemini 与 Cursor 接入" className="space-y-2 rounded-xl border border-stone-200 p-3">
      <h3 className="text-[13px] font-semibold text-stone-950">Gemini CLI / OpenCode / Cursor</h3>
      <p className="text-[12px] text-stone-500">
        Gemini CLI 与 OpenCode 使用对应客户端的原生配置；Cursor IDE 为手动 BYOK，本工具不会写入 Cursor 内部配置。
      </p>
      <ul className="space-y-1">
        {entries.map((entry) => (
          <li className="flex flex-wrap items-center gap-2 text-[12px]" key={entry.key}>
            <span className="w-24 shrink-0 text-stone-500">{entry.label}</span>
            <code className="min-w-0 flex-1 truncate rounded bg-stone-50 p-1">
              {entry.key === "key" && !entry.value ? "由网关按客户端自动注入（不在此显示）" : entry.value || "—"}
            </code>
            {entry.key === "key" && !entry.value ? null : (
              <button
                aria-label={`复制${entry.label}`}
                className="rounded border border-stone-200 px-2 py-0.5"
                onClick={() => {
                  void navigator.clipboard?.writeText(entry.value);
                  setCopied(entry.label);
                }}
                type="button"
              >
                复制
              </button>
            )}
          </li>
        ))}
      </ul>
      {onWrite ? (
        <button
          aria-label="写入 Gemini CLI 配置"
          className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          onClick={() => {
            setWriteError(null);
            void onWrite().catch((error: unknown) => {
              setWriteError(error instanceof Error ? error.message : String(error));
            });
          }}
          type="button"
        >
          写入 Gemini CLI 配置
        </button>
      ) : null}
      {writeError ? <p className="text-[11px] text-red-600" role="alert">{writeError}</p> : null}
      {copied ? <p className="text-[11px] text-stone-500" role="status">已复制{copied}</p> : null}
      <p className="text-[11px] text-stone-400">
        在 Cursor 的 Settings &gt; Models 中填写以上地址与 Key；远程浏览器访问时请确认网关可达性。
      </p>
    </section>
  );
}
