import { beforeEach, describe, expect, it, vi } from "vitest";
import { watchRouteProxyLiveLog } from "../src/lib/api/client";
import type { RouteProxyLiveLogEntry } from "../src/lib/api/types";

const host = vi.hoisted(() => ({ call: vi.fn(), subscribe: vi.fn() }));
vi.mock("../src/lib/transport", () => ({ getTransport: () => host }));
const entry = (id: string, platform = "codex") => ({ id, platform } as RouteProxyLiveLogEntry);

describe("gateway live log lifecycle", () => {
  beforeEach(() => vi.resetAllMocks());
  it("subscribes once, merges events with the snapshot and releases exactly once", async () => {
    let event!: (entry: RouteProxyLiveLogEntry) => void;
    const unlisten = vi.fn();
    host.subscribe.mockImplementation(async (_name, handler) => { event = handler; return unlisten; });
    host.call.mockImplementation(async (name) => {
      if (name === "subscribe_route_proxy_live_log") { event(entry("new")); return [entry("old"), entry("new")]; }
    });
    const update = vi.fn();
    const release = await watchRouteProxyLiveLog("codex", update);
    expect(host.subscribe).toHaveBeenCalledWith("route-proxy-live-log", expect.any(Function));
    expect(update).toHaveBeenLastCalledWith([entry("old"), entry("new")]);
    event(entry("other", "claude"));
    expect(update).toHaveBeenCalledTimes(2);
    event(entry("third"));
    expect(update).toHaveBeenLastCalledWith([entry("old"), entry("new"), entry("third")]);
    await release(); await release();
    expect(unlisten).toHaveBeenCalledTimes(1);
    expect(host.call.mock.calls.map(([name]) => name)).toEqual(["subscribe_route_proxy_live_log", "unsubscribe_route_proxy_live_log"]);
    event(entry("late"));
    expect(update).toHaveBeenCalledTimes(3);
  });
  it("releases the event listener if the snapshot cannot be loaded", async () => {
    const unlisten = vi.fn();
    host.subscribe.mockResolvedValue(unlisten);
    host.call.mockRejectedValue(new Error("snapshot unavailable"));
    await expect(watchRouteProxyLiveLog("codex", vi.fn())).rejects.toThrow();
    expect(unlisten).toHaveBeenCalledTimes(1);
    expect(host.call).toHaveBeenCalledTimes(1);
  });
});
