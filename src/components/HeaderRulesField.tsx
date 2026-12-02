import { useState } from "react";

type Props = {
  headers: Record<string, string>;
  onSave: (headers: Record<string, string>) => void;
};

export function HeaderRulesField({ headers, onSave }: Props) {
  const [draft, setDraft] = useState(() => JSON.stringify(headers, null, 2));
  const [error, setError] = useState<string | null>(null);

  function commit() {
    try {
      const parsed = JSON.parse(draft) as Record<string, unknown>;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new Error("请求头必须是对象");
      }
      const clean: Record<string, string> = {};
      for (const [key, value] of Object.entries(parsed)) {
        if (typeof value === "string") clean[key] = value;
      }
      setError(null);
      onSave(clean);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  return (
    <div aria-label="请求头规则" className="space-y-2">
      <textarea
        aria-label="请求头 JSON"
        className="h-24 w-full rounded-lg border border-stone-200 p-2 font-mono text-[11px]"
        onChange={(event) => setDraft(event.target.value)}
        value={draft}
      />
      {error ? <p className="text-[11px] text-red-600" role="alert">{error}</p> : null}
      <button className="rounded-lg border border-stone-200 px-3 py-1 text-[12px]" onClick={commit} type="button">
        保存请求头
      </button>
    </div>
  );
}
