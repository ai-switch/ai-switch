//! Helpers for bounded, read-only traffic replay. Replaying never sends an
//! upstream request and never mutates account balances.

import type {
  TrafficReplayCursor,
  TrafficReplayEvent,
  TrafficReplayPage,
} from "./api/types";

export type TrafficReplayPageLoader = (input: {
  since: string;
  until: string;
  cursor: TrafficReplayCursor | null;
  limit: number;
}) => Promise<TrafficReplayPage>;

export type TrafficReplaySpeed = 0.5 | 1 | 2 | 4;

export async function loadTrafficReplayEvents(
  fetchPage: TrafficReplayPageLoader,
  since: string,
  until: string,
  onProgress?: (loaded: number) => void,
  isCancelled: () => boolean = () => false,
): Promise<{ status: "complete" | "cancelled"; events: TrafficReplayEvent[] }> {
  const events: TrafficReplayEvent[] = [];
  let cursor: TrafficReplayCursor | null = null;
  const seen = new Set<string>();
  do {
    if (isCancelled()) return { status: "cancelled", events: [] };
    const page = await fetchPage({ since, until, cursor, limit: 100 });
    events.push(...page.events);
    onProgress?.(events.length);
    cursor = page.next_cursor;
    if (cursor) {
      const key = `${cursor.occurred_at}\u0000${cursor.id}`;
      if (seen.has(key)) throw new Error("Traffic replay returned a repeated pagination cursor");
      seen.add(key);
    }
  } while (cursor);
  return { status: "complete", events };
}

export function buildTrafficReplaySchedule(
  events: TrafficReplayEvent[],
  speed: TrafficReplaySpeed,
): Array<{ event: TrafficReplayEvent; delay_ms: number }> {
  const ordered = [...events].sort((left, right) => {
    const delta = Date.parse(left.occurred_at) - Date.parse(right.occurred_at);
    if (Number.isFinite(delta) && delta !== 0) return delta;
    return left.occurred_at.localeCompare(right.occurred_at) || left.id.localeCompare(right.id);
  });
  return ordered.map((event, index) => {
    if (index === 0) return { event, delay_ms: 0 };
    const elapsed = Date.parse(event.occurred_at) - Date.parse(ordered[index - 1].occurred_at);
    const delay = Number.isFinite(elapsed) && elapsed > 0 ? elapsed / speed : 0;
    return { event, delay_ms: Math.min(3000, delay) };
  });
}

export function getRecordedCharge(event: TrafficReplayEvent): number | null {
  if (event.price_source !== "upstream") return null;
  if (!Number.isSafeInteger(event.amount_micros) || event.amount_micros <= 0) return null;
  return event.amount_micros;
}

export function toReplayAttempt(event: TrafficReplayEvent) {
  return {
    request_id: event.id,
    attempt_id: `replay:${event.id}`,
    credential_id: event.credential_id || `history:${event.id}`,
    credential_name: event.credential_id || "Unknown account",
    requested_model: event.model,
    upstream_model: event.model,
    started_at: event.occurred_at,
  };
}
