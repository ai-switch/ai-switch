import type { RecordedCharge, TrafficReplayEvent } from "./api/types";

export type ReplayDisplayEvent = {
  id: string; created_at: string; account_id: string; account_name: string;
  platform: null; client_key: null; success: null; duration_ms: null;
  requested_model: null; upstream_model: string | null; charge: RecordedCharge | null;
};

/** Usage rows are not proxy request logs. Never fill missing facts from today's catalog. */
export function toOtReplayEvent(event: TrafficReplayEvent): ReplayDisplayEvent {
  const currency = event.currency?.trim().toLowerCase();
  const charge: RecordedCharge | null = event.price_source === "upstream" && (currency === "usd" || currency === "cny")
    && Number.isSafeInteger(event.amount_micros) && event.amount_micros > 0
    ? { amount_micros: event.amount_micros, currency } : null;
  const account = event.credential_id?.trim() || "history:unknown-account";
  return {
    id: event.id, created_at: event.occurred_at,
    account_id: account, account_name: event.credential_id?.trim() || "Unknown account",
    platform: null, client_key: null, success: null, duration_ms: null,
    requested_model: null, upstream_model: event.model?.trim() || null, charge,
  };
}
