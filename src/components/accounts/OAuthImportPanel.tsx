import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { cancelSubscriptionOAuth, getSubscriptionOAuthStatus, prepareSubscriptionLogin, startSubscriptionOAuth } from "../../lib/api/client";
import type { CodexOAuthMethod, StagedOAuthStatus, StagedOAuthVendor, SubscriptionVendor } from "../../lib/api/types";
import { appendOAuthCredentials, isSafeOAuthAuthorizationUrl, type OAuthImportOwner, type PendingOAuthCredentials } from "../../lib/oauthImport";
import { openExternal } from "../../lib/openExternal";
import { isDesktop } from "../../lib/transport";

const vendors = [["codex", "Codex"], ["claude", "Claude"], ["gemini", "Gemini"], ["grok", "Grok"]] as const;
const buttonClass = "rounded-xl border border-stone-200 px-3 py-2 text-[13px] font-semibold text-stone-700 motion-control hover:bg-stone-100 disabled:cursor-not-allowed disabled:opacity-50";
const terminal = new Set(["succeeded", "cancelled", "failed", "expired"]);

type Props = {
  text: string;
  onChange: (text: string) => void;
  owner: OAuthImportOwner;
  disabled?: boolean;
  onBusyChange?: (busy: boolean) => void;
};

function safeError(error: unknown) {
  const code = error && typeof error === "object" && "code" in error ? String(error.code) : "";
  if (code.endsWith("cli_not_found")) return "未找到官方 CLI，请先安装或更新对应厂商的 CLI，再重启 AI Switch。";
  if (code.endsWith("busy")) return "已有授权正在进行，请先完成或取消。";
  if (code.endsWith("cleanup_failed")) return "临时授权目录未能完全清理，请重启 AI Switch 后重试。";
  return "授权或凭证读取未完成，请检查 CLI、网络或授权状态后重试；已收集的凭证保持不变。";
}

export function OAuthImportPanel({ text, onChange, owner, disabled, onBusyChange }: Props) {
  const desktop = isDesktop();
  const snapshot = useSyncExternalStore(owner.subscribe, owner.getSnapshot, owner.getServerSnapshot);
  const pending = snapshot.pending[0];
  const busy = snapshot.busy || !!pending;
  const [status, setStatus] = useState<StagedOAuthStatus | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mounted = useRef(true);
  const cancelRequested = useRef(false);
  const opened = useRef(new Set<string>());
  const current = useRef({ text, onChange, onBusyChange });
  current.current = { text, onChange, onBusyChange };

  function append(result: PendingOAuthCredentials) {
    if (owner.isAppended(result.id)) return;
    try {
      const next = appendOAuthCredentials(current.current.text, result.credentials);
      current.current.onChange(next);
      current.current.text = next;
      owner.markAppended(result.id);
      setError(null);
      setNotice(`已追加 ${result.credentials.length} 条凭证，尚未保存；可继续授权其他账号。`);
    } catch {
      setError("凭证已获取，但列表 JSON 无效。请修正 JSON 后点击“重试追加凭证”；本次结果仍保留在内存中。");
    }
  }

  // One attempt per delivery, including results retained by a closed dialog.
  // Editing malformed JSON must not trigger another append on every keystroke.
  useEffect(() => { if (pending) append(pending); }, [pending]);
  useEffect(() => { current.current.onBusyChange?.(busy); }, [busy]);

  async function openUrl(url: string) {
    try { await openExternal(url); }
    catch { if (mounted.current) setError("无法打开浏览器，请点击“打开授权页面”重试。"); }
  }

  function consume(next: StagedOAuthStatus) {
    if (owner.getSnapshot().sessionId !== next.session_id) return;
    if (terminal.has(next.phase)) {
      // A cancellation can race with success. Keep the result, not a stale
      // component callback; only the mounted panel may edit the parent's draft.
      if (next.phase === "succeeded" && next.credential_json) {
        owner.remember({ id: next.session_id, credentials: [next.credential_json] });
      }
      owner.finish(next.session_id);
      if (!mounted.current) return;
      setStatus(null);
      setCancelling(false);
      if (next.phase === "cancelled") setNotice("授权已取消，已收集的凭证保持不变。");
      else if (next.phase === "succeeded" && !next.credential_json) setError("授权未返回可保存的凭证，请更新 CLI 后重试。");
      else if (next.phase !== "succeeded") setError(safeError(next.error));
      return;
    }
    if (!mounted.current) return;
    if (next.authorization_url && !isSafeOAuthAuthorizationUrl(next.authorization_url, next.vendor)) {
      setStatus(null);
      setError("授权地址非预期，已阻止打开，请取消后重试。");
      if (!cancelRequested.current) void cancel();
      return;
    }
    if (cancelRequested.current) return;
    setStatus(next);
    if (next.authorization_url && !opened.current.has(next.authorization_url)) {
      opened.current.add(next.authorization_url);
      void openUrl(next.authorization_url);
    }
  }

  async function cancelSession(id: string) {
    try {
      consume(await cancelSubscriptionOAuth(id));
    } catch {
      // Keep the session in the owner so the user can retry after reopening.
      if (mounted.current && owner.getSnapshot().sessionId === id) {
        cancelRequested.current = false;
        setCancelling(false);
        setError("取消授权失败，请重试取消，勿重复启动授权。");
      }
    }
  }

  function cancel() {
    if (cancelRequested.current) return;
    cancelRequested.current = true;
    setCancelling(true);
    const id = owner.getSnapshot().sessionId;
    if (id) void cancelSession(id); // Otherwise start() cancels as soon as the id arrives.
  }

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      const id = owner.getSnapshot().sessionId;
      if (id && !cancelRequested.current) void cancelSession(id);
      current.current.onBusyChange?.(false);
    };
  }, [owner]);

  useEffect(() => {
    const id = snapshot.sessionId;
    if (!id || !desktop) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll(sessionId: string) {
      let delay = 700;
      try {
        const next = await getSubscriptionOAuthStatus(sessionId);
        if (stopped || owner.getSnapshot().sessionId !== sessionId) return;
        consume(next);
      } catch {
        if (stopped || owner.getSnapshot().sessionId !== sessionId) return;
        setError("暂时无法获取授权进度，正在重试；也可取消授权。");
        delay = 1500;
      }
      if (owner.getSnapshot().sessionId === sessionId) timer = setTimeout(() => void poll(sessionId), delay);
    }
    timer = setTimeout(() => void poll(id), 700);
    return () => { stopped = true; clearTimeout(timer); };
  }, [desktop, owner, snapshot.sessionId]);

  function begin() {
    if (disabled || !desktop || !owner.begin()) return false;
    cancelRequested.current = false;
    opened.current.clear();
    setCancelling(false);
    setError(null);
    setNotice(null);
    setStatus(null);
    return true;
  }

  async function start(vendor: StagedOAuthVendor, method: CodexOAuthMethod = "browser") {
    if (!begin()) return;
    try {
      const next = await startSubscriptionOAuth({ vendor, method });
      owner.setSession(next.session_id);
      if ((!mounted.current || cancelRequested.current) && !terminal.has(next.phase)) {
        await cancelSession(next.session_id);
      } else consume(next);
    } catch (err) {
      owner.finish();
      if (mounted.current) { setCancelling(false); setError(safeError(err)); }
    }
  }

  async function readLocal(vendor: SubscriptionVendor) {
    if (!begin()) return;
    setReading(true);
    try {
      const credentials = await prepareSubscriptionLogin(vendor);
      if (credentials.length) owner.remember({ id: owner.nextLocalId(), credentials });
      else if (mounted.current) setError("未读取到可用的本机凭证。");
    } catch (err) {
      if (mounted.current) setError(safeError(err));
    } finally {
      owner.finish();
      if (mounted.current) setReading(false);
    }
  }

  return <div className="grid gap-3">
    <p className="text-[13px] leading-5 text-stone-600">按供应商选择官方授权。每次成功会追加一条凭证，检查后点击“保存账号”统一保存，不会自动入库。</p>
    <div className="grid gap-2 sm:grid-cols-2">
      {vendors.map(([vendor, label]) => (
        <button key={vendor} type="button" className={buttonClass} disabled={!desktop || disabled || busy} onClick={() => void start(vendor)}>
          OAuth 登录 {label}
        </button>
      ))}
      <button type="button" className={buttonClass} disabled={!desktop || disabled || busy} onClick={() => void start("codex", "device_code")}>Codex 设备码登录</button>
    </div>
    <p className="text-[12px] text-stone-500">Codex、Claude、Grok 需要对应官方 CLI。Claude setup-token 返回长期 access token，不含 refresh token；过期后需重新授权。Gemini 使用浏览器授权。</p>
    {!desktop && <p className="text-[12px] text-stone-500">OAuth 授权和本机凭证读取仅桌面端可用。</p>}
    {snapshot.busy && <div className="flex flex-wrap items-center gap-2 text-[12px] text-stone-600" aria-live="polite">
      <span>{cancelling ? "正在取消并清理授权…" : "正在等待授权或读取凭证…"}</span>
      {!cancelling && status?.authorization_url && <button type="button" className={buttonClass} onClick={() => void openUrl(status.authorization_url!)}>打开授权页面</button>}
      {!cancelling && status?.user_code && <span>设备码：<strong>{status.user_code}</strong></span>}
      {!reading && <button type="button" className={buttonClass} disabled={cancelling} onClick={cancel}>取消授权</button>}
    </div>}
    {error && <p role="alert" className="text-[12px] text-red-700">{error}</p>}
    {notice && <p role="status" className="text-[12px] text-emerald-700">{notice}</p>}
    <label className="grid gap-1 text-[12px] font-semibold text-stone-600">OAuth 凭证列表
      <textarea aria-label="OAuth 凭证列表" spellCheck={false} className="min-h-44 w-full rounded-xl border border-stone-200 bg-white px-3 py-2 font-mono text-[12px] text-stone-900 focus:border-blue-400 focus:outline-none" value={text} onChange={event => onChange(event.target.value)} disabled={disabled} />
    </label>
    {pending && <button type="button" className={buttonClass} onClick={() => append(pending)}>重试追加凭证</button>}
    <details className="rounded-xl border border-stone-200 p-3 text-[12px] text-stone-600">
      <summary className="cursor-pointer font-semibold">本机凭证读取（非 OAuth 授权）</summary>
      <p className="my-2">仅读取已有登录文件并追加到列表，不启动授权、不自动保存，也不修改原有 CLI 登录。</p>
      <div className="flex flex-wrap gap-2">
        {vendors.map(([vendor, label]) => vendor !== "codex" && (
          <button key={vendor} type="button" className={buttonClass} disabled={!desktop || disabled || busy} onClick={() => void readLocal(vendor)}>读取本机 {label} 凭证</button>
        ))}
      </div>
    </details>
  </div>;
}
