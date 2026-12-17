import { beforeEach, expect, it, vi } from "vitest";
import { listRouteProxyModels, routeConfigWriteIsStale, writeRouteProxyConfigs } from "../src/lib/api/client";
const host = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("../src/lib/transport", () => ({ getTransport: () => host }));
beforeEach(() => host.call.mockReset());
it("enumerates actual pool models through the host even when the gateway is stopped", async () => {
  host.call.mockResolvedValue([{ id: "account/gpt-real" }]);
  expect(await listRouteProxyModels("codex")).toEqual([{ id: "account/gpt-real" }]);
  expect(host.call).toHaveBeenCalledWith("list_route_proxy_models", { platform: "codex" });
});
it("uses the same explicit default model in write and stale-preview contracts", async () => {
  host.call.mockResolvedValue([]);
  await writeRouteProxyConfigs(null, "codex", ["codex", "zcode"], "account/gpt-real");
  await routeConfigWriteIsStale(null, "codex", ["codex", "zcode"], "account/gpt-real");
  for (const command of ["write_route_proxy_configs", "route_config_write_is_stale"]) {
    expect(host.call).toHaveBeenCalledWith(command, { baseUrl: null, platform: "codex", clientKeys: ["codex", "zcode"], codexDefaultModel: "account/gpt-real" });
  }
});
it("omits the default-model field from write and stale-preview payloads when there is no override", async () => {
  host.call.mockResolvedValue([]);
  await writeRouteProxyConfigs(null, "codex", ["codex"], null);
  await routeConfigWriteIsStale(null, "codex", ["codex"], null);

  expect(host.call).toHaveBeenNthCalledWith(1, "write_route_proxy_configs", {
    baseUrl: null,
    platform: "codex",
    clientKeys: ["codex"],
  });
  expect(host.call).toHaveBeenNthCalledWith(2, "route_config_write_is_stale", {
    baseUrl: null,
    platform: "codex",
    clientKeys: ["codex"],
  });
});
