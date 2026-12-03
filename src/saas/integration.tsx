import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { adminCall } from "./api";

type SaasFeatureState = {
  enabled: boolean;
  refresh: () => Promise<void>;
};

const SaasFeatureContext = createContext<SaasFeatureState | null>(null);

async function getSaasEnabled(): Promise<boolean> {
  const config = await adminCall<{ enabled: boolean }>("config.get");
  return config.enabled === true;
}

/** Shared SaaS availability state for the application shell and feature extensions. */
export function SaasFeatureProvider({ children }: { children: ReactNode }) {
  const [enabled, setEnabled] = useState(false);
  const generation = useRef(0);

  const refresh = useCallback(async () => {
    const current = ++generation.current;
    try {
      const nextEnabled = await getSaasEnabled();
      if (generation.current === current) setEnabled(nextEnabled);
    } catch {
      if (generation.current === current) setEnabled(false);
    }
  }, []);

  useEffect(() => () => {
    generation.current += 1;
  }, []);

  return (
    <SaasFeatureContext.Provider value={{ enabled, refresh }}>
      {children}
    </SaasFeatureContext.Provider>
  );
}

export function useSaasFeature(): SaasFeatureState {
  const value = useContext(SaasFeatureContext);
  if (!value) throw new Error("useSaasFeature must be used within SaasFeatureProvider");
  return value;
}
