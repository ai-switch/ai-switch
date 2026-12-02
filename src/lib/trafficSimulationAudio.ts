/** Local, synthetic UI sounds only. Never used for real gateway traffic. */
export const SIMULATION_SOUND_STYLES = ["motorcycle", "duck", "coins", "spring"] as const;
export type SimulationSoundStyle = typeof SIMULATION_SOUND_STYLES[number];
export type SimulationSoundSettings = { enabled: boolean; style: SimulationSoundStyle; volume: number };
export const DEFAULT_SIMULATION_SOUND: SimulationSoundSettings = { enabled: false, style: "motorcycle", volume: 0.2 };
const clamp = (n: number) => Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 0;

/** Amounts are USD, not micros. A clipped final payment stays at the low end. */
export function simulationSoundProfile(style: SimulationSoundStyle, amount: number, minimum: number, maximum: number) {
  const intensity = !Number.isFinite(amount) ? 0 : maximum > minimum
    ? clamp((amount - minimum) / (maximum - minimum)) : amount < minimum ? 0 : 0.5;
  return soundProfile(style, intensity);
}

function soundProfile(style: SimulationSoundStyle, intensity: number) {
  const x = clamp(intensity);
  const common = { intensity: x, pulses: 1, waveform: "sine" as OscillatorType, filter: "lowpass" as BiquadFilterType,
    cutoff: 5000, resonance: 0.7, wobbleHz: 10, wobbleDepth: 0, pitch: 300, endPitch: 100, duration: 0.35 };
  switch (style) {
    case "motorcycle": return { ...common, waveform: "sawtooth" as const, pitch: 45 + 75 * x, endPitch: 65 + 215 * x,
      duration: 0.48 + 0.12 * x, cutoff: 280 + 1300 * x, wobbleHz: 22 + 35 * x, wobbleDepth: 12 + 35 * x };
    case "duck": return { ...common, waveform: "square" as const, filter: "bandpass" as const, pitch: 380 + 220 * x,
      endPitch: 180 + 120 * x, duration: 0.16 + 0.23 * x, cutoff: 950 + 650 * x, resonance: 7, wobbleHz: 35, wobbleDepth: 35 + 70 * x };
    case "coins": return { ...common, pitch: 1500 + 450 * x, endPitch: 2300 + 500 * x, duration: 0.18 + 0.3 * x,
      pulses: 1 + Math.round(3 * x), wobbleHz: 180, wobbleDepth: 15 };
    case "spring": return { ...common, pitch: 420 + 500 * x, endPitch: 75 + 70 * x, duration: 0.2 + 0.4 * x,
      wobbleHz: 12 + 9 * x, wobbleDepth: 40 + 130 * x };
  }
}

function browserAudioContext(): AudioContext | null {
  const Constructor = window.AudioContext ?? (window as typeof window & { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  return Constructor ? new Constructor() : null;
}
type Voice = { end: number; stop: () => void };

export class TrafficSimulationAudio {
  private context: AudioContext | null = null;
  private master: GainNode | null = null;
  private volume = DEFAULT_SIMULATION_SOUND.volume;
  private voices = new Set<Voice>();
  private lastPlayedAt = -Infinity;
  private disposed = false;

  constructor(private readonly factory: () => AudioContext | null = browserAudioContext) {}

  /** Call directly from an enable/start/preview gesture, not from a React effect. */
  async unlock(): Promise<boolean> {
    if (this.disposed) return false;
    try {
      if (!this.context) {
        this.context = this.factory();
        if (!this.context) return false;
        this.master = this.context.createGain();
        this.master.gain.setValueAtTime(this.volume, this.context.currentTime);
        this.master.connect(this.context.destination);
      }
      await this.context.resume();
      return !this.disposed && this.context.state === "running";
    } catch { return false; }
  }

  setVolume(volume: number) {
    this.volume = clamp(volume);
    if (this.context && this.master && !this.disposed) this.master.gain.setValueAtTime(this.volume, this.context.currentTime);
    if (this.volume === 0) this.stop();
  }

  /** Drop excess effects rather than build a delayed audio queue. */
  play(style: SimulationSoundStyle, intensity: number): boolean {
    const context = this.context;
    if (this.disposed || !context || !this.master || context.state !== "running" || !this.volume) return false;
    const now = context.currentTime;
    for (const voice of this.voices) if (voice.end <= now) voice.stop();
    if (now - this.lastPlayedAt < 0.09 || this.voices.size >= 4) return false;
    const profile = soundProfile(style, intensity);
    const carrier = context.createOscillator();
    const wobble = context.createOscillator();
    const modulation = context.createGain();
    const filter = context.createBiquadFilter();
    const envelope = context.createGain();
    const nodes: AudioNode[] = [carrier, wobble, modulation, filter, envelope];
    let stopped = false;
    const voice: Voice = { end: now + profile.duration + 0.02, stop: () => {
      if (stopped) return;
      stopped = true;
      carrier.onended = null;
      for (const oscillator of [carrier, wobble]) { try { oscillator.stop(); } catch { /* Already ended. */ } }
      nodes.forEach((node) => node.disconnect());
      this.voices.delete(voice);
    } };
    this.voices.add(voice);
    try {
      carrier.type = profile.waveform;
      carrier.frequency.setValueAtTime(profile.pitch, now);
      carrier.frequency.exponentialRampToValueAtTime(profile.endPitch, now + profile.duration);
      wobble.frequency.setValueAtTime(profile.wobbleHz, now);
      modulation.gain.setValueAtTime(profile.wobbleDepth, now);
      wobble.connect(modulation); modulation.connect(carrier.frequency);
      filter.type = profile.filter;
      filter.frequency.setValueAtTime(profile.cutoff, now); filter.Q.setValueAtTime(profile.resonance, now);
      carrier.connect(filter); filter.connect(envelope); envelope.connect(this.master);
      const pulseDuration = profile.duration / profile.pulses;
      for (let pulse = 0; pulse < profile.pulses; pulse++) {
        const time = now + pulse * pulseDuration;
        envelope.gain.setValueAtTime(0.0001, time);
        envelope.gain.linearRampToValueAtTime(0.24, time + 0.008);
        envelope.gain.exponentialRampToValueAtTime(0.0001, time + pulseDuration * 0.98);
        if (profile.pulses > 1) carrier.frequency.setValueAtTime(profile.pitch * (1 + pulse * 0.12), time);
      }
      carrier.onended = voice.stop;
      carrier.start(now); wobble.start(now);
      carrier.stop(voice.end); wobble.stop(voice.end);
      this.lastPlayedAt = now;
      return true;
    } catch (error) { voice.stop(); throw error; }
  }

  stop() {
    for (const voice of this.voices) voice.stop();
    this.lastPlayedAt = -Infinity;
  }

  dispose() {
    this.disposed = true;
    this.stop();
    this.master?.disconnect();
    if (this.context) void this.context.close().catch(() => {});
  }
}
