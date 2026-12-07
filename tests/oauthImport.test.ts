import { describe, expect, it } from "vitest";
import { appendOAuthCredentials, OAuthImportOwner } from "../src/lib/oauthImport";

describe("OAuth import owner", () => {
  it("oauth_repeated_poll_appends_once", () => {
    const owner = new OAuthImportOwner();
    const result = { id: "session-1", credentials: [{ access_token: "synthetic" }] };
    owner.remember(result);
    owner.remember(result);
    expect(owner.getSnapshot().pending).toHaveLength(1);
    owner.markAppended("session-1");
    owner.remember(result);
    expect(owner.getSnapshot().pending).toHaveLength(0);
  });

  it("oauth_unmount_preserves_collected_drafts", () => {
    const owner = new OAuthImportOwner();
    expect(owner.begin()).toBe(true);
    expect(owner.begin()).toBe(false);
    owner.setSession("session-2");
    owner.remember({ id: "session-2", credentials: [{ token: "draft" }] });
    owner.finish("session-2");
    expect(owner.getSnapshot().pending).toHaveLength(1);
    expect(owner.getSnapshot().busy).toBe(false);
  });

  it("oauth_late_success_after_cancel_is_not_saved", () => {
    const owner = new OAuthImportOwner();
    owner.begin();
    owner.setSession("session-3");
    owner.finish("session-3");
    // A stale completion for a different session must not clear current state.
    owner.begin();
    owner.setSession("session-4");
    owner.finish("session-3");
    expect(owner.getSnapshot().busy).toBe(true);
  });

  it("oauth_malformed_draft_keeps_pending", () => {
    expect(() => appendOAuthCredentials("{oops", [{ token: "x" }])).toThrow();
    expect(appendOAuthCredentials("", [{ token: "x" }])).toContain('"token": "x"');
    const object = appendOAuthCredentials('{"token":"old"}', [{ token: "new" }]);
    expect(JSON.parse(object)).toHaveLength(2);
  });
});


describe("provider-bound browser authorization", () => {
  it.each([
    ["gemini","https://accounts.google.com/o/oauth2/v2/auth?state=s",true],
    ["claude","https://claude.ai/oauth/authorize?state=s",true],
    ["grok","https://auth.x.ai/oauth2/authorize?state=s",true],
    ["codex","https://auth.openai.com/codex/device",true],
    ["grok","https://accounts.google.com/o/oauth2/v2/auth",false],
    ["gemini","https://accounts.google.com.evil.test/o/oauth2/v2/auth",false],
    ["claude","https://claude.ai/logout",false],
    ["grok","https://user@auth.x.ai/oauth2/authorize",false],
    ["gemini","https://accounts.google.com:444/o/oauth2/v2/auth",false],
  ] as const)("validates %s %s", async (vendor,url,expected) => {
    const { isSafeOAuthAuthorizationUrl } = await import("../src/lib/oauthImport");
    expect(isSafeOAuthAuthorizationUrl(url,vendor)).toBe(expected);
  });
});
