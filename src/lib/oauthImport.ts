import type { OAuthCredentialDraft } from "./api/types";

/** Only mutate a valid object/list draft; never replace an unreadable user edit. */
export function appendOAuthCredentials(text: string, credentials: OAuthCredentialDraft[]): string {
  const parsed: unknown = text.trim() ? JSON.parse(text) : [];
  const entries = Array.isArray(parsed) ? parsed : [parsed];
  if (entries.some((item) => item === null || typeof item !== "object" || Array.isArray(item))) {
    throw new Error("凭证列表必须是 JSON 对象或对象数组。");
  }
  return JSON.stringify([...entries, ...credentials], null, 2);
}

export type PendingOAuthCredentials = { id: string; credentials: OAuthCredentialDraft[] };
export type OAuthImportSnapshot = {
  busy: boolean;
  sessionId: string | null;
  pending: readonly PendingOAuthCredentials[];
};

/** Owner held by the dialog parent: closing the OAuth tab cannot lose results. */
export class OAuthImportOwner {
  private snapshot: OAuthImportSnapshot = { busy: false, sessionId: null, pending: [] };
  private readonly listeners = new Set<() => void>();
  private readonly appendedIds = new Set<string>();
  private localSequence = 0;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  getSnapshot = () => this.snapshot;
  getServerSnapshot = () => this.snapshot;
  isAppended(id: string) {
    return this.appendedIds.has(id);
  }
  nextLocalId() {
    return `local-${++this.localSequence}`;
  }
  begin() {
    if (this.snapshot.busy || this.snapshot.pending.length) return false;
    this.update({ busy: true, sessionId: null });
    return true;
  }
  setSession(id: string) {
    if (this.snapshot.busy) this.update({ sessionId: id });
  }
  finish(sessionId?: string) {
    if (sessionId && this.snapshot.sessionId !== sessionId) return;
    this.update({ busy: false, sessionId: null });
  }
  remember(result: PendingOAuthCredentials) {
    if (this.appendedIds.has(result.id) || this.snapshot.pending.some((item) => item.id === result.id)) return;
    this.update({ pending: [...this.snapshot.pending, result] });
  }
  markAppended(id: string) {
    this.appendedIds.add(id);
    this.update({ pending: this.snapshot.pending.filter((item) => item.id !== id) });
  }
  private update(change: Partial<OAuthImportSnapshot>) {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }
}


/** Vendor-bound allowlist. Never open arbitrary CLI output in the browser. */
export function isSafeOAuthAuthorizationUrl(text: string, vendor: import("./api/types").OAuthVendor): boolean {
  try {
    const url = new URL(text);
    if (url.protocol !== "https:" || url.username || url.password || (url.port && url.port !== "443")) return false;
    const hosts: Record<string, readonly string[]> = {
      codex: ["auth.openai.com", "auth0.openai.com", "chatgpt.com"],
      claude: ["claude.ai", "console.anthropic.com", "platform.claude.com"],
      gemini: ["accounts.google.com"], grok: ["auth.x.ai"],
    };
    const paths: Record<string, readonly string[]> = {
      codex: ["/oauth/authorize", "/authorize", "/codex/device", "/device"],
      claude: ["/oauth/authorize"], gemini: ["/o/oauth2/v2/auth"], grok: ["/oauth2/authorize"],
    };
    return hosts[vendor].includes(url.hostname) && paths[vendor].includes(url.pathname);
  } catch { return false; }
}
