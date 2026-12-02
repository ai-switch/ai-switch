import { useState, useSyncExternalStore } from "react";
import {
  cancelSubscriptionOAuth,
  startSubscriptionOAuth,
} from "../../lib/api/client";
import type { StagedOAuthVendor } from "../../lib/api/types";
import { OAuthImportOwner } from "../../lib/oauthImport";

const vendors: StagedOAuthVendor[] = ["codex", "claude", "gemini", "grok"];

type Props = {
  text: string;
  onChange: (text: string) => void;
  owner: OAuthImportOwner;
  disabled?: boolean;
  onBusyChange?: (busy: boolean) => void;
};

export function OAuthImportPanel({ text, onChange, owner, disabled, onBusyChange }: Props) {
  const snapshot = useSyncExternalStore(owner.subscribe, owner.getSnapshot, owner.getServerSnapshot);
  // Local selection lives in the panel; results live in the parent-owned owner.
  const [vendor, setVendor] = useState<StagedOAuthVendor>("codex");

  async function begin() {
    if (disabled || !owner.begin()) return;
    onBusyChange?.(true);
    try {
      const status = await startSubscriptionOAuth({ vendor, method: "browser" });
      owner.setSession(status.session_id);
      if (status.credential_json) {
        owner.remember({ id: status.session_id, credentials: [status.credential_json] });
        owner.finish(status.session_id);
      }
    } catch {
      owner.finish();
    } finally {
      onBusyChange?.(false);
    }
  }

  async function cancel() {
    if (!snapshot.sessionId) return;
    await cancelSubscriptionOAuth(snapshot.sessionId);
    owner.finish(snapshot.sessionId);
  }

  return (
    <div aria-label="OAuth 导入" className="space-y-2">
      <label className="text-[12px] font-semibold text-stone-600">
        来源
        <select
          aria-label="OAuth 来源"
          className="mt-1 w-full rounded-lg border border-stone-200 px-2 py-1 text-[12px]"
          onChange={(event) => setVendor(event.target.value as StagedOAuthVendor)}
          value={vendor}
        >
          {vendors.map((item) => (
            <option key={item} value={item}>{item}</option>
          ))}
        </select>
      </label>
      <div className="flex flex-wrap gap-2">
        <button
          aria-label="开始 OAuth 授权"
          className="rounded-lg bg-stone-900 px-3 py-1 text-[12px] text-white disabled:opacity-50"
          disabled={disabled || snapshot.busy}
          onClick={begin}
          type="button"
        >
          开始授权
        </button>
        <button
          aria-label="取消 OAuth 授权"
          className="rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50"
          disabled={!snapshot.sessionId}
          onClick={cancel}
          type="button"
        >
          取消
        </button>
      </div>
      <p className="text-[11px] text-stone-400" role="status">
        {snapshot.busy ? "授权进行中；成功结果暂存在父级，不会自动写入账号池。" : `暂存草稿 ${snapshot.pending.length} 条。`}
      </p>
      <textarea
        aria-label="OAuth 凭证草稿"
        className="h-24 w-full rounded-lg border border-stone-200 p-2 font-mono text-[11px]"
        onChange={(event) => onChange(event.target.value)}
        value={text}
      />
    </div>
  );
}
