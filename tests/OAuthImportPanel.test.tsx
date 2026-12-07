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

describe("OAuth import panel", () => {
  beforeEach(() => invoke.mockReset());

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
    fireEvent.change(screen.getByLabelText("OAuth 来源"), { target: { value: "gemini" } });
    fireEvent.click(screen.getByRole("button", { name: "开始 OAuth 授权" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("start_subscription_oauth", {
        input: { vendor: "gemini", method: "browser" },
      }),
    );
    expect(invoke).not.toHaveBeenCalledWith("import_subscription_login", expect.anything());
    expect(await screen.findByText(/暂存草稿/)).toBeTruthy();
  });

  it("local-file preparation does not import", async () => {
    invoke.mockResolvedValue({});
    const owner = new OAuthImportOwner();
    render(<OAuthImportPanel onChange={() => {}} owner={owner} text="[]" />);
    expect(screen.getByLabelText("OAuth 凭证草稿")).toBeTruthy();
    expect(invoke).not.toHaveBeenCalledWith("import_subscription_login", expect.anything());
  });
});


describe("real OAuth session lifecycle", () => {
  beforeEach(() => { invoke.mockReset(); openExternal.mockReset(); });
  it.each(["claude", "gemini", "grok"])("polls %s to a reviewable draft without saving", async (vendor) => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "start_subscription_oauth") return { session_id: "real", vendor, method: "browser", phase: "waiting" };
      if (command === "get_subscription_oauth_status") return { session_id: "real", vendor, method: "browser", phase: "succeeded", credential_json: { type: vendor, access_token: "private-fixture" } };
      return {};
    });
    const owner = new OAuthImportOwner();
    render(<OAuthImportPanel text="[]" onChange={() => {}} owner={owner} />);
    fireEvent.change(screen.getByLabelText("OAuth 来源"), { target: { value: vendor } });
    fireEvent.click(screen.getByRole("button", { name: "开始 OAuth 授权" }));
    await waitFor(() => expect(owner.getSnapshot().pending).toHaveLength(1), { timeout: 2500 });
    expect(owner.getSnapshot().pending[0].credentials[0].type).toBe(vendor);
    expect(owner.getSnapshot().busy).toBe(false);
    expect(screen.queryByText("private-fixture")).toBeNull();
  });
  it("rejects untrusted authorization URLs and exposes no raw failure", async () => {
    invoke.mockImplementation(async (command: string) => command === "start_subscription_oauth"
      ? { session_id: "unsafe", vendor: "gemini", phase: "waiting", authorization_url: "https://accounts.google.com.evil.test/authorize?private-secret" }
      : { session_id: "unsafe", phase: "cancelled" });
    render(<OAuthImportPanel text="[]" onChange={() => {}} owner={new OAuthImportOwner()} />);
    fireEvent.change(screen.getByLabelText("OAuth 来源"), { target: { value: "gemini" } });
    fireEvent.click(screen.getByRole("button", { name: "开始 OAuth 授权" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("授权");
    expect(document.body.textContent).not.toContain("private-secret");
    expect(openExternal).not.toHaveBeenCalled();
  });
  it("cancels a session that starts after unmount and never stages late success", async () => {
    let complete!: (value: unknown) => void;
    invoke.mockImplementation((command: string) => command === "start_subscription_oauth"
      ? new Promise((resolve) => { complete = resolve; })
      : Promise.resolve({ session_id: "late", phase: "cancelled" }));
    const owner = new OAuthImportOwner();
    const view = render(<OAuthImportPanel text="[]" onChange={() => {}} owner={owner} />);
    fireEvent.click(screen.getByRole("button", { name: "开始 OAuth 授权" }));
    view.unmount();
    complete({ session_id: "late", vendor: "codex", phase: "succeeded", credential_json: { access_token: "private" } });
    await waitFor(() => expect(owner.getSnapshot().busy).toBe(false));
    expect(owner.getSnapshot().pending).toHaveLength(0);
    expect(invoke).toHaveBeenCalledWith("cancel_subscription_oauth", { session_id: "late" });
  });
});


describe("explicit OAuth draft confirmation", () => {
  beforeEach(() => invoke.mockReset());
  it("only appends the captured credential after explicit review and preserves invalid edits", async () => {
    invoke.mockResolvedValue({ session_id:"review",vendor:"codex",method:"browser",phase:"succeeded",credential_json:{type:"codex",access_token:"draft-private"} });
    const owner = new OAuthImportOwner(); const change = vi.fn();
    const view = render(<OAuthImportPanel text="broken-user-edit" onChange={change} owner={owner} />);
    fireEvent.click(screen.getByRole("button",{name:"开始 OAuth 授权"}));
    const confirm = await screen.findByRole("button",{name:"将授权结果加入草稿"});
    expect(change).not.toHaveBeenCalled();
    fireEvent.click(confirm);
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
  const owner=new OAuthImportOwner();
  render(<OAuthImportPanel text="[]" onChange={()=>{}} owner={owner} />);
  fireEvent.click(screen.getByRole("button",{name:"读取本机 Gemini 凭据"}));
  await waitFor(()=>expect(owner.getSnapshot().pending).toHaveLength(1));
  expect(owner.getSnapshot().pending[0].credentials[0].type).toBe("gemini");
  expect(invoke).not.toHaveBeenCalledWith("import_subscription_login",expect.anything());
});
