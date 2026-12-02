import { useState } from "react";

type Props = {
  value: unknown;
  onSave: (value: unknown) => void;
};

export function FailureRulesEditor({ value, onSave }: Props) {
  const [draft, setDraft] = useState(() => JSON.stringify(value ?? [], null, 2));
  const [error, setError] = useState<string | null>(null);

  function commit() {
    try {
      const parsed = JSON.parse(draft);
      if (!Array.isArray(parsed)) throw new Error("规则必须是数组");
      setError(null);
      onSave(parsed);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  return (
    <div aria-label="失败规则编辑器" className="space-y-2">
      <textarea
        aria-label="失败规则 JSON"
        className="h-32 w-full rounded-lg border border-stone-200 p-2 font-mono text-[11px]"
        onChange={(event) => setDraft(event.target.value)}
        value={draft}
      />
      {error ? (
        <p className="text-[11px] text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <button
        className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white"
        onClick={commit}
        type="button"
      >
        保存规则
      </button>
    </div>
  );
}
