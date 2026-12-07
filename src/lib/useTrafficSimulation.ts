import { useEffect, useMemo, useRef, useState } from "react";
import type { TrafficCatalog } from "./trafficState";
import {
  advanceTrafficSimulation, buildTrafficSimulationCatalog, createTrafficSimulation,
  DEFAULT_TRAFFIC_SIMULATION_SETTINGS, isTrafficSimulationSettingsValid, trafficSimulationDisplay,
  type TrafficSimulationSettings, type TrafficSimulationState,
} from "./trafficSimulation";

import { useTrafficSimulationAudio } from "./useTrafficSimulationAudio";

export type TrafficSimulationDraft = Record<keyof TrafficSimulationSettings, string>;

/** All state is page-local. No account, usage, history or gateway writes. */
export function useTrafficSimulation(catalog: TrafficCatalog | undefined, demoAccountName: (number: number) => string) {
  const availableCatalog = useMemo(() => buildTrafficSimulationCatalog(catalog, demoAccountName), [catalog, demoAccountName]);
  const [draft, setDraft] = useState<TrafficSimulationDraft>(() => Object.fromEntries(
    Object.entries(DEFAULT_TRAFFIC_SIMULATION_SETTINGS).map(([key, value]) => [key, String(value)]),
  ) as TrafficSimulationDraft);
  const settings: TrafficSimulationSettings = {
    initialBalance: draft.initialBalance.trim() ? Number(draft.initialBalance) : NaN,
    requestAmountMin: draft.requestAmountMin.trim() ? Number(draft.requestAmountMin) : NaN,
    requestAmountMax: draft.requestAmountMax.trim() ? Number(draft.requestAmountMax) : NaN,
    requestsPerSecond: draft.requestsPerSecond.trim() ? Number(draft.requestsPerSecond) : NaN,
  };
  const [selectedIds, setSelectedIds] = useState<string[] | null>(null);
  const [session, setSession] = useState<TrafficSimulationState | null>(null);
  const sound = useTrafficSimulationAudio(session);
  const choices = session?.catalog ?? availableCatalog;
  const accountIds = session?.accountIds ?? choices.accounts.filter((a) => selectedIds === null || selectedIds.includes(a.id)).map((a) => a.id);
  const valid = isTrafficSimulationSettingsValid(settings) && accountIds.length > 0;
  const running = session !== null;
  const depleted = Boolean(session && Object.values(session.balances).every((balance) => balance === 0));
  const settled = depleted && session?.pending.length === 0 && session?.charges.length === 0;
  const [visible, setVisible] = useState(() => document.visibilityState !== "hidden");
  useEffect(() => {
    const change = () => setVisible(document.visibilityState !== "hidden");
    document.addEventListener("visibilitychange", change);
    return () => document.removeEventListener("visibilitychange", change);
  }, []);
  const rateRef = useRef(settings.requestsPerSecond);
  rateRef.current = settings.requestsPerSecond;

  useEffect(() => {
    if (!running || settled || !visible) return;
    const interval = window.setInterval(() => {
      if (document.visibilityState === "hidden") return;
      setSession((current) => {
        if (!current) return null;
        const rate = rateRef.current;
        return advanceTrafficSimulation(current, 50, Number.isFinite(rate) && rate >= 0.5 && rate <= 20 ? rate : current.rate);
      });
    }, 50);
    return () => window.clearInterval(interval);
  }, [running, settled, visible]);

  const display = useMemo(() => session ? trafficSimulationDisplay(session) : null, [session]);
  return {
    session, display, choices, draft, accountIds, valid, running, depleted, sound,
    setSelectedIds,
    changeDraft: (field: keyof TrafficSimulationDraft, value: string) => setDraft((current) => ({ ...current, [field]: value })),
    start: () => { if (valid) { void sound.prepare(); setSession(createTrafficSimulation(availableCatalog, accountIds, settings)); } },
    stop: () => { sound.stop(); setSession(null); },
    reset: () => { void sound.prepare(); setSession((current) => current ? createTrafficSimulation(current.catalog, current.accountIds, {
      ...current.settings, requestsPerSecond: Number.isFinite(rateRef.current) && rateRef.current >= 0.5 && rateRef.current <= 20
        ? rateRef.current : current.rate,
    }) : null); },
  };
}
