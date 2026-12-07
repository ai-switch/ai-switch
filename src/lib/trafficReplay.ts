//! Helpers for bounded, read-only traffic replay. Replaying never sends an
//! upstream request and never mutates account balances.

import { toOtReplayEvent } from "./trafficReplayAdapter";
import type { TrafficCatalog } from "./trafficState";
import type { ActiveProxyAttempt, RecordedCharge } from "./api/types";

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
    if (isCancelled()) return { status: "cancelled", events: [] };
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

export function getRecordedCharge(event: TrafficReplayEvent): RecordedCharge | null {
  return toOtReplayEvent(event).charge;
}

export function buildTrafficReplayCatalog(events: TrafficReplayEvent[]): TrafficCatalog {
  const accounts = new Map<string, TrafficCatalog["accounts"][number]>();
  for (const event of events) {
    const row = toOtReplayEvent(event);
    if (!accounts.has(row.account_id)) accounts.set(row.account_id, {
      id: row.account_id, platform: "unknown", display_name: row.account_name,
      route_priority: 0, kind: "historical", status: "history", max_concurrency: 0, active_request_count: 0,
    });
  }
  return {
    clients: events.length ? [{client_key:"unknown",display_name:"Unknown client",platforms:[],file_status:"history"}] : [],
    accounts: [...accounts.values()],
  };
}

export function toReplayAttempt(event: TrafficReplayEvent): ActiveProxyAttempt {
  const row = toOtReplayEvent(event);
  return {
    request_id: row.id, attempt_id: `replay:${row.id}`,
    platform: row.platform ?? "unknown", client_key: row.client_key ?? "unknown",
    credential_id: row.account_id, credential_name: row.account_name,
    requested_model: row.requested_model, upstream_model: row.upstream_model,
    started_at: row.created_at,
  };
}
