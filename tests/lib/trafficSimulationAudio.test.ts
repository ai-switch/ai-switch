import { describe, expect, it, vi } from "vitest";
import { TrafficSimulationAudio, simulationSoundProfile, SIMULATION_SOUND_STYLES } from "../../src/lib/trafficSimulationAudio";

function fakeContext() {
  const param = () => ({ value: 0, setValueAtTime: vi.fn(), linearRampToValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() });
  const nodes: any[] = [];
  const node = () => { const n = { connect: vi.fn(), disconnect: vi.fn(), start: vi.fn(), stop: vi.fn(), frequency: param(), gain: param(), Q: param(), type: "", onended: null as null | (() => void) }; nodes.push(n); return n; };
  const context = { currentTime: 0, state: "running", destination: {}, resume: vi.fn(async () => {}), close: vi.fn(async () => {}), createGain: vi.fn(node), createOscillator: vi.fn(node), createBiquadFilter: vi.fn(node) };
  return { context, nodes, factory: vi.fn(() => context as unknown as AudioContext) };
}

describe("local simulation sounds", () => {
  it("normalizes actual amounts, clamps final partial charges and handles equal endpoints", () => {
    expect(simulationSoundProfile("motorcycle", 10, 10, 99).intensity).toBe(0);
    expect(simulationSoundProfile("motorcycle", 99, 10, 99).intensity).toBe(1);
    expect(simulationSoundProfile("motorcycle", 54.5, 10, 99).intensity).toBe(0.5);
    expect(simulationSoundProfile("motorcycle", 1, 10, 99).intensity).toBe(0);
    expect(simulationSoundProfile("motorcycle", 150, 10, 99).intensity).toBe(1);
    expect(simulationSoundProfile("motorcycle", 10, 10, 10).intensity).toBe(0.5);
    expect(simulationSoundProfile("motorcycle", NaN, 10, 99).intensity).toBe(0);
  });

  it("has four distinct profiles and revs the motorcycle higher for larger charges", () => {
    expect(SIMULATION_SOUND_STYLES).toEqual(["motorcycle", "duck", "coins", "spring"]);
    const small = simulationSoundProfile("motorcycle", 10, 10, 99);
    const big = simulationSoundProfile("motorcycle", 99, 10, 99);
    expect(big.endPitch).toBeGreaterThan(small.endPitch);
    expect(big.wobbleDepth).toBeGreaterThan(small.wobbleDepth);
    expect(new Set(SIMULATION_SOUND_STYLES.map((s) => JSON.stringify(simulationSoundProfile(s, 99, 10, 99)))).size).toBe(4);
    expect(simulationSoundProfile("coins", 99, 10, 99).pulses).toBeGreaterThan(simulationSoundProfile("coins", 10, 10, 99).pulses);
  });

  it("allocates lazily, resumes only on explicit unlock and uses bounded volume", async () => {
    const { context, factory } = fakeContext();
    const audio = new TrafficSimulationAudio(factory);
    expect(factory).not.toHaveBeenCalled();
    expect(audio.play("duck", 0.5)).toBe(false);
    expect(await audio.unlock()).toBe(true);
    expect(context.resume).toHaveBeenCalledOnce();
    audio.setVolume(10);
    expect(audio.play("duck", 0.5)).toBe(true);
    expect(context.createOscillator).toHaveBeenCalledTimes(2);
    expect(context.createGain.mock.results[0].value.gain.setValueAtTime).toHaveBeenLastCalledWith(1, 0);
    audio.dispose();
    expect(context.close).toHaveBeenCalledOnce();
  });

  it("drops burst triggers and caps voices without queuing sounds", async () => {
    const { context, factory } = fakeContext();
    const audio = new TrafficSimulationAudio(factory);
    await audio.unlock();
    expect(audio.play("motorcycle", 1)).toBe(true);
    expect(audio.play("motorcycle", 1)).toBe(false);
    for (const time of [0.1, 0.2, 0.3]) { context.currentTime = time; expect(audio.play("motorcycle", 1)).toBe(true); }
    context.currentTime = 0.4;
    expect(audio.play("motorcycle", 1)).toBe(false);
    expect(context.createOscillator).toHaveBeenCalledTimes(8);
    context.currentTime = 2;
    expect(audio.play("motorcycle", 1)).toBe(true);
    audio.dispose();
  });

  it("immediately stops and disconnects all voices, resets throttle and respects mute", async () => {
    const { context, nodes, factory } = fakeContext();
    const audio = new TrafficSimulationAudio(factory);
    await audio.unlock();
    audio.play("spring", 1);
    const oscillators = nodes.filter((n) => n.start.mock.calls.length);
    audio.stop();
    for (const oscillator of oscillators) { expect(oscillator.stop).toHaveBeenLastCalledWith(); expect(oscillator.disconnect).toHaveBeenCalled(); }
    expect(audio.play("coins", 0.5)).toBe(true);
    audio.setVolume(0);
    context.currentTime = 1;
    expect(audio.play("duck", 0.5)).toBe(false);
    audio.dispose();
    expect(await audio.unlock()).toBe(false);
  });

  it("returns nonfatal failure when unsupported, blocked or disposed during resume", async () => {
    expect(await new TrafficSimulationAudio(() => null).unlock()).toBe(false);
    const blocked = fakeContext();
    blocked.context.resume.mockRejectedValue(new Error("blocked"));
    expect(await new TrafficSimulationAudio(blocked.factory).unlock()).toBe(false);
    const pending = fakeContext();
    let finish!: () => void;
    pending.context.resume.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    const audio = new TrafficSimulationAudio(pending.factory);
    const unlocking = audio.unlock();
    audio.dispose(); finish();
    expect(await unlocking).toBe(false);
    expect(audio.play("duck", 1)).toBe(false);
  });
});
