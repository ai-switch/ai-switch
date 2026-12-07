import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { getRouteProxyActiveAttempts } from "../src/lib/api/client";
import { useTrafficActivity } from "../src/lib/useTrafficActivity";
import type { ActiveProxyAttemptEvent, ActiveProxyAttemptSnapshot } from "../src/lib/api/types";

vi.mock("../src/lib/api/client", () => ({ getRouteProxyActiveAttempts: vi.fn() }));
const { subscribe, release } = vi.hoisted(() => ({ subscribe: vi.fn(), release: vi.fn() }));
vi.mock("../src/lib/transport", () => ({ getTransport: () => ({ subscribe }) }));
let onEvent: (event: ActiveProxyAttemptEvent) => void;
const snap = (sequence = 0, epoch = "runtime"): ActiveProxyAttemptSnapshot => ({ epoch, sequence, active: [] });
const finish = (sequence: number, epoch = "runtime"): ActiveProxyAttemptEvent => ({ epoch, sequence, action: "finished", attempt: {
  request_id: `r${sequence}`, attempt_id: `a${sequence}`, credential_id: "account", credential_name: "Account", platform: "codex", client_key: "zcode", started_at: "2026-12-04T00:00:00Z",
} });
beforeEach(() => {
  vi.clearAllMocks();
  subscribe.mockImplementation(async (_topic, handler) => { onEvent = handler; return release; });
  vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap());
});

describe("live finishes", () => {
  it("remembers only accepted finishes once and bounds the history to 32", async () => {
    const { result } = renderHook(() => useTrafficActivity());
    await waitFor(() => expect(result.current.snapshot).toEqual(snap()));
    act(() => { for (let n = 1; n <= 40; n++) onEvent(finish(n)); onEvent(finish(40)); });
    expect(result.current.recentFinishes).toHaveLength(32);
    expect(result.current.recentFinishes[0].event.sequence).toBe(9);
    expect(result.current.recentFinishes[31].event.sequence).toBe(40);
    expect(result.current.recentFinishes[0].receivedAt).toBeGreaterThan(0);
  });

  it("does not reconstruct charges already absorbed by a snapshot after a gap", async () => {
    const { result } = renderHook(() => useTrafficActivity());
    await waitFor(() => expect(result.current.snapshot).toEqual(snap()));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(5));
    await act(async () => onEvent(finish(5)));
    expect(result.current.snapshot?.sequence).toBe(5);
    expect(result.current.recentFinishes).toEqual([]);
    act(() => onEvent(finish(6)));
    expect(result.current.recentFinishes.map((row) => row.event.sequence)).toEqual([6]);
  });

  it("clears finishes on runtime change and ignores the retired epoch", async () => {
    const { result } = renderHook(() => useTrafficActivity());
    await waitFor(() => expect(result.current.snapshot).toEqual(snap()));
    act(() => onEvent(finish(1)));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(0, "new"));
    await act(async () => onEvent(finish(1, "new")));
    expect(result.current.recentFinishes.map((row) => row.event.epoch)).toEqual(["new"]);
    act(() => onEvent(finish(2)));
    expect(result.current.recentFinishes.map((row) => row.event.epoch)).toEqual(["new"]);
  });

  it("disabling releases the subscription, clears finishes and ignores late events", async () => {
    const { result, rerender } = renderHook(({ enabled }) => useTrafficActivity(enabled), { initialProps: { enabled: true } });
    await waitFor(() => expect(result.current.snapshot).toEqual(snap()));
    act(() => onEvent(finish(1)));
    rerender({ enabled: false });
    act(() => onEvent(finish(2)));
    expect(result.current.recentFinishes).toEqual([]);
    expect(release).toHaveBeenCalledTimes(1);
  });
  it("does not replay a hidden finish when an initial snapshot resolves after visibility returns", async () => {
    let resolve!: (snapshot: ActiveProxyAttemptSnapshot) => void;
    vi.mocked(getRouteProxyActiveAttempts).mockReturnValue(new Promise((done) => { resolve = done; }));
    const { result } = renderHook(() => useTrafficActivity());
    await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    try { act(() => onEvent(finish(1))); }
    finally { Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" }); }
    await act(async () => resolve(snap()));
    expect(result.current.snapshot?.sequence).toBe(1);
    expect(result.current.recentFinishes).toEqual([]);
  });

});
