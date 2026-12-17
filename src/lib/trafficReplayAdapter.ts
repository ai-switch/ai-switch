import type { RecordedCharge, TrafficReplayEvent } from "./api/types";

export type ReplayDisplayEvent = {
  id: string;
  created_at: string;
  account_id: string;
  account_name: string;
  platform: string;
  client_key: string | null;
  success: number | null;
  attempt: number | null;
  duration_ms: number | null;
  requested_model: string | null;
  upstream_model: string | null;
  charge: RecordedCharge | null;
};

/** Map only fields recorded on the historical request; never consult today's catalog. */
export function toOtReplayEvent(event: TrafficReplayEvent): ReplayDisplayEvent {
  const currency = event.price_currency?.trim().toLowerCase();
  const amount = currency === "usd" ? event.price_usd_micros
    : currency === "cny" ? event.price_cny_micros : null;
  const charge: RecordedCharge | null = event.price_source === "upstream"
    && (currency === "usd" || currency === "cny")
    && Number.isSafeInteger(amount) && amount !== null && amount > 0
    ? { amount_micros: amount, currency } : null;
  const accountId = event.account_id?.trim() || "history:" + event.id;
  return {
    id: event.id,
    created_at: event.created_at,
    account_id: accountId,
    account_name: event.account_name?.trim() || event.account_id?.trim() || "Unknown account",
    platform: event.platform?.trim() || "unknown",
    client_key: event.client_key?.trim() || null,
    success: event.success,
    attempt: event.attempt,
    duration_ms: event.duration_ms,
    requested_model: event.requested_model?.trim() || null,
    upstream_model: event.upstream_model?.trim() || null,
    charge,
  };
}
