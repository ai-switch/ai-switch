import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { getUsageOverview, listRouteCredentials } from "../src/lib/api/client";

describe("otools sync API contracts", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("serializes existing read-only account commands with stable payload keys", async () => {
    invoke.mockResolvedValueOnce([]);
    await expect(listRouteCredentials("claude")).resolves.toEqual([]);
    expect(invoke).toHaveBeenCalledWith("list_route_credentials", { platform: "claude" });
  });

  it("serializes usage commands with the required page and timezone fields", async () => {
    invoke.mockResolvedValueOnce({ rows: [] });
    await getUsageOverview(null, 2, 25);
    const [command, args] = invoke.mock.calls[0];
    expect(command).toBe("get_usage_overview");
    expect(args).toMatchObject({ since: null, page: 2, page_size: 25 });
    expect(typeof args?.utc_offset_minutes).toBe("number");
  });

  it("surfaces transport errors for missing arguments instead of returning empty data", async () => {
    invoke.mockRejectedValueOnce(new Error("missing argument: platform"));
    await expect(listRouteCredentials("")).rejects.toThrow("missing argument");
  });
});
