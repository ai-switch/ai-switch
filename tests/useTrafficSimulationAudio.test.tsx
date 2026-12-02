import { StrictMode, type ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useTrafficSimulationAudio } from "../src/lib/useTrafficSimulationAudio";
import { advanceTrafficSimulation, createTrafficSimulation } from "../src/lib/trafficSimulation";

const sound = vi.hoisted(() => ({ unlock: vi.fn(), play: vi.fn(), stop: vi.fn(), dispose: vi.fn(), setVolume: vi.fn() }));
vi.mock("../src/lib/trafficSimulationAudio", async (importOriginal) => ({
  ...await importOriginal<typeof import("../src/lib/trafficSimulationAudio")>(),
  TrafficSimulationAudio: vi.fn(function () { return sound; }),
}));
const catalog = { clients: [{ client_key: "zcode", display_name: "ZCode", platforms: ["codex"], file_status: "managed" }],
  accounts: [{ id: "a", display_name: "A", platform: "codex", route_priority: 1, kind: "api", status: "ok", max_concurrency: 4, active_request_count: 0 }] };
const settings = { initialBalance: 999, requestAmountMin: 10, requestAmountMax: 99, requestsPerSecond: 0.5 };
const run = () => createTrafficSimulation(catalog, ["a"], settings)!;

beforeEach(() => { vi.clearAllMocks(); sound.unlock.mockResolvedValue(true); Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" }); });
afterEach(() => vi.restoreAllMocks());

describe("simulation arrival audio lifecycle", () => {
  it("is disabled by default and does not unlock or play for real/disabled traffic", () => {
    const initial = run();
    const { result, rerender } = renderHook(({ session }) => useTrafficSimulationAudio(session), { initialProps: { session: initial } });
    expect(result.current.settings).toEqual({ enabled: false, style: "motorcycle", volume: 0.2 });
    rerender({ session: advanceTrafficSimulation(initial, 650) });
    expect(sound.unlock).not.toHaveBeenCalled(); expect(sound.play).not.toHaveBeenCalled();
  });

  it("plays once at arrival with the actual sampled amount, not at dispatch/rerender", async () => {
    const initial = run();
    const { result, rerender } = renderHook(({ session }) => useTrafficSimulationAudio(session), { initialProps: { session: initial } });
    await act(async () => result.current.changeEnabled(true));
    expect(sound.unlock).toHaveBeenCalledOnce(); expect(sound.play).not.toHaveBeenCalled();
    const arrived = advanceTrafficSimulation(initial, 650);
    rerender({ session: arrived });
    const amount = arrived.charges[0].charge.amount_micros / 1_000_000;
    expect(sound.play).toHaveBeenCalledTimes(1);
    expect(sound.play).toHaveBeenCalledWith("motorcycle", (amount - 10) / 89);
    rerender({ session: { ...arrived } });
    act(() => result.current.changeStyle("duck"));
    expect(sound.play).toHaveBeenCalledTimes(1);
  });

  it("does not backfill when enabling mid-run and handles reused request IDs on reset", async () => {
    const initial = run(); const arrived = advanceTrafficSimulation(initial, 650);
    const { result, rerender } = renderHook(({ session }) => useTrafficSimulationAudio(session), { initialProps: { session: initial } });
    rerender({ session: arrived });
    await act(async () => result.current.changeEnabled(true));
    expect(sound.play).not.toHaveBeenCalled();
    const nextRun = run(); rerender({ session: nextRun });
    rerender({ session: advanceTrafficSimulation(nextRun, 650) });
    expect(sound.play).toHaveBeenCalledOnce();
  });

  it("previews chosen style/volume without running, then mutes/stops/closes on cleanup", async () => {
    const { result, unmount } = renderHook(() => useTrafficSimulationAudio(null));
    act(() => { result.current.changeStyle("spring"); result.current.changeVolume(0.35); });
    await act(async () => result.current.changeEnabled(true));
    await act(async () => result.current.preview());
    expect(sound.setVolume).toHaveBeenLastCalledWith(0.35);
    expect(sound.play).toHaveBeenLastCalledWith("spring", 0.65);
    act(() => result.current.changeEnabled(false));
    expect(sound.stop).toHaveBeenCalled();
    sound.play.mockClear();
    await act(async () => result.current.preview());
    expect(sound.play).not.toHaveBeenCalled();
    unmount(); expect(sound.dispose).toHaveBeenCalledOnce();
  });

  it("silences background/stop/reset immediately and resumes without replaying old arrivals", async () => {
    const initial = run();
    const { result, rerender } = renderHook(({ session }) => useTrafficSimulationAudio(session), { initialProps: { session: initial as typeof initial | null } });
    await act(async () => result.current.changeEnabled(true));
    const arrived = advanceTrafficSimulation(initial, 650); rerender({ session: arrived });
    sound.stop.mockClear(); sound.play.mockClear();
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    act(() => document.dispatchEvent(new Event("visibilitychange")));
    expect(sound.stop).toHaveBeenCalledOnce();
    rerender({ session: advanceTrafficSimulation(arrived, 2000) });
    expect(sound.play).not.toHaveBeenCalled();
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    act(() => document.dispatchEvent(new Event("visibilitychange")));
    rerender({ session: advanceTrafficSimulation(arrived, 2000) });
    expect(sound.play).not.toHaveBeenCalled();
    act(() => result.current.stop()); expect(sound.stop).toHaveBeenCalledTimes(2);
    rerender({ session: null }); expect(sound.stop).toHaveBeenCalledTimes(3);
  });

  it("does not leak an awaited preview after mute, background, stop or unmount", async () => {
    for (const cancel of ["mute", "hidden", "stop", "unmount"] as const) {
      Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
      const { result, unmount } = renderHook(() => useTrafficSimulationAudio(null));
      sound.unlock.mockResolvedValue(true);
      await act(async () => result.current.changeEnabled(true));
      let resolve!: (value: boolean) => void;
      sound.unlock.mockImplementationOnce(() => new Promise<boolean>((done) => { resolve = done; }));
      let pending!: Promise<void>;
      act(() => { pending = result.current.preview(); });
      if (cancel === "mute") act(() => result.current.changeEnabled(false));
      if (cancel === "stop") act(() => result.current.stop());
      if (cancel === "hidden") { Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" }); act(() => document.dispatchEvent(new Event("visibilitychange"))); }
      if (cancel === "unmount") unmount();
      sound.play.mockClear();
      await act(async () => { resolve(true); await pending; });
      expect(sound.play).not.toHaveBeenCalled();
      if (cancel !== "unmount") unmount();
    }
  });

  it("keeps simulation usable and reports unsupported or rejected audio, including play failures", async () => {
    sound.unlock.mockResolvedValue(false);
    const initial = run();
    const { result, rerender } = renderHook(({ session }) => useTrafficSimulationAudio(session), { initialProps: { session: initial } });
    await act(async () => result.current.changeEnabled(true));
    expect(result.current.unavailable).toBe(true);
    sound.unlock.mockResolvedValue(true);
    await act(async () => result.current.prepare());
    expect(result.current.unavailable).toBe(false);
    sound.play.mockImplementationOnce(() => { throw new Error("audio device lost"); });
    rerender({ session: advanceTrafficSimulation(initial, 650) });
    expect(result.current.unavailable).toBe(true);
  });

  it("works after React StrictMode's mount cleanup without unlocking from effects", async () => {
    const wrapper = ({ children }: { children: ReactNode }) => <StrictMode>{children}</StrictMode>;
    const { result } = renderHook(() => useTrafficSimulationAudio(null), { wrapper });
    expect(sound.unlock).not.toHaveBeenCalled();
    await act(async () => result.current.changeEnabled(true));
    await act(async () => result.current.preview());
    expect(sound.play).toHaveBeenCalledWith("motorcycle", 0.65);
  });
});
