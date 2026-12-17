import { describe, expect, it, vi } from "vitest";
import {
  buildTrafficReplaySchedule,
  getRecordedCharge,
  loadTrafficReplayEvents,
  toReplayAttempt,
} from "../src/lib/trafficReplay";
import type { TrafficReplayEvent, TrafficReplayPage } from "../src/lib/api/types";

const event = (id: string, createdAt: string, priceSource = "upstream"): TrafficReplayEvent => ({
  id,
  created_at: createdAt,
  platform: "codex",
  client_key: "zcode",
  account_id: "cred-1",
  account_name: "Account 1",
  success: null,
  attempt: null,
  duration_ms: null,
  requested_model: null,
  upstream_model: "m",
  price_usd_micros: 1000,
  price_cny_micros: null,
  price_currency: "usd",
  price_source: priceSource,
});

describe("traffic replay helpers", () => {
  it("pages with a stable cursor and stops on cancellation", async () => {
    const pages: TrafficReplayPage[] = [
      { events: [event("a", "2026-01-01T00:00:00Z")], next_cursor: { created_at: "2026-01-01T00:00:00Z", id: "a" }, has_more: true },
      { events: [event("b", "2026-01-01T00:00:00Z")], next_cursor: null, has_more: false },
    ];
    const loader = vi.fn(async () => pages.shift()!);
    const result = await loadTrafficReplayEvents(loader, "2025-12-01T00:00:00Z", "2026-02-01T00:00:00Z");
    expect(result.status).toBe("complete");
    expect(result.events.map((item) => item.id)).toEqual(["a", "b"]);
    expect(loader).toHaveBeenCalledTimes(2);

    const cancelled = await loadTrafficReplayEvents(
      vi.fn(async () => pages[0]),
      "2025-12-01T00:00:00Z",
      "2026-02-01T00:00:00Z",
      undefined,
      () => true,
    );
    expect(cancelled.status).toBe("cancelled");
  });

  it("rejects a repeated cursor rather than looping forever", async () => {
    const cursor = { created_at: "2026-01-01T00:00:00Z", id: "a" };
    const loader = vi.fn(async () => ({ events: [event("a", cursor.created_at)], next_cursor: cursor, has_more: true }));
    await expect(loadTrafficReplayEvents(loader, "s", "u")).rejects.toThrow("repeated pagination cursor");
  });

  it("orders equal timestamps by id and caps replay delay", () => {
    const schedule = buildTrafficReplaySchedule(
      [event("b", "2026-01-01T00:00:00Z"), event("a", "2026-01-01T00:00:00Z")],
      1,
    );
    expect(schedule.map((item) => item.event.id)).toEqual(["a", "b"]);
    expect(schedule.every((item) => item.delay_ms <= 3000)).toBe(true);
  });

  it("keeps unknown charges unknown and builds attempt metadata", () => {
    expect(getRecordedCharge(event("a", "t", "estimated"))).toBeNull();
    expect(getRecordedCharge(event("a", "t"))).toEqual({ amount_micros: 1000, currency: "usd" });
    const attempt = toReplayAttempt(event("a", "t"));
    expect(attempt.attempt_id).toBe("replay:a");
    expect(attempt.requested_model).toBeNull();
    expect(attempt.upstream_model).toBe("m");
  });
  it("discards even a final page that arrives after cancellation", async () => {
    let cancelled = false;
    const loader = vi.fn(async () => { cancelled = true; return { events: [event("a", "2026-01-01T00:00:00Z")],next_cursor:null,has_more:false }; });
    expect(await loadTrafficReplayEvents(loader,"s","u",undefined,() => cancelled)).toEqual({status:"cancelled",events:[]});
  });
  it.each([0.5,1,2,4] as const)("scales gaps at %s speed without exceeding the maximum", (speed) => {
    const schedule = buildTrafficReplaySchedule([event("b","2026-01-01T00:00:01Z"),event("a","2026-01-01T00:00:00Z"),event("c","2026-01-01T01:00:00Z")],speed);
    expect(schedule.map(item => item.event.id)).toEqual(["a","b","c"]);
    expect(schedule.map(item => item.delay_ms)).toEqual([0,1000/speed,3000]);
  });

});
