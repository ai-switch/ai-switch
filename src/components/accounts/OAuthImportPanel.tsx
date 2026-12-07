import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { cancelSubscriptionOAuth, getSubscriptionOAuthStatus, prepareSubscriptionLogin, startSubscriptionOAuth } from "../../lib/api/client";
import type { CodexOAuthMethod, StagedOAuthStatus, StagedOAuthVendor, SubscriptionVendor } from "../../lib/api/types";
import { appendOAuthCredentials, isSafeOAuthAuthorizationUrl, OAuthImportOwner } from "../../lib/oauthImport";
import { openExternal } from "../../lib/openExternal";
import { isDesktop } from "../../lib/transport";

const vendors: StagedOAuthVendor[] = ["codex", "claude", "gemini", "grok"];
const terminal = new Set(["succeeded", "cancelled", "failed", "expired"]);
const button = "rounded-lg border border-stone-200 px-3 py-1 text-[12px] disabled:opacity-50";
type Props = { text: string; onChange: (text: string) => void; owner: OAuthImportOwner; disabled?: boolean; onBusyChange?: (busy: boolean) => void };

export function OAuthImportPanel({ text, onChange, owner, disabled, onBusyChange }: Props) {
  const snapshot = useSyncExternalStore(owner.subscribe, owner.getSnapshot, owner.getServerSnapshot);
  const [vendor, setVendor] = useState<StagedOAuthVendor>("codex");
  const [method, setMethod] = useState<CodexOAuthMethod>("browser");
  const [status, setStatus] = useState<StagedOAuthStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(true);
  const generation = useRef(0);
  const session = useRef<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const current = useRef({ text, onChange, onBusyChange });
  current.current = { text, onChange, onBusyChange };
  const opened = useRef(new Set<string>());
  function stop() { if (timer.current !== null) clearTimeout(timer.current); timer.current = null; }
  function finish(id?: string) { stop(); owner.finish(id); current.current.onBusyChange?.(false); session.current = null; }
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false; ++generation.current; stop();
      const id = session.current;
      if (id) void cancelSubscriptionOAuth(id).then(() => finish(id)).catch(() => undefined);
      current.current.onBusyChange?.(false);
    };
  }, [owner]);
  async function open(status: StagedOAuthStatus) {
    if (!status.authorization_url || !isSafeOAuthAuthorizationUrl(status.authorization_url, status.vendor)) {
      setError("授权地址非预期，已阻止打开，请取消后重试。"); return;
    }
    try { await openExternal(status.authorization_url); }
    catch { if (mounted.current) setError("无法打开浏览器，请点击打开授权页面重试。"); }
  }
  function consume(next: StagedOAuthStatus, run: number) {
    if (!mounted.current || run !== generation.current) return;
    setStatus(next);
    if (terminal.has(next.phase)) {
      if (next.phase === "succeeded" && next.credential_json) owner.remember({ id: next.session_id, credentials: [next.credential_json] });
      else if (next.phase !== "cancelled") setError("授权未完成，请检查官方 CLI、网络或重新授权；已有草稿保持不变。");
      finish(next.session_id); return;
    }
    if (next.authorization_url && !isSafeOAuthAuthorizationUrl(next.authorization_url, next.vendor)) {
      setError("授权地址非预期，已阻止打开，请取消后重试。");
      stop(); void cancelSubscriptionOAuth(next.session_id).then(() => finish(next.session_id)).catch(() => undefined); return;
    }
    if (next.authorization_url && !opened.current.has(next.authorization_url)) {
      opened.current.add(next.authorization_url); void open(next);
    }
    timer.current = setTimeout(() => void poll(next.session_id, run), 700);
  }
  async function poll(id: string, run: number) {
    try { consume(await getSubscriptionOAuthStatus(id), run); }
    catch {
      if (!mounted.current || run !== generation.current) return;
      setError("暂时无法获取授权进度，正在重试；也可取消授权。");
      timer.current = setTimeout(() => void poll(id, run), 1500);
    }
  }
  async function begin() {
    if (disabled || !isDesktop() || !owner.begin()) return;
    const run = ++generation.current; setError(null); setStatus(null); onBusyChange?.(true);
    try {
      const next = await startSubscriptionOAuth({ vendor, method: vendor === "codex" ? method : "browser" });
      if (!mounted.current || run !== generation.current) {
        await cancelSubscriptionOAuth(next.session_id); owner.finish(); return;
      }
      session.current = next.session_id; owner.setSession(next.session_id); consume(next, run);
    } catch {
      finish();
      if (mounted.current) setError("无法开始授权，请安装或更新对应官方 CLI，检查网络后重试。");
    }
  }
  async function cancel() {
    ++generation.current; stop();
    if (!session.current) return; // A late start is cancelled before it can publish.
    const id = session.current;
    try { await cancelSubscriptionOAuth(id); finish(id); if (mounted.current) setStatus(null); }
    catch { if (mounted.current) setError("取消授权失败，请重试取消，勿重复启动。"); }
  }
  async function readLocal(vendor: SubscriptionVendor) {
    if (disabled || !isDesktop() || !owner.begin()) return;
    const run = ++generation.current; setError(null); onBusyChange?.(true);
    try {
      const credentials = await prepareSubscriptionLogin(vendor);
      if (mounted.current && run === generation.current) {
        if (credentials.length) owner.remember({ id: owner.nextLocalId(), credentials });
        else setError("未读取到本机凭据，请先使用对应官方 CLI 登录。");
      }
    } catch { if (mounted.current) setError("无法读取本机凭据，请检查官方 CLI 登录状态后重试。"); }
    finally { finish(); }
  }
  function append() {
    const pending = snapshot.pending[0]; if (!pending) return;
    try {
      const next = appendOAuthCredentials(current.current.text, pending.credentials);
      current.current.onChange(next); current.current.text = next; owner.markAppended(pending.id); setError(null);
    } catch { setError("草稿 JSON 无效，请修正后重试；授权结果仍保留在内存中。"); }
  }
  return <div aria-label="OAuth 导入" className="space-y-2">
    <label className="text-[12px] font-semibold text-stone-600">来源
      <select aria-label="OAuth 来源" className="mt-1 w-full rounded-lg border border-stone-200 px-2 py-1 text-[12px]" disabled={snapshot.busy} value={vendor} onChange={event => setVendor(event.target.value as StagedOAuthVendor)}>
        {vendors.map(item => <option key={item} value={item}>{item}</option>)}
      </select>
    </label>
    {vendor === "codex" && <select aria-label="Codex 授权方式" value={method} disabled={snapshot.busy} onChange={event => setMethod(event.target.value as CodexOAuthMethod)}><option value="browser">浏览器授权</option><option value="device_code">设备码授权</option></select>}
    <div className="flex flex-wrap gap-2">
      <button aria-label="开始 OAuth 授权" className={button} disabled={disabled || !isDesktop() || snapshot.busy || !!snapshot.pending.length} onClick={() => void begin()} type="button">开始授权</button>
      <button aria-label="取消 OAuth 授权" className={button} disabled={!snapshot.busy} onClick={() => void cancel()} type="button">取消</button>
      {status?.authorization_url && <button type="button" className={button} onClick={() => void open(status)}>打开授权页面</button>}
      {status?.user_code && <span>设备码：{status.user_code}</span>}
      {!!snapshot.pending.length && <button type="button" className={button} onClick={append}>将授权结果加入草稿</button>}
    </div>
    {error && <p role="alert" className="text-[12px] text-red-700">{error}</p>}
    <p className="text-[11px] text-stone-400" role="status">{snapshot.busy ? "授权进行中；确认草稿后再保存账号，不会自动入库。" : `暂存草稿 ${snapshot.pending.length} 条。`}</p>
    <p className="text-[11px] text-stone-500">Codex、Claude、Grok 需要官方 CLI；Gemini 使用浏览器授权。Claude setup-token 不含刷新令牌，过期后需重新授权。</p>
    <details className="text-[12px] text-stone-600"><summary>本机凭据读取（非 OAuth 授权）</summary>
      <p>仅读取已有登录并暂存，确认草稿后再保存；不会修改原有登录文件。</p>
      <div className="flex flex-wrap gap-2">{(["claude", "gemini", "grok"] as const).map(item => <button type="button" key={item} className={button} disabled={disabled || !isDesktop() || snapshot.busy || !!snapshot.pending.length} onClick={() => void readLocal(item)}>读取本机 {item === "claude" ? "Claude" : item === "gemini" ? "Gemini" : "Grok"} 凭据</button>)}</div>
    </details>
    {!isDesktop() && <p>OAuth 授权仅桌面端可用。</p>}
    <textarea aria-label="OAuth 凭证草稿" className="h-24 w-full rounded-lg border border-stone-200 p-2 font-mono text-[11px]" onChange={event => onChange(event.target.value)} value={text} />
  </div>;
}
