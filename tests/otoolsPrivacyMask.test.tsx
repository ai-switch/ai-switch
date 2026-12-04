import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { PrivacyMaskSettings } from "../src/components/settings/PrivacyMaskSettings";
import { getPrivacyMaskInsights } from "../src/lib/api/client";

describe("privacy mask audit", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("shows placeholders only and never renders original values", async () => {
    invoke.mockResolvedValueOnce([
      {
        occurred_at: "2026-12-01T00:00:00Z",
        platform: "claude",
        rule_kind: "rule",
        placeholder: "⟦PM_0000000000000001⟧",
        direction: "outbound",
        char_length: 12,
        prefix: "sk",
      },
    ]);
    const rows = await getPrivacyMaskInsights(10);
    expect(invoke).toHaveBeenCalledWith("get_privacy_mask_insights", { limit: 10 });
    expect(rows[0].placeholder).toBe("⟦PM_0000000000000001⟧");

    invoke.mockResolvedValueOnce(rows);
    render(<PrivacyMaskSettings />);
    expect(await screen.findByText("⟦PM_0000000000000001⟧")).toBeTruthy();
    expect(screen.queryByText("sk-synthetic-secret")).toBeNull();
  });

  it("reports an empty audit instead of inventing rows", async () => {
    invoke.mockResolvedValueOnce([]);
    render(<PrivacyMaskSettings />);
    expect(await screen.findByText("窗口内没有脱敏记录。")).toBeTruthy();
  });

  it("keeps audit read failures visible without inventing records", async () => {
    invoke.mockRejectedValueOnce(new Error("audit service unavailable"));
    render(<PrivacyMaskSettings />);
    expect(await screen.findByRole("alert")).toHaveTextContent("audit service unavailable");
    expect(screen.getByRole("heading", { name: "脱敏审计" })).toBeInTheDocument();
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
    expect(screen.queryByText("窗口内没有脱敏记录。")).not.toBeInTheDocument();
  });
});
