import { beforeEach, describe, expect, it, vi } from "vitest";
import { fetchRouteProxyModels } from "../src/lib/routeProxyModels";

const host = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("../src/lib/transport", () => ({ getTransport: () => host }));

beforeEach(() => {
  host.call.mockReset();
});

describe("route proxy model catalog", () => {
  it("reads model metadata through the management transport without using the listener", async () => {
    const models = [{
      id: "account/model",
      owned_by: "ai-switch",
      context_window: 400_000,
      supported_reasoning_levels: [{ effort: "high" }],
      default_reasoning_level: "high",
    }];
    host.call.mockResolvedValue(models);
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    try {
      await expect(fetchRouteProxyModels("codex")).resolves.toEqual(models);
      expect(host.call).toHaveBeenCalledTimes(1);
      expect(host.call).toHaveBeenCalledWith("list_route_proxy_catalog", { platform: "codex" });
      expect(fetchSpy).not.toHaveBeenCalled();
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("surfaces an invalid platform rather than falling back to the gateway", async () => {
    host.call.mockRejectedValue({ code: "platform.unknown", message: "Platform is not recognized" });
    await expect(fetchRouteProxyModels("invalid-pool")).rejects.toMatchObject({ code: "platform.unknown" });
    expect(host.call).toHaveBeenCalledTimes(1);
    expect(host.call).toHaveBeenCalledWith("list_route_proxy_catalog", { platform: "invalid-pool" });
  });
});
