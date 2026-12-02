import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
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
