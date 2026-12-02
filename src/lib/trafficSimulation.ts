import type { ActiveProxyAttempt, RecordedCharge, RouteProxyAccountSummary } from "./api/types";
import { agentClientInfo } from "./agentClients";
import { MIN_TRAFFIC_ACCOUNTS, type TrafficCatalog, type TrafficClient } from "./trafficState";

const DEMO_CLIENT_KEYS = ["zcode", "workbuddy", "claude_code"];

/** Display-only traffic: never submitted to the gateway or written to history. */
export function buildTrafficSimulationCatalog(
  catalog: TrafficCatalog | undefined,
  demoAccountName: (number: number) => string,
): TrafficCatalog {
  const clients: TrafficClient[] = catalog?.clients.length ? catalog.clients : DEMO_CLIENT_KEYS.map((client_key) => ({
    client_key, display_name: agentClientInfo(client_key).label,
    platforms: [client_key === "claude_code" ? "claude" : "codex"], file_status: "demo",
  }));
  const accounts: RouteProxyAccountSummary[] = [...(catalog?.accounts ?? [])]
    .sort((a, b) => a.route_priority - b.route_priority
      || a.display_name.localeCompare(b.display_name) || a.id.localeCompare(b.id));
  while (accounts.length < MIN_TRAFFIC_ACCOUNTS) {
    const number = accounts.length + 1;
    accounts.push({
      id: `simulation-account-${number}`, platform: "codex", display_name: demoAccountName(number),
      route_priority: number, kind: "api", status: "demo", max_concurrency: 5, active_request_count: 0,
    });
  }
  return { clients, accounts, account_summaries: catalog?.account_summaries };
}

export const SIMULATION_REQUEST_MS = 650;
export const SIMULATION_CHARGE_MS = 1700;
export const DEFAULT_TRAFFIC_SIMULATION_SETTINGS: TrafficSimulationSettings = {
  initialBalance: 999, requestAmountMin: 10, requestAmountMax: 99, requestsPerSecond: 3,
};
export type TrafficSimulationSettings = { initialBalance: number; requestAmountMin: number; requestAmountMax: number; requestsPerSecond: number };
export type TrafficSimulationRequest = ActiveProxyAttempt & {
  charge: RecordedCharge; dispatchedAt: number; settlesAt: number;
};
export type TrafficSimulationState = {
  catalog: TrafficCatalog;
  accountIds: string[];
  settings: TrafficSimulationSettings;
  /** USD micros; this map is never written to account configuration. */
  balances: Record<string, number>;
  pending: TrafficSimulationRequest[];
  charges: TrafficSimulationRequest[];
  elapsedMs: number;
  nextRequestAt: number;
  rate: number;
  sequence: number;
  accountCursor: number;
  randomState: number;
};

function validMoney(value: number): boolean {
  return Number.isFinite(value) && value >= 0.01 && value <= 1_000_000
    && Math.abs(value * 100 - Math.round(value * 100)) < 0.000001;
}

export function isTrafficSimulationSettingsValid(settings: TrafficSimulationSettings): boolean {
  return validMoney(settings.initialBalance) && validMoney(settings.requestAmountMin) && validMoney(settings.requestAmountMax)
    && settings.requestAmountMin <= settings.requestAmountMax
    && Number.isFinite(settings.requestsPerSecond) && settings.requestsPerSecond >= 0.5 && settings.requestsPerSecond <= 20;
}

export function createTrafficSimulation(
  catalog: TrafficCatalog, selectedAccountIds: string[], settings: TrafficSimulationSettings,
  seed = Math.floor(Math.random() * 0x1_0000_0000),
): TrafficSimulationState | null {
  const selected = new Set(selectedAccountIds);
  const accountIds = catalog.accounts.filter((account) => selected.has(account.id)).map((account) => account.id);
  if (!accountIds.length || !catalog.clients.length || !isTrafficSimulationSettingsValid(settings)) return null;
  return advanceTrafficSimulation({
    catalog, accountIds, settings: { ...settings },
    balances: Object.fromEntries(accountIds.map((id) => [id, Math.round(settings.initialBalance * 1_000_000)])),
    pending: [], charges: [], elapsedMs: 0, nextRequestAt: 0, rate: settings.requestsPerSecond,
    sequence: 0, accountCursor: 0, randomState: (seed >>> 0) || 0x6d2b79f5,
  }, 0);
}

/** Advance local logical time. Pending costs reserve funds until their matching arrival. */
export function advanceTrafficSimulation(
  state: TrafficSimulationState, elapsedMs: number, requestsPerSecond = state.rate,
): TrafficSimulationState {
  if (!Number.isFinite(elapsedMs) || elapsedMs < 0 || elapsedMs > 60_000
    || !Number.isFinite(requestsPerSecond) || requestsPerSecond < 0.5 || requestsPerSecond > 20) return state;
  const end = state.elapsedMs + elapsedMs;
  const balances = { ...state.balances };
  let pending = [...state.pending];
  let charges = [...state.charges];
  let { sequence, accountCursor, randomState } = state;
  const minimumCents = Math.round(state.settings.requestAmountMin * 100);
  const rangeCents = Math.round(state.settings.requestAmountMax * 100) - minimumCents + 1;
  // Preserve the fractional wait when the rate changes, without resetting the run.
  let nextRequestAt = state.elapsedMs + Math.max(0, state.nextRequestAt - state.elapsedMs) * state.rate / requestsPerSecond;
  const accounts = new Map(state.catalog.accounts.map((account) => [account.id, account]));
  const clients = [...state.catalog.clients].sort((a, b) => {
    const rank = (key: string) => { const index = DEMO_CLIENT_KEYS.indexOf(key); return index < 0 ? 3 : index; };
    return rank(a.client_key) - rank(b.client_key) || a.display_name.localeCompare(b.display_name);
  }).slice(0, 3);
  while (true) {
    const nextArrival = pending.reduce((time, request) => Math.min(time, request.settlesAt), Infinity);
    const time = Math.min(nextArrival, nextRequestAt);
    if (time > end) break;
    const arrivals = pending.filter((request) => request.settlesAt <= time);
    for (const request of arrivals) balances[request.credential_id] -= request.charge.amount_micros;
    charges.push(...arrivals);
    pending = pending.filter((request) => request.settlesAt > time);
    if (nextRequestAt <= time) {
      for (let offset = 0; offset < state.accountIds.length; offset += 1) {
        const index = (accountCursor + offset) % state.accountIds.length;
        const id = state.accountIds[index];
        const account = accounts.get(id)!;
        const inFlight = pending.filter((request) => request.credential_id === id);
        const available = balances[id] - inFlight.reduce((sum, request) => sum + request.charge.amount_micros, 0);
        if (available <= 0 || account.max_concurrency > 0 && inFlight.length >= account.max_concurrency) continue;
        const client = clients[sequence % clients.length];
        const requestId = `simulation-${sequence}`;
        // Sample once on dispatch, in whole cents. Keep PRNG state local and reducer updates pure.
        randomState ^= randomState << 13;
        randomState ^= randomState >>> 17;
        randomState ^= randomState << 5;
        randomState >>>= 0;
        const amountMicros = (minimumCents + Math.floor(randomState / 0x1_0000_0000 * rangeCents)) * 10_000;
        pending.push({
          request_id: requestId, attempt_id: requestId, platform: client.platforms[0] ?? "codex",
          client_key: client.client_key, credential_id: id, credential_name: account.display_name,
          started_at: new Date(time).toISOString(), dispatchedAt: time, settlesAt: time + SIMULATION_REQUEST_MS,
          charge: { amount_micros: Math.min(available, amountMicros), currency: "usd" },
        });
        sequence += 1;
        accountCursor = (index + 1) % state.accountIds.length;
        break;
      }
      nextRequestAt += 1000 / requestsPerSecond;
    }
  }
  charges = charges.filter((request) => end - request.settlesAt < SIMULATION_CHARGE_MS);
  return { ...state, balances, pending, charges, elapsedMs: end, nextRequestAt, rate: requestsPerSecond, sequence, accountCursor, randomState };
}

export function trafficSimulationDisplay(state: TrafficSimulationState): { catalog: TrafficCatalog; active: ActiveProxyAttempt[] } {
  const accounts = state.catalog.accounts.map((account) => Object.prototype.hasOwnProperty.call(state.balances, account.id)
    ? { ...account, balance: { remaining: state.balances[account.id] / 1_000_000, unit: "USD", unlimited: false } }
    : account);
  return { catalog: { ...state.catalog, accounts }, active: state.pending };
}

/** Backward-compatible frame-based preview for older callers. */
export function buildTrafficSimulation(catalog: TrafficCatalog | undefined, frame: number, demoAccountName: (number: number) => string) {
  const built = buildTrafficSimulationCatalog(catalog, demoAccountName);
  const accountIds = built.accounts.slice(0, Math.max(1, 3)).map((account) => account.id);
  const state = createTrafficSimulation(built, accountIds, DEFAULT_TRAFFIC_SIMULATION_SETTINGS, frame + 1)
    ?? createTrafficSimulation(built, built.accounts.slice(0, 1).map((account) => account.id), DEFAULT_TRAFFIC_SIMULATION_SETTINGS, frame + 1)!;
  const advanced = advanceTrafficSimulation(state, frame * 100);
  return trafficSimulationDisplay(advanced);
}
