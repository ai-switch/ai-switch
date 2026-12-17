import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const openExternal = vi.hoisted(() => vi.fn());
vi.mock("../src/lib/openExternal", () => ({ openExternal }));

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  isDesktop: () => true,
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { OAuthImportPanel } from "../src/components/accounts/OAuthImportPanel";
import { OAuthImportOwner } from "../src/lib/oauthImport";

beforeEach(() => {
  invoke.mockReset();
  openExternal.mockReset();
});

describe("OAuth import panel", () => {
  it("stages a successful authorization without saving to the account pool", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "start_subscription_oauth") {
        return {
          session_id: "session-1",
          vendor: "gemini",
          method: "browser",
          phase: "succeeded",
          credential_json: { access_token: "synthetic" },
        };
      }
      return {};
    });
    const owner = new OAuthImportOwner();
    render(<OAuthImportPanel onChange={() => {}} onBusyChange={() => {}} owner={owner} text="[]" />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Gemini" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("start_subscription_oauth", {
        input: { vendor: "gemini", method: "browser" },
      }),
    );
    expect(invoke).not.toHaveBeenCalledWith("import_subscription_login", expect.anything());
    expect(await screen.findByText(/已追加 1 条凭证，尚未保存/)).toBeTruthy();
  });

  it("local-file preparation does not import", async () => {
    invoke.mockResolvedValue({});
    const owner = new OAuthImportOwner();
    render(<OAuthImportPanel onChange={() => {}} owner={owner} text="[]" />);
    expect(screen.getByLabelText("OAuth 凭证列表")).toBeTruthy();
    expect(invoke).not.toHaveBeenCalledWith("import_subscription_login", expect.anything());
  });
});


describe("real OAuth session lifecycle", () => {
  it.each(["claude", "gemini", "grok"])("polls %s to a reviewable draft without saving", async (vendor) => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "start_subscription_oauth") return { session_id: "real", vendor, method: "browser", phase: "waiting" };
      if (command === "get_subscription_oauth_status") return { session_id: "real", vendor, method: "browser", phase: "succeeded", credential_json: { type: vendor, access_token: "private-fixture" } };
      return {};
    });
    const owner = new OAuthImportOwner();
    const change = vi.fn();
    const view = render(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    fireEvent.click(screen.getByRole("button", { name: `OAuth 登录 ${vendor[0].toUpperCase()}${vendor.slice(1)}` }));
    view.rerender(<OAuthImportPanel text='[{"type":"user-edit"}]' onChange={change} owner={owner} />);
    await waitFor(() => expect(change).toHaveBeenCalledTimes(1), { timeout: 2500 });
    expect(JSON.parse(change.mock.calls[0][0])).toEqual([{ type: "user-edit" }, { type: vendor, access_token: "private-fixture" }]);
    expect(owner.getSnapshot().pending).toHaveLength(0);
    expect(owner.getSnapshot().busy).toBe(false);
    expect(screen.queryByText("private-fixture")).toBeNull();
  });
  it("rejects untrusted authorization URLs and exposes no raw failure", async () => {
    invoke.mockImplementation(async (command: string) => command === "start_subscription_oauth"
      ? { session_id: "unsafe", vendor: "gemini", phase: "waiting", authorization_url: "https://accounts.google.com.evil.test/authorize?private-secret" }
      : { session_id: "unsafe", phase: "cancelled" });
    render(<OAuthImportPanel text="[]" onChange={() => {}} owner={new OAuthImportOwner()} />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Gemini" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("授权");
    expect(document.body.textContent).not.toContain("private-secret");
    expect(openExternal).not.toHaveBeenCalled();
  });
  it("cancels a waiting session that starts after unmount without importing", async () => {
    let complete!: (value: unknown) => void;
    invoke.mockImplementation((command: string) => command === "start_subscription_oauth"
      ? new Promise((resolve) => { complete = resolve; })
      : Promise.resolve({ session_id: "late", phase: "cancelled" }));
    const owner = new OAuthImportOwner();
    const view = render(<OAuthImportPanel text="[]" onChange={() => {}} owner={owner} />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Codex" }));
    view.unmount();
    complete({ session_id: "late", vendor: "codex", phase: "waiting" });
    await waitFor(() => expect(owner.getSnapshot().busy).toBe(false));
    expect(owner.getSnapshot().pending).toHaveLength(0);
    expect(invoke).toHaveBeenCalledWith("cancel_subscription_oauth", { session_id: "late" });
  });
});


describe("reviewable OAuth drafts", () => {
  it("does not overwrite invalid edits and offers an explicit retry", async () => {
    invoke.mockResolvedValue({ session_id:"review",vendor:"codex",method:"browser",phase:"succeeded",credential_json:{type:"codex",access_token:"draft-private"} });
    const owner = new OAuthImportOwner(); const change = vi.fn();
    const view = render(<OAuthImportPanel text="broken-user-edit" onChange={change} owner={owner} />);
    fireEvent.click(screen.getByRole("button",{name:"OAuth 登录 Codex"}));
    const confirm = await screen.findByRole("button",{name:"重试追加凭证"});
    expect(change).not.toHaveBeenCalled();
    expect(await screen.findByRole("alert")).toHaveTextContent("JSON");
    expect(owner.getSnapshot().pending).toHaveLength(1);
    view.rerender(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    fireEvent.click(confirm);
    expect(JSON.parse(change.mock.calls[0][0])).toEqual([{type:"codex",access_token:"draft-private"}]);
    expect(owner.getSnapshot().pending).toHaveLength(0);
  });
});

it("reads an existing Gemini login into a confirmation draft without importing", async () => {
  invoke.mockImplementation(async command => command==="prepare_subscription_login" ? [{type:"gemini",access_token:"local-private"}] : []);
  const change = vi.fn();
  render(<OAuthImportPanel text="[]" onChange={change} owner={new OAuthImportOwner()} />);
  fireEvent.click(screen.getByText("本机凭证读取（非 OAuth 授权）"));
  fireEvent.click(screen.getByRole("button", { name: "读取本机 Gemini 凭证" }));
  await waitFor(() => expect(change).toHaveBeenCalledTimes(1));
  expect(JSON.parse(change.mock.calls[0][0])).toEqual([{ type: "gemini", access_token: "local-private" }]);
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenCalledWith("prepare_subscription_login", { vendor: "gemini" });
});

describe("OAuth close and cancellation races", () => {
  const waiting = { session_id: "pending", vendor: "codex", method: "browser", phase: "waiting" };
  const success = { ...waiting, phase: "succeeded", credential_json: { type: "codex" } };

  it.each(["succeeded", "waiting", "error"])("recovers an owned session when closing returns %s", async (outcome) => {
    invoke.mockImplementation(async command => {
      if (command === "start_subscription_oauth") return waiting;
      if (command === "cancel_subscription_oauth") {
        if (outcome === "error") throw new Error("private-fixture");
        return outcome === "waiting" ? waiting : success;
      }
      if (command === "get_subscription_oauth_status") return success;
    });
    const owner = new OAuthImportOwner();
    const change = vi.fn();
    const view = render(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Codex" }));
    await waitFor(() => expect(owner.getSnapshot().sessionId).toBe("pending"));
    view.unmount();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cancel_subscription_oauth", { session_id: "pending" }));
    expect(change).not.toHaveBeenCalled();
    render(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    await waitFor(() => expect(change).toHaveBeenCalledTimes(1), { timeout: 2500 });
    expect(owner.getSnapshot()).toEqual({ busy: false, sessionId: null, pending: [] });
    expect(JSON.parse(change.mock.calls[0][0])).toEqual([{ type: "codex" }]);
    expect(document.body.textContent).not.toContain("private-fixture");
  });

  it("keeps an authorization completed before cancellation and opens each link only once", async () => {
    const authorization_url = "https://auth.openai.com/authorize?state=test";
    invoke.mockImplementation(async command => command === "cancel_subscription_oauth" ? success : { ...waiting, authorization_url });
    const change = vi.fn();
    render(<OAuthImportPanel text="[]" onChange={change} owner={new OAuthImportOwner()} />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Codex" }));
    await waitFor(() => expect(openExternal).toHaveBeenCalledWith(authorization_url));
    fireEvent.click(screen.getByRole("button", { name: "取消授权" }));
    await waitFor(() => expect(change).toHaveBeenCalledTimes(1));
    expect(openExternal).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("button", { name: "OAuth 登录 Grok" })).toBeEnabled();
  });

  it("keeps results in the owner when a successful start returns after unmount", async () => {
    let resolve!: (value: unknown) => void;
    invoke.mockReturnValueOnce(new Promise(done => { resolve = done; }));
    const change = vi.fn();
    const owner = new OAuthImportOwner();
    const view = render(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    fireEvent.click(screen.getByRole("button", { name: "OAuth 登录 Codex" }));
    view.unmount();
    resolve(success);
    await waitFor(() => expect(owner.getSnapshot().pending).toHaveLength(1));
    expect(change).not.toHaveBeenCalled();
    render(<OAuthImportPanel text="[]" onChange={change} owner={owner} />);
    await waitFor(() => expect(change).toHaveBeenCalledTimes(1));
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});
