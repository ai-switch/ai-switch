import { describe, expect, it } from "vitest";
import { advanceTrafficSimulation, buildTrafficSimulationCatalog, createTrafficSimulation, isTrafficSimulationSettingsValid, trafficSimulationDisplay } from "../../src/lib/trafficSimulation";
import type { TrafficCatalog } from "../../src/lib/trafficState";

const settings = { initialBalance: 999, requestAmountMin: 99, requestAmountMax: 99, requestsPerSecond: 3 };
const catalog: TrafficCatalog = {
  clients: [{ client_key: "zcode", display_name: "ZCode", platforms: ["codex"], file_status: "managed" }],
  accounts: [0, 1, 2].map((n) => ({ id: `a${n}`, display_name: `Account ${n}`, platform: "codex", route_priority: n,
    kind: "api", status: "ok", max_concurrency: 4, active_request_count: 0,
    balance: { remaining: 42, unit: "CNY", unlimited: false } })),
};

describe("local traffic simulation", () => {
  it("routes only to selected known accounts and keeps source balances untouched", () => {
    const run = createTrafficSimulation(catalog, ["a1", "missing", "a1"], settings)!;
    expect(run.pending.map((r) => r.credential_id)).toEqual(["a1"]);
    expect(trafficSimulationDisplay(run).catalog.accounts.find((a) => a.id === "a1")?.balance)
      .toEqual({ remaining: 999, unit: "USD", unlimited: false });
    const next = advanceTrafficSimulation(run, 650);
    expect(next.balances.a1).toBe(900_000_000);
    expect(run.balances.a1).toBe(999_000_000);
    expect(catalog.accounts[1].balance?.remaining).toBe(42);
    expect(Object.keys(next.balances)).toEqual(["a1"]);
  });

  it("settles the exact request amount on arrival, not at dispatch", () => {
    const run = createTrafficSimulation(catalog, ["a0"], { ...settings, requestsPerSecond: 0.5 })!;
    expect(run.pending[0].charge).toEqual({ amount_micros: 99_000_000, currency: "usd" });
    const flying = advanceTrafficSimulation(run, 649);
    expect(flying.balances.a0).toBe(999_000_000);
    expect(flying.charges).toHaveLength(0);
    const arrived = advanceTrafficSimulation(flying, 1);
    expect(arrived.balances.a0).toBe(900_000_000);
    expect(arrived.charges[0].charge.amount_micros).toBe(99_000_000);
    expect(arrived.pending).toHaveLength(0);
  });

  it("reserves concurrent charges, clips the last request and stops exactly at zero", () => {
    const run = createTrafficSimulation(catalog, ["a0"], { initialBalance: 1, requestAmountMin: 0.3, requestAmountMax: 0.3, requestsPerSecond: 20 })!;
    const reserved = advanceTrafficSimulation(run, 600);
    expect(reserved.pending.map((r) => r.charge.amount_micros)).toEqual([300_000, 300_000, 300_000, 100_000]);
    expect(reserved.balances.a0).toBe(1_000_000);
    const done = advanceTrafficSimulation(reserved, 5000);
    expect(done.balances.a0).toBe(0);
    expect(done.sequence).toBe(4);
    expect(done.pending).toHaveLength(0);
    expect(done.charges).toHaveLength(0);
  });

  it("drains 999 quickly without floating point residue and charges only available cents", () => {
    const unlimited = { ...catalog, accounts: catalog.accounts.map((a) => ({ ...a, max_concurrency: 0 })) };
    const run = createTrafficSimulation(unlimited, ["a0"], { ...settings, requestsPerSecond: 10 })!;
    const done = advanceTrafficSimulation(run, 2000);
    expect(done.balances.a0).toBe(0);
    expect(done.sequence).toBe(11);
    expect(done.charges.map((r) => r.charge.amount_micros)).toEqual([...Array(10).fill(99_000_000), 9_000_000]);
  });

  it("honors account concurrency and advances fairly through participants", () => {
    const capped = { ...catalog, accounts: catalog.accounts.map((a) => ({ ...a, max_concurrency: 1 })) };
    const run = createTrafficSimulation(capped, ["a0", "a2"], { ...settings, requestsPerSecond: 20 })!;
    const flying = advanceTrafficSimulation(run, 600);
    expect(flying.pending.map((r) => r.credential_id)).toEqual(["a0", "a2"]);
    const next = advanceTrafficSimulation(flying, 100);
    expect(next.pending.map((r) => r.credential_id)).toEqual(["a0", "a2"]);
    expect(next.balances).toEqual({ a0: 900_000_000, a2: 900_000_000 });
  });

  it("applies a new global rate without resetting balances or existing requests", () => {
    const run = createTrafficSimulation(catalog, ["a0", "a1", "a2"], { ...settings, requestsPerSecond: 1 })!;
    const slow = advanceTrafficSimulation(run, 1000);
    expect(slow.sequence).toBe(2);
    const fast = advanceTrafficSimulation(slow, 1000, 10);
    expect(fast.sequence).toBe(12);
    expect(fast.balances.a0).toBeLessThan(slow.balances.a0);
    expect(fast.elapsedMs).toBe(2000);
  });

  it("rejects missing participants and invalid or non-cent monetary settings", () => {
    expect(createTrafficSimulation(catalog, [], settings)).toBeNull();
    expect(createTrafficSimulation(catalog, ["missing"], settings)).toBeNull();
    for (const patch of [{ initialBalance: NaN }, { initialBalance: 0 }, { requestAmountMin: -1 },
      { requestAmountMax: 0.001 }, { initialBalance: Infinity }, { requestsPerSecond: 0 }, { requestsPerSecond: 21 }]) {
      expect(isTrafficSimulationSettingsValid({ ...settings, ...patch })).toBe(false);
      expect(createTrafficSimulation(catalog, ["a0"], { ...settings, ...patch })).toBeNull();
    }
  });

  it("samples different whole-cent amounts inside the inclusive configured range", () => {
    const run = createTrafficSimulation(catalog, ["a0", "a1", "a2"], {
      initialBalance: 999, requestAmountMin: 10, requestAmountMax: 20, requestsPerSecond: 20,
    }, 1)!;
    const next = advanceTrafficSimulation(run, 2000);
    const amounts = [...next.charges, ...next.pending].map((r) => r.charge.amount_micros);
    expect(amounts.length).toBeGreaterThan(10);
    expect(new Set(amounts).size).toBeGreaterThan(2);
    for (const amount of amounts) {
      expect(amount).toBeGreaterThanOrEqual(10_000_000);
      expect(amount).toBeLessThanOrEqual(20_000_000);
      expect(amount % 10_000).toBe(0);
    }
    expect(run.pending[0].charge.amount_micros).toBe(10_000_000);
  });

  it("includes both range endpoints at cent precision", () => {
    const range = { initialBalance: 999, requestAmountMin: 0.01, requestAmountMax: 0.02, requestsPerSecond: 1 };
    expect(createTrafficSimulation(catalog, ["a0"], range, 1)!.pending[0].charge.amount_micros).toBe(10_000);
    expect(createTrafficSimulation(catalog, ["a0"], range, 123456789)!.pending[0].charge.amount_micros).toBe(20_000);
  });

  it("keeps sampled in-flight amounts stable and produces deterministic state updates", () => {
    const run = createTrafficSimulation(catalog, ["a0"], {
      initialBalance: 999, requestAmountMin: 10, requestAmountMax: 20, requestsPerSecond: 0.5,
    }, 12345)!;
    const originalAmount = run.pending[0].charge.amount_micros;
    const first = advanceTrafficSimulation(run, 650);
    expect(first).toEqual(advanceTrafficSimulation(run, 650));
    expect(first.charges[0].charge.amount_micros).toBe(originalAmount);
    expect(first.balances.a0).toBe(999_000_000 - originalAmount);
  });

  it("clips a random request to the remaining balance even below the range minimum", () => {
    const run = createTrafficSimulation(catalog, ["a0"], {
      initialBalance: 0.05, requestAmountMin: 10, requestAmountMax: 20, requestsPerSecond: 20,
    }, 1)!;
    expect(run.pending[0].charge.amount_micros).toBe(50_000);
    const done = advanceTrafficSimulation(run, 3000);
    expect(done.balances.a0).toBe(0);
    expect(done.sequence).toBe(1);
  });

  it("rejects reversed, empty, non-finite and sub-cent range endpoints", () => {
    for (const patch of [{ requestAmountMin: 100 }, { requestAmountMax: 0 }, { requestAmountMin: NaN },
      { requestAmountMax: Infinity }, { requestAmountMin: 0.001 }, { requestAmountMax: 1000001 }]) {
      expect(isTrafficSimulationSettingsValid({ ...settings, ...patch })).toBe(false);
      expect(createTrafficSimulation(catalog, ["a0"], { ...settings, ...patch })).toBeNull();
    }
  });

  it("supplies selectable demo accounts when no host is available", () => {
    const demo = buildTrafficSimulationCatalog(undefined, (n) => `Demo ${n}`);
    expect(demo.accounts).toHaveLength(12);
    expect(demo.clients).toHaveLength(3);
    const run = createTrafficSimulation(demo, ["simulation-account-12"], settings)!;
    expect(run.pending[0].credential_id).toBe("simulation-account-12");
  });
});
