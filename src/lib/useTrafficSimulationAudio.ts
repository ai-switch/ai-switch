import { useEffect, useRef, useState } from "react";
import type { TrafficSimulationState } from "./trafficSimulation";
import { DEFAULT_SIMULATION_SOUND, simulationSoundProfile, TrafficSimulationAudio, type SimulationSoundSettings, type SimulationSoundStyle } from "./trafficSimulationAudio";

const isHidden = () => document.visibilityState === "hidden";

/** Observes committed arrivals: never performs audio work inside state reducers. */
export function useTrafficSimulationAudio(session: TrafficSimulationState | null) {
  const [settings, setSettings] = useState<SimulationSoundSettings>({ ...DEFAULT_SIMULATION_SOUND });
  const [unavailable, setUnavailable] = useState(false);
  const config = useRef(settings);
  const controller = useRef<TrafficSimulationAudio | null>(null);
  const generation = useRef(0);
  const observed = useRef<{ run: TrafficSimulationState["settings"] | null; ids: Set<string> }>({ run: null, ids: new Set() });
  const stop = () => { generation.current++; controller.current?.stop(); };

  useEffect(() => {
    const audio = new TrafficSimulationAudio();
    controller.current = audio;
    const onVisibility = () => { if (isHidden()) stop(); };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      generation.current++;
      document.removeEventListener("visibilitychange", onVisibility);
      audio.dispose();
      controller.current = null;
    };
  }, []);

  useEffect(() => {
    const ids = new Set(session?.charges.map((charge) => charge.attempt_id));
    const previous = observed.current;
    observed.current = { run: session?.settings ?? null, ids };
    if (previous.run !== (session?.settings ?? null)) {
      // Explicit start/reset already invalidate pending previews. Do not invalidate
      // their gesture-bound unlock while the new run is being committed.
      if (session) controller.current?.stop(); else stop();
      return;
    }
    if (!session || !config.current.enabled || unavailable || isHidden()) return;
    try {
      for (const charge of session.charges) {
        if (previous.ids.has(charge.attempt_id)) continue;
        const { requestAmountMin, requestAmountMax } = session.settings;
        const profile = simulationSoundProfile(config.current.style, charge.charge.amount_micros / 1_000_000, requestAmountMin, requestAmountMax);
        controller.current?.play(config.current.style, profile.intensity);
      }
    } catch { stop(); setUnavailable(true); }
  }, [session, settings.enabled, unavailable]);

  const update = (changes: Partial<SimulationSoundSettings>) => {
    config.current = { ...config.current, ...changes };
    setSettings(config.current);
  };
  const unlock = async () => {
    const token = generation.current;
    const ready = await controller.current?.unlock();
    if (token !== generation.current) return false;
    setUnavailable(!ready);
    return Boolean(ready);
  };
  return {
    settings, unavailable,
    changeEnabled: (enabled: boolean) => {
      stop(); update({ enabled });
      if (enabled) void unlock();
      else setUnavailable(false);
    },
    changeStyle: (style: SimulationSoundStyle) => { stop(); update({ style }); },
    changeVolume: (volume: number) => {
      const value = Number.isFinite(volume) ? Math.max(0, Math.min(1, volume)) : 0;
      if (value === 0) stop();
      update({ volume: value }); controller.current?.setVolume(value);
    },
    preview: async () => {
      if (!config.current.enabled || !config.current.volume || isHidden()) return;
      stop();
      const token = generation.current;
      if (await unlock() && token === generation.current && config.current.enabled && !isHidden()) {
        try { controller.current?.play(config.current.style, 0.65); }
        catch { stop(); setUnavailable(true); }
      }
    },
    prepare: async () => { stop(); if (config.current.enabled) await unlock(); },
    stop,
  };
}
