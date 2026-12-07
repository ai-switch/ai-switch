import { releaseSubscription } from "./transport/releaseSubscription";
import { useEffect, useState } from "react";
import { getRouteProxyActiveAttempts } from "./api/client";
import type { ActiveProxyAttemptEvent, ActiveProxyAttemptSnapshot } from "./api/types";
import { getTransport, type Unsubscribe } from "./transport";
import { applyTrafficEvent, applyTrafficSnapshot } from "./trafficState";

export function useTrafficActivity(enabled = true) {
  const [snapshot, setSnapshot] = useState<ActiveProxyAttemptSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [recentFinishes, setRecentFinishes] = useState<Array<{ event: ActiveProxyAttemptEvent; receivedAt: number }>>([]);
  const [refreshToken, setRefreshToken] = useState(0);

  useEffect(() => {
    setRecentFinishes([]);
    if (!enabled) return;
    let disposed = false;
    let unsubscribe: Unsubscribe | undefined;
    let current: ActiveProxyAttemptSnapshot | null = null;
    let pending = false;
    type BufferedEvent = { event: ActiveProxyAttemptEvent; receivedAt: number; visible: boolean };
    let buffered: BufferedEvent[] = [];
    const retiredEpochs = new Set<string>();
    const rememberFinish = ({ event, receivedAt, visible }: BufferedEvent) => {
      if (event.action !== "finished" || !visible || document.visibilityState === "hidden") return;
      setRecentFinishes((rows) => [...rows.filter((row) => row.event.epoch === event.epoch
        && row.event.sequence !== event.sequence), { event, receivedAt }].slice(-32));
    };

    const publish = (next: ActiveProxyAttemptSnapshot) => {
      if (disposed) return;
      if (current && current.epoch !== next.epoch) {
        retiredEpochs.add(current.epoch);
        setRecentFinishes((rows) => rows.filter((row) => row.event.epoch === next.epoch));
      }
      current = next;
      setSnapshot(next);
    };

    const refresh = async () => {
      if (disposed || pending) return;
      pending = true;
      try {
        const incoming = await getRouteProxyActiveAttempts();
        if (disposed) return;
        if (retiredEpochs.has(incoming.epoch)) return;
        // Events may describe a short-lived intermediate runtime. The
        // authoritative snapshot is not pinned to an epoch mentioned by events.
        let next = applyTrafficSnapshot(current, incoming);
        const events = buffered;
        buffered = [];
        for (const row of events.filter((row) => row.event.epoch === next.epoch).sort((a, b) => a.event.sequence - b.event.sequence)) {
          const { event } = row;
          const result = applyTrafficEvent(next, event);
          if (result.needsSnapshot) {
            buffered.push(row);
          } else if (result.state) {
            next = result.state;
            if (result.accepted) rememberFinish(row);
          }
        }
        publish(next);
        setError(null);
      } catch (reason) {
        if (!disposed) setError(reason instanceof Error ? reason.message : String(reason));
      } finally {
        // A stale host snapshot must not trigger a tight retry loop. Unresolved
        // events stay buffered until the next visibility/three-second check.
        pending = false;
      }
    };

    const onEvent = (event: ActiveProxyAttemptEvent) => {
      if (disposed || retiredEpochs.has(event.epoch)) return;
      const row = { event, receivedAt: Date.now(), visible: document.visibilityState !== "hidden" };
      if (!current || pending) {
        buffered.push(row);
        // The native event queue is bounded too. A snapshot repairs any discarded
        // prefix without letting a hidden view accumulate an unbounded replay.
        if (buffered.length > 2048) buffered = buffered.slice(-2048);
        return;
      }
      const result = applyTrafficEvent(current, event);
      if (result.needsSnapshot) {
        buffered.push(row);
        void refresh();
      } else if (result.state) {
        publish(result.state);
        if (result.accepted) rememberFinish(row);
      }
    };

    void getTransport().subscribe<ActiveProxyAttemptEvent>("route-proxy-active-attempt", onEvent)
      .then((release) => {
        if (disposed) {
          releaseSubscription(release);
          return;
        }
        unsubscribe = release;
        void refresh();
      })
      .catch((reason) => {
        if (!disposed) setError(reason instanceof Error ? reason.message : String(reason));
      });

    const interval = window.setInterval(() => {
      if (unsubscribe && document.visibilityState !== "hidden") void refresh();
    }, 3000);
    const onVisible = () => {
      if (unsubscribe && document.visibilityState !== "hidden") void refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      disposed = true;
      window.clearInterval(interval);
      document.removeEventListener("visibilitychange", onVisible);
      if (unsubscribe) releaseSubscription(unsubscribe);
    };
  }, [refreshToken, enabled]);

  return { snapshot, error, recentFinishes, refresh: () => setRefreshToken((current) => current + 1) };
}
