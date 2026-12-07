import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { SubscriptionLoginDialog } from "../src/components/accounts/SubscriptionLoginDialog";
import { detectSubscriptionLogin, importSubscriptionLogin } from "../src/lib/api/client";

describe("subscription login", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("detection only asks for a path and never imports", async () => {
    invoke.mockResolvedValueOnce("/tmp/home/.gemini/oauth_creds.json");
    await expect(detectSubscriptionLogin("gemini")).resolves.toBe(
      "/tmp/home/.gemini/oauth_creds.json",
    );
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("detect_subscription_login", { vendor: "gemini" });
  });

  it("shows the detected path and requires explicit confirmation", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "detect_subscription_login") return "/tmp/home/.claude/.credentials.json";
      return [];
    });
    render(
      <SubscriptionLoginDialog onClose={() => {}} onImported={() => {}} open />,
    );

    expect(await screen.findByText(/检测到本机凭据文件/)).toBeTruthy();
    const save = screen.getByRole("button", { name: "显式导入" }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);

    fireEvent.change(screen.getByLabelText("订阅导入批次名称"), {
      target: { value: "batch-1" },
    });
    await waitFor(() => expect(save.disabled).toBe(false));
    fireEvent.click(save);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("import_subscription_login", {
        vendor: "claude",
        batchName: "batch-1",
        path: "/tmp/home/.claude/.credentials.json",
      }),
    );
  });

  it("forwards a caller supplied path through the import wrapper", async () => {
    invoke.mockResolvedValueOnce([]);
    await importSubscriptionLogin("grok", "grok-batch", "/tmp/grok.json");
    expect(invoke).toHaveBeenCalledWith("import_subscription_login", {
      vendor: "grok",
      batchName: "grok-batch",
      path: "/tmp/grok.json",
    });
  });
});

it("redacts unexpected local-login detection errors", async () => {
  invoke.mockRejectedValue(new Error("private-credential-fixture"));
  render(<SubscriptionLoginDialog open onClose={()=>{}} onImported={()=>{}} />);
  await waitFor(()=>expect(document.body.textContent).not.toContain("private-credential-fixture"));
  expect(await screen.findByText(/读取.*失败|无法.*凭据/)).toBeInTheDocument();
});
