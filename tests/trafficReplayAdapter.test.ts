import { describe, expect, it } from "vitest";
import { toOtReplayEvent } from "../src/lib/trafficReplayAdapter";
import { buildTrafficReplayCatalog, getRecordedCharge, toReplayAttempt } from "../src/lib/trafficReplay";
import type { TrafficReplayEvent } from "../src/lib/api/types";
const event = (changes: Partial<TrafficReplayEvent> = {}): TrafficReplayEvent => ({
  id: "e1",
  created_at: "2026-12-01T00:00:00Z",
  platform: "codex",
  client_key: "zcode",
  account_id: "cred1",
  account_name: "Account 1",
  success: null,
  attempt: null,
  duration_ms: null,
  requested_model: null,
  upstream_model: "model",
  price_usd_micros: 1234,
  price_cny_micros: null,
  price_currency: "usd",
  price_source: "upstream",
  ...changes,
});
describe("usage replay adapter", () => {
  it("preserves recorded identity, time and currency without inventing missing request facts", () => {
    expect(toOtReplayEvent(event())).toMatchObject({id:"e1",created_at:"2026-12-01T00:00:00Z",account_id:"cred1",upstream_model:"model",client_key:"zcode",platform:"codex",success:null,duration_ms:null,requested_model:null,charge:{amount_micros:1234,currency:"usd"}});
  });
  it("keeps unassigned historical requests as distinct events", () => {
    const events = [event({account_id:null, client_key:null}),event({id:"e2",account_id:"", client_key:null})];
    const catalog = buildTrafficReplayCatalog(events);
    expect(catalog.accounts.map((row) => row.id)).toEqual(["history:e1", "history:e2"]);
    expect(catalog.clients[0].client_key).toBe("unknown");
    expect(toReplayAttempt(events[0]).credential_id).toBe("history:e1");
  });
  it("maps recorded request metadata into replay graph and detail values", () => {
    const recorded = {
      ...event(), created_at:"2026-12-01T00:00:00Z", platform:"claude", client_key:"claude_code",
      account_name:"Archived account", success:1, attempt:2, duration_ms:1500,
      requested_model:"requested-model", upstream_model:"upstream-model",
      price_usd_micros:null, price_cny_micros:2500, price_currency:"cny",
    } as unknown as TrafficReplayEvent;
    expect(toOtReplayEvent(recorded)).toMatchObject({
      created_at:"2026-12-01T00:00:00Z", account_id:"cred1", account_name:"Archived account",
      platform:"claude", client_key:"claude_code", success:1, attempt:2, duration_ms:1500,
      requested_model:"requested-model", upstream_model:"upstream-model",
      charge:{amount_micros:2500,currency:"cny"},
    });
    expect(buildTrafficReplayCatalog([recorded]).clients[0]).toMatchObject({client_key:"claude_code",platforms:["claude"]});
    expect(toReplayAttempt(recorded)).toMatchObject({platform:"claude",client_key:"claude_code",requested_model:"requested-model",upstream_model:"upstream-model",started_at:"2026-12-01T00:00:00Z"});
  });
  it.each([null,undefined,"", "eur"])("does not infer an unknown currency %s", (currency) => {
    expect(getRecordedCharge(event({price_currency: currency}))).toBeNull();
  });
  it.each([0,-1,1.5,Number.MAX_SAFE_INTEGER+1,NaN])("rejects invalid charge %s", (amount_micros) => {
    expect(getRecordedCharge(event({price_usd_micros: amount_micros}))).toBeNull();
  });
  it("keeps estimated prices unknown, accepts an explicit CNY price", () => {
    expect(getRecordedCharge(event({price_source:"estimated"}))).toBeNull();
    expect(getRecordedCharge(event({price_currency:"cny", price_usd_micros:null, price_cny_micros:1234}))).toEqual({amount_micros:1234,currency:"cny"});
  });
});
