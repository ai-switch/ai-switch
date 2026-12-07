import { describe, expect, it } from "vitest";
import { toOtReplayEvent } from "../src/lib/trafficReplayAdapter";
import { buildTrafficReplayCatalog, getRecordedCharge, toReplayAttempt } from "../src/lib/trafficReplay";
import type { TrafficReplayEvent } from "../src/lib/api/types";
const event = (changes: Partial<TrafficReplayEvent> = {}): TrafficReplayEvent => ({id:"e1",occurred_at:"2026-12-01T00:00:00Z",credential_id:"cred1",model:"model",amount_micros:1234,price_source:"upstream",currency:"usd",...changes});
describe("usage replay adapter", () => {
  it("preserves recorded identity, time and currency without inventing missing request facts", () => {
    expect(toOtReplayEvent(event())).toMatchObject({id:"e1",created_at:"2026-12-01T00:00:00Z",account_id:"cred1",upstream_model:"model",client_key:null,platform:null,success:null,duration_ms:null,requested_model:null,charge:{amount_micros:1234,currency:"usd"}});
  });
  it("uses one stable historical node for missing credentials", () => {
    const events = [event({credential_id:null}),event({id:"e2",credential_id:""})];
    const catalog = buildTrafficReplayCatalog(events);
    expect(catalog.accounts).toHaveLength(1);
    expect(catalog.clients).toHaveLength(1);
    expect(catalog.accounts[0].id).toBe(toReplayAttempt(events[1]).credential_id);
    expect(toReplayAttempt(events[0]).platform).toBe("unknown");
  });
  it.each([null,undefined,"", "eur"])("does not infer an unknown currency %s", (currency) => {
    expect(getRecordedCharge(event({currency}))).toBeNull();
  });
  it.each([0,-1,1.5,Number.MAX_SAFE_INTEGER+1,NaN])("rejects invalid charge %s", (amount_micros) => {
    expect(getRecordedCharge(event({amount_micros}))).toBeNull();
  });
  it("keeps estimated prices unknown, accepts an explicit CNY price", () => {
    expect(getRecordedCharge(event({price_source:"estimated"}))).toBeNull();
    expect(getRecordedCharge(event({currency:"cny"}))).toEqual({amount_micros:1234,currency:"cny"});
  });
});
