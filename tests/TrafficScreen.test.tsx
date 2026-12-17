import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../src/lib/i18n";
import { TrafficScreen } from "../src/screens/TrafficScreen";
import type { ActiveProxyAttempt, ActiveProxyAttemptEvent, ActiveProxyAttemptSnapshot, ConfigWriteClientStatus, PlatformCapability, RoutePoolState } from "../src/lib/api/types";
import { getTrafficReplayEvents, getRouteProxyActiveAttempts, getRouteProxyPoolMemberIds, getRouteProxyStatus, listConfigWriteClients, listPlatformCapabilities, listRouteProxyAccountSummaries } from "../src/lib/api/client";

vi.mock("../src/lib/api/client", () => ({
  getTrafficReplayEvents: vi.fn(), getRouteProxyActiveAttempts: vi.fn(), getRouteProxyPoolMemberIds: vi.fn(), getRouteProxyStatus: vi.fn(),
  listConfigWriteClients: vi.fn(), listPlatformCapabilities: vi.fn(), listRouteProxyAccountSummaries: vi.fn(),
}));
const { subscribe, unsubscribe } = vi.hoisted(() => ({ subscribe: vi.fn(), unsubscribe: vi.fn() }));
vi.mock("../src/lib/transport", () => ({ getTransport: () => ({ subscribe }) }));

let onEvent: ((event: ActiveProxyAttemptEvent) => void) | undefined;
const attempt: ActiveProxyAttempt = {
  request_id: "request-zcode", attempt_id: "attempt-zcode", platform: "codex", client_key: "zcode",
  credential_id: "account-6", credential_name: "Account 6", started_at: "2026-11-15T00:00:00Z",
};
const snap = (sequence: number, active: ActiveProxyAttempt[] = []): ActiveProxyAttemptSnapshot => ({ epoch: "test-runtime", sequence, active });

function capability(platform: "codex" | "claude"): PlatformCapability {
  const rule = { availability: "supported" as const, reason_code: null, credential_kinds: ["api"], requires_base_url: false, requires_api_dialect: false };
  return { platform, display_name: platform, support_level: "supported", operations: {
    route_credentials: rule, generic_api_routing: rule, config_write: rule, official_import: rule,
    official_account_routing: rule, deeplink_import: rule, official_quota: rule, model_test: rule,
    terminal_launch: rule, session_resume: rule,
  }};
}
const client = (key: string, name: string, platform: string): ConfigWriteClientStatus => ({
  client_key: key, display_name: name, platform, native: false, restart_required: true,
  target_key: `${key}_${platform}`, file_status: "managed", config_path: null, error_code: null,
});

function mount(queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })) {
  return render(<QueryClientProvider client={queryClient}><I18nProvider initialLanguage="en"><TrafficScreen /></I18nProvider></QueryClientProvider>);
}

beforeEach(() => {
  vi.clearAllMocks();
  window.localStorage.clear();
  onEvent = undefined;
  subscribe.mockImplementation(async (topic: string, handler: typeof onEvent) => {
    if (topic === "route-proxy-active-attempt") onEvent = handler;
    return unsubscribe;
  });
  vi.mocked(listPlatformCapabilities).mockResolvedValue([capability("codex"), capability("claude")]);
  vi.mocked(listConfigWriteClients).mockImplementation(async (platform) => platform === "codex"
    ? [client("zcode", "ZCode", "codex"), client("workbuddy", "WorkBuddy", "codex")]
    : [client("zcode", "ZCode", "claude"), client("claude_code", "Claude Code", "claude")]);
  vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue(Array.from({ length: 8 }, (_, i) => ({
    id: `account-${i}`, platform: "codex", display_name: `Account ${i}`, kind: "api", status: "ok",
    route_priority: i, max_concurrency: 4, active_request_count: 0,
  })));
  vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(Array.from({ length: 8 }, (_, i) => `account-${i}`));
  vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: true, route_access_enabled: true, bind_host: "127.0.0.1", port: 29527, base_url: "http://127.0.0.1:29527" });
  vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(0));
  vi.mocked(getTrafficReplayEvents).mockResolvedValue({ events: [], next_cursor: null, has_more: false });
});
afterEach(() => vi.useRealTimers());

describe("TrafficScreen", () => {
  it("shows the complete account pool in an overflow dialog without growing the twelve-row board", async () => {
    vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue(Array.from({ length: 14 }, (_, i) => ({
      id: `account-${i}`, platform: "codex", display_name: `Account ${i}`, kind: "api", status: "ok",
      route_priority: i, max_concurrency: 4, active_request_count: 0,
    })));
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(Array.from({ length: 14 }, (_, i) => `account-${i}`));
    const { container } = mount();
    const more = await screen.findByRole("button", { name: "View all 14 accounts" });
    expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);
    expect(container.querySelector(".traffic-network")?.getAttribute("style") ?? "").not.toMatch(/height:/);
    fireEvent.click(more);
    const dialog = screen.getByRole("dialog", { name: "Account pool" });
    expect(within(dialog).getByRole("button", { name: "Account 13" })).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Account 13" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);
    expect(screen.getByRole("button", { name: "Account 13" })).toHaveAttribute("aria-pressed", "true");
  });

  it("reports extra busy accounts without losing total attempts or inventing hidden edges", async () => {
    vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue(Array.from({ length: 14 }, (_, i) => ({
      id: `account-${i}`, platform: "codex", display_name: `Account ${i}`, kind: "api", status: "ok",
      route_priority: i, max_concurrency: 4, active_request_count: 0,
    })));
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(Array.from({ length: 14 }, (_, i) => `account-${i}`));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(14, Array.from({ length: 14 }, (_, i) => ({
      ...attempt, request_id: `request-${i}`, attempt_id: `attempt-${i}`, credential_id: `account-${i}`, credential_name: `Account ${i}`,
    }))));
    const { container } = mount();
    await screen.findByText("2 active off-screen");
    expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);
    const hub = screen.getByRole("heading", { name: "AI Switch" }).parentElement!;
    expect(within(hub).getByText("in flight").parentElement).toHaveTextContent("14");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Account 13" })).not.toBeInTheDocument());
    expect(container.querySelector("[data-active-pair='zcode:account-13']")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "View all 14 accounts" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Account 13" }));
    expect(container.querySelector("[data-active-pair='zcode:account-13']")).toBeInTheDocument();
  });

  it("highlights a selected client relationship and clears emphasis with Escape", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(2, [attempt, {
      ...attempt, request_id: "workbuddy-request", attempt_id: "workbuddy-attempt", client_key: "workbuddy", credential_id: "account-7", credential_name: "Account 7",
    }]));
    const { container } = mount();
    await waitFor(() => expect(container.querySelector("[data-active-pair='workbuddy:account-7']")).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "ZCode" }));
    expect(container.querySelector("[data-active-pair='workbuddy:account-7']")).toHaveClass("traffic-flow-muted");
    expect(container.querySelector("[data-active-pair='zcode:account-6']")).not.toHaveClass("traffic-flow-muted");
    fireEvent.keyDown(screen.getByRole("button", { name: "ZCode" }), { key: "Escape" });
    expect(container.querySelectorAll(".traffic-flow-muted")).toHaveLength(0);
  });

  it("shows an attributed Cursor request in the live traffic graph", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [{ ...attempt, client_key: "cursor" }]));
    const { container } = mount();
    expect(await screen.findByRole("button", { name: "Cursor IDE" })).toBeInTheDocument();
    await waitFor(() => expect(container.querySelector("[data-active-pair='cursor:account-6']")).toBeInTheDocument());
  });

  it("moves the legacy-key explanation into an accessible help dialog", async () => {
    mount();
    await screen.findByText("WorkBuddy");
    expect(screen.queryByText(/Rewrite a client's config once/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Routing help" }));
    expect(within(screen.getByRole("dialog", { name: "Routing help" })).getByText(/Rewrite a client's config once/)).toBeInTheDocument();
  });

  it("shows twelve accounts when the pool has enough members", async () => {
    vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue(Array.from({ length: 14 }, (_, i) => ({
      id: `account-${i}`, platform: "codex", display_name: `Account ${i}`, kind: "api", status: "ok",
      route_priority: i, max_concurrency: 4, active_request_count: 0,
    })));
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(Array.from({ length: 14 }, (_, i) => `account-${i}`));
    const { container } = mount();
    await waitFor(() => expect(screen.getAllByTestId("traffic-account")).toHaveLength(12));
    expect(screen.getByText("Account 11")).toBeInTheDocument();
    expect(screen.queryByText("Account 12")).not.toBeInTheDocument();
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(15);
  });

  it("shows counts in the topology without statistics cards above it", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [attempt]));
    const { container } = mount();
    await waitFor(() => expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument());
    const hub = screen.getByRole("heading", { name: "AI Switch" }).parentElement!;
    expect(within(hub).getByText("in flight").parentElement).toHaveTextContent("1");
    expect(within(hub).getByText("Online")).toBeInTheDocument();
    expect(screen.queryByText("Active requests")).not.toBeInTheDocument();
    expect(screen.queryByText("Upstream attempts in flight")).not.toBeInTheDocument();
    expect(screen.queryByText("Clients currently making requests")).not.toBeInTheDocument();
    expect(screen.queryByText("Accounts serving requests")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
    expect(screen.getByRole("status")).toHaveTextContent("Simulation mode");
    expect(screen.queryByText("Simulated requests")).not.toBeInTheDocument();
    expect(within(hub).getByText("Simulation mode").parentElement).toHaveTextContent("1");
    expect(within(hub).getByText("Online")).toBeInTheDocument();
  });

  it("simulates traffic locally while the gateway is stopped and restores idle routes on stop", async () => {
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: false, route_access_enabled: false, bind_host: "127.0.0.1" });
    const { container } = mount();
    await screen.findByText("WorkBuddy");
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
    expect(screen.getByRole("button", { name: "Stop simulation" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("status")).toHaveTextContent("Simulation mode");
    expect(screen.getByRole("status")).toHaveTextContent("No real requests");
    expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0);
    expect(container.querySelector("[data-active-pair='zcode:account-0']")).toBeInTheDocument();
    expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);

    fireEvent.click(screen.getByRole("button", { name: "Stop simulation" }));
    expect(screen.getByRole("button", { name: "Simulate traffic" })).toHaveAttribute("aria-pressed", "false");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(11);
  });

  it("keeps live requests separate during simulation and returns to the latest real activity", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [attempt]));
    const { container } = mount();
    await waitFor(() => expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
    // Simulation owns the canvas: live paths are suppressed while it runs.
    expect(container.querySelector("[data-active-pair='zcode:account-6']")).not.toBeInTheDocument();
    const incoming = { ...attempt, request_id: "new-live-request", attempt_id: "new-live-attempt", client_key: "workbuddy", credential_id: "account-7", credential_name: "Account 7" };
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 2, action: "started", attempt: incoming }));
    expect(container.querySelector("[data-active-pair='workbuddy:account-7']")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Simulation controls")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Stop simulation" }));
    expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument();
    expect(container.querySelector("[data-active-pair='workbuddy:account-7']")).toBeInTheDocument();
    expect(screen.queryByLabelText("Simulation controls")).not.toBeInTheDocument();
  });

  it("advances simulated charges over time and releases its timer when stopped", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const { container } = mount();
    await screen.findByText("WorkBuddy");
    const idleTimers = vi.getTimerCount();
    fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
    const controls = screen.getByLabelText("Simulation controls");
    expect(controls).toBeInTheDocument();
    await act(async () => { await vi.advanceTimersByTimeAsync(1800); });
    // The stateful simulation settles charges on its own logical clock.
    expect(container.querySelectorAll(".traffic-simulation-charge").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Stop simulation" }));
    expect(vi.getTimerCount()).toBe(idleTimers);
    await act(async () => { await vi.advanceTimersByTimeAsync(3600); });
    expect(container.querySelectorAll(".traffic-simulation-charge")).toHaveLength(0);
  });

  it("can demonstrate routes without a native host or configured accounts and does not persist simulation", async () => {
    vi.mocked(listPlatformCapabilities).mockRejectedValue(new Error("Native host unavailable"));
    vi.mocked(getRouteProxyActiveAttempts).mockRejectedValue(new Error("Native host unavailable"));
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: false, bind_host: "127.0.0.1" });
    const first = mount();
    await screen.findByRole("alert");
    fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
    expect(screen.getByRole("status")).toHaveTextContent("Simulation mode");
    expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);
    expect(screen.getByText("Demo account 1")).toBeInTheDocument();
    expect(first.container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0);
    first.unmount();
    const second = mount();
    await screen.findByRole("alert");
    expect(screen.getByRole("button", { name: "Simulate traffic" })).toHaveAttribute("aria-pressed", "false");
    expect(second.container.querySelectorAll(".traffic-dot")).toHaveLength(0);
  });

  it("keeps static dashed links with no animation while idle, merges clients, and shows all eight available accounts", async () => {
    const { container } = mount();
    await screen.findByText("WorkBuddy");
    await waitFor(() => expect(screen.getAllByTestId("traffic-account")).toHaveLength(8));
    expect(screen.getAllByTestId("traffic-client")).toHaveLength(3);
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(11);
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);
    expect(screen.getByRole("heading", { name: "Live routing" })).toBeInTheDocument();
  });

  it("lights the real client's path to the active account and removes dots but not baseline links on finish", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [attempt]));
    const { container } = mount();
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0));
    const accounts = screen.getAllByTestId("traffic-account");
    expect(within(accounts[0]).getByText("Account 6")).toBeInTheDocument();
    expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument();
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 2, action: "finished", attempt }));
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0));
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(11);
  });

  it("reconciles events that arrive while the initial snapshot is loading", async () => {
    let resolve!: (snapshot: ActiveProxyAttemptSnapshot) => void;
    vi.mocked(getRouteProxyActiveAttempts).mockReturnValueOnce(new Promise((done) => { resolve = done; }));
    const { container } = mount();
    await waitFor(() => expect(onEvent).toBeDefined());
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 2, action: "started", attempt }));
    await act(async () => resolve(snap(1)));
    await waitFor(() => expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument());
  });

  it("resynchronizes on a sequence gap and handles a runtime restart", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValueOnce(snap(1, [attempt]));
    const { container } = mount();
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(5));
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 5, action: "finished", attempt }));
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue({ epoch: "new-runtime", sequence: 0, active: [] });
    act(() => onEvent?.({ epoch: "new-runtime", sequence: 1, action: "finished", attempt }));
    await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalledTimes(3));
  });

  it("repairs a dropped final finish event at the low-frequency snapshot check", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValueOnce(snap(1, [attempt]));
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const { container } = mount();
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(2));
    await act(async () => { await vi.advanceTimersByTimeAsync(3100); });
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(11);
  });

  it("backs off snapshot retries instead of looping when the host returns a stale sequence", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1));
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    mount();
    await screen.findByText("WorkBuddy");
    await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalledOnce());
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 5, action: "started", attempt }));
    // One immediate repair attempt is enough until the next scheduled check.
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    expect(getRouteProxyActiveAttempts).toHaveBeenCalledTimes(2);
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(5, [attempt]));
    await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
    expect(getRouteProxyActiveAttempts).toHaveBeenCalledTimes(3);
  });

  it("accepts the latest authoritative snapshot after two rapid runtime restarts", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValueOnce(snap(1, [attempt]));
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const { container } = mount();
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0));
    // Event B can arrive just before the host restarts again as C. No C request
    // needs to occur: its authoritative empty snapshot must retire A's activity.
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue({ epoch: "runtime-c", sequence: 0, active: [] });
    act(() => onEvent?.({ epoch: "runtime-b", sequence: 1, action: "started", attempt: { ...attempt, attempt_id: "b-attempt" } }));
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    await act(async () => { await vi.advanceTimersByTimeAsync(3100); });
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);
    expect(container.querySelectorAll("[data-link-state='idle']")).toHaveLength(11);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("accepts current authoritative snapshots after a delayed intermediate-epoch event", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValueOnce(snap(1, [attempt]));
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const { container } = mount();
    await waitFor(() => expect(container.querySelectorAll(".traffic-dot").length).toBeGreaterThan(0));
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue({ epoch: "runtime-c", sequence: 0, active: [] });
    act(() => onEvent?.({ epoch: "runtime-b", sequence: 1, action: "started", attempt }));
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    expect(container.querySelectorAll(".traffic-dot")).toHaveLength(0);
    // A delayed B event cannot permanently pin the next reconciliation to B.
    act(() => onEvent?.({ epoch: "runtime-b", sequence: 2, action: "finished", attempt }));
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue({ epoch: "runtime-c", sequence: 1, active: [attempt] });
    await act(async () => { await vi.advanceTimersByTimeAsync(3100); });
    expect(container.querySelector("[data-active-pair='zcode:account-6']")).toBeInTheDocument();
  });

  it("clears selection when an active non-pool account disappears rather than reselecting it later", async () => {
    vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue([{
      id: "outside-account", platform: "codex", display_name: "External account", kind: "api", status: "ok",
      route_priority: 7, max_concurrency: 5, active_request_count: 0,
    }]);
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue([]);
    const external = { ...attempt, credential_id: "outside-account", credential_name: "External account" };
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [external]));
    mount();
    const account = await screen.findByRole("button", { name: "External account" });
    fireEvent.click(account);
    expect(account).toHaveAttribute("aria-pressed", "true");
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 2, action: "finished", attempt: external }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "External account" })).not.toBeInTheDocument());
    act(() => onEvent?.({ epoch: "test-runtime", sequence: 3, action: "started", attempt: { ...external, request_id: "next-request", attempt_id: "next-attempt" } }));
    expect(await screen.findByRole("button", { name: "External account" })).toHaveAttribute("aria-pressed", "false");
    expect(screen.queryByText("Selected: External account")).not.toBeInTheDocument();
  });

  it("preserves known account metadata for active requests outside the current pool", async () => {
    vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue([{
      id: "outside-account", platform: "codex", display_name: "Known external account", kind: "official",
      status: "warning", route_priority: 7, max_concurrency: 13, active_request_count: 1,
    }]);
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue([]);
    vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(1, [{
      ...attempt, credential_id: "outside-account", credential_name: "Known external account",
    }]));
    mount();
    const account = await screen.findByTestId("traffic-account");
    await waitFor(() => expect(account).toHaveAttribute("title", expect.stringContaining("P7")));
    expect(account).toHaveTextContent("/ 13");
  });

  it("refreshes changed pool membership on a quick return instead of retaining a fresh cache", async () => {
    const query = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 10000 } } });
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(["account-0", "account-1"]);
    const first = mount(query);
    await screen.findByText("Account 0");
    first.unmount();
    vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(["account-6", "account-7"]);
    mount(query);
    await waitFor(() => expect(screen.queryByText("Account 0")).not.toBeInTheDocument());
    expect(screen.getByText("Account 6")).toBeInTheDocument();
    expect(screen.getByText("Account 7")).toBeInTheDocument();
  });

  it("releases a subscription that finishes attaching after unmount", async () => {
    let resolve!: (release: typeof unsubscribe) => void;
    subscribe.mockReturnValueOnce(new Promise((done) => { resolve = done; }));
    const view = mount();
    view.unmount();
    await act(async () => resolve(unsubscribe));
    expect(unsubscribe).toHaveBeenCalled();
  });

  it("shows a recoverable error instead of claiming zero activity when snapshots fail", async () => {
    vi.mocked(getRouteProxyActiveAttempts).mockRejectedValue(new Error("Native host unavailable"));
    mount();
    expect(await screen.findByRole("alert")).toHaveTextContent("Native host unavailable");
    expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
  });
});

describe("OT replay modes on usage history", () => {
  const recorded = {
    id:"usage-a", created_at:"2026-12-01T00:00:00Z", platform:"codex", client_key:"zcode",
    account_id:"historical-account", account_name:"historical-account", success:null, attempt:null, duration_ms:null,
    requested_model:null, upstream_model:"historical-model", price_usd_micros:1200, price_cny_micros:null,
    price_currency:"usd", price_source:"upstream",
  };
  it("loads UTC usage history and plays without showing today's balances as history", async () => {
    vi.mocked(getTrafficReplayEvents).mockResolvedValue({events:[recorded],next_cursor:null,has_more:false});
    mount();
    fireEvent.click(await screen.findByRole("button",{name:"Replay"}));
    fireEvent.click(screen.getByRole("button",{name:"Load history"}));
    await waitFor(() => expect(screen.getByRole("button",{name:"Play"})).toBeEnabled());
    expect(getTrafficReplayEvents).toHaveBeenCalledWith(expect.stringMatching(/Z$/),expect.stringMatching(/Z$/),null,100);
    fireEvent.click(screen.getByRole("button",{name:"Play"}));
    expect(await screen.findByTestId("traffic-charge-animation")).toHaveTextContent("0.0012");
    expect(screen.queryByTestId("traffic-account-balance")).not.toBeInTheDocument();
    expect(screen.getByRole("button",{name:"historical-account"})).toBeInTheDocument();
    expect(screen.getAllByText("historical-model").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByTestId("traffic-replay-metadata")).toHaveTextContent("Not recorded");
  });
  it("shows the recorded replay metadata instead of current account facts", async () => {
    const replay = {
      id: "rich-history", created_at: "2026-12-01T00:00:00Z", platform: "claude", client_key: "claude_code",
      account_id: "archived-account", account_name: "Archived account", success: 1, attempt: 2, duration_ms: 1500,
      requested_model: "requested-model", upstream_model: "upstream-model", price_usd_micros: null,
      price_cny_micros: 2500, price_currency: "CNY", price_source: "upstream",
    };
    vi.mocked(getTrafficReplayEvents).mockResolvedValue({ events: [replay], next_cursor: null, has_more: false });
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Replay" }));
    fireEvent.click(screen.getByRole("button", { name: "Load history" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Play" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    const metadata = await screen.findByTestId("traffic-replay-metadata");
    expect(metadata).toHaveTextContent("upstream-model");
    expect(metadata).toHaveTextContent("Claude Code");
    expect(metadata).toHaveTextContent("claude");
    expect(metadata).toHaveTextContent("Success");
    expect(metadata).toHaveTextContent("2");
    expect(metadata).toHaveTextContent("1500 ms");
    expect(metadata).toHaveTextContent("¥0.0025");
  });
  it("discards a late cancelled response and never imports or writes usage", async () => {
    let resolve!: (value: Awaited<ReturnType<typeof getTrafficReplayEvents>>) => void;
    vi.mocked(getTrafficReplayEvents).mockImplementation(() => new Promise((done) => {resolve=done;}));
    mount();
    fireEvent.click(await screen.findByRole("button",{name:"Replay"}));
    fireEvent.click(screen.getByRole("button",{name:"Load history"}));
    await waitFor(() => expect(getTrafficReplayEvents).toHaveBeenCalledTimes(1));
    fireEvent.click(screen.getByRole("button",{name:"Cancel load"}));
    await act(async () => resolve({events:[recorded],next_cursor:null,has_more:false}));
    expect(screen.getByRole("button",{name:"Play"})).toBeDisabled();
    expect(screen.queryByRole("button",{name:"historical-account"})).not.toBeInTheDocument();
  });
  it("switches simulation off before entering replay and keeps history errors retryable", async () => {
    vi.mocked(getTrafficReplayEvents).mockRejectedValueOnce(new Error("private-provider-secret"));
    const {container} = mount();
    fireEvent.click(await screen.findByRole("button",{name:"Simulate traffic"}));
    expect(container.querySelector("[data-traffic-mode=simulation]")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button",{name:"Replay"}));
    expect(container.querySelector("[data-traffic-mode=replay]")).toBeInTheDocument();
    expect(screen.queryByRole("button",{name:"Stop simulation"})).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button",{name:"Load history"}));
    expect((await screen.findAllByText("Could not load replay history.")).length).toBeGreaterThan(0);
    expect(screen.queryByText("private-provider-secret")).not.toBeInTheDocument();
    expect(screen.getByRole("button",{name:"Load history"})).toBeEnabled();
  });
  it("validates the window and supports seek, speed, pause and stop", async () => {
    vi.mocked(getTrafficReplayEvents).mockResolvedValue({events:[recorded,{...recorded,id:"usage-b",created_at:"2026-12-01T00:00:02Z"}],next_cursor:null,has_more:false});
    mount();fireEvent.click(await screen.findByRole("button",{name:"Replay"}));
    const start=screen.getByLabelText("Start"),end=screen.getByLabelText("End");
    fireEvent.change(start,{target:{value:"2026-12-02T00:00"}});fireEvent.change(end,{target:{value:"2026-12-01T00:00"}});
    expect(screen.getByRole("button",{name:"Load history"})).toBeDisabled();expect(getTrafficReplayEvents).not.toHaveBeenCalled();
    fireEvent.change(start,{target:{value:"2026-11-30T00:00"}});fireEvent.change(end,{target:{value:"2026-12-03T00:00"}});
    fireEvent.click(screen.getByRole("button",{name:"Load history"}));
    await waitFor(() => expect(screen.getByRole("button",{name:"Play"})).toBeEnabled());
    fireEvent.change(screen.getByLabelText("Playback speed"),{target:{value:"4"}});
    expect(screen.getByLabelText("Playback speed")).toHaveValue("4");
    fireEvent.click(screen.getByRole("button",{name:"Play"}));
    expect(await screen.findByRole("button",{name:"Pause"})).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button",{name:"Pause"}));
    fireEvent.change(screen.getByLabelText("Replay position"),{target:{value:"1"}});
    expect(screen.getByLabelText("Replay position")).toHaveValue("1");
    fireEvent.click(screen.getByRole("button",{name:"Stop replay"}));
    expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
    fireEvent.change(start,{target:{value:"2026-11-29T00:00"}});
    expect(screen.getByRole("button",{name:"Play"})).toBeDisabled();
  });

});

it("animates a real live charge once and expires it instead of replaying duplicates", async () => {
  mount();
  await screen.findByText("WorkBuddy");
  await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const event = { epoch: "test-runtime", sequence: 1, action: "finished" as const, attempt,
    charge: { amount_micros: 125_000, currency: "usd" as const } };
  act(() => onEvent?.(event));
  expect(screen.getByTestId("traffic-charge-animation")).toHaveTextContent("$0.125");
  act(() => onEvent?.(event));
  expect(screen.getAllByTestId("traffic-charge-animation")).toHaveLength(1);
  act(() => vi.advanceTimersByTime(1800));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  act(() => onEvent?.(event));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
});

it("temporarily retains a finished non-pool account for its live charge", async () => {
  mount(); await screen.findByText("WorkBuddy");
  await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  act(() => onEvent?.({ epoch: "test-runtime", sequence: 1, action: "started",
    attempt: { ...attempt, credential_id: "outside", credential_name: "Outside pool" } }));
  const event = { epoch: "test-runtime", sequence: 2, action: "finished" as const,
    attempt: { ...attempt, credential_id: "outside", credential_name: "Outside pool" },
    charge: { amount_micros: 750_000, currency: "cny" as const } };
  act(() => onEvent?.(event));
  expect(within(screen.getByRole("button", { name: "Outside pool" })).getByTestId("traffic-charge-animation")).toHaveTextContent("¥0.75");
});

it("discards live charge animations while hidden or simulating and on entering replay", async () => {
  mount(); await screen.findByText("WorkBuddy");
  await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  let sequence = 0;
  const finish = () => {
    const event = { epoch: "test-runtime", sequence: ++sequence, action: "finished" as const, attempt,
      charge: { amount_micros: 1000, currency: "usd" as const } };
    act(() => onEvent?.(event));
  };
  finish(); expect(screen.getByTestId("traffic-charge-animation")).toBeInTheDocument();
  Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
  try {
    fireEvent(document, new Event("visibilitychange"));
    expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
    finish();
    expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  } finally {
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    fireEvent(document, new Event("visibilitychange"));
  }
  await act(async () => {});
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  // Re-sync to the events sent in the hidden interval, then test a new finish.
  vi.mocked(getRouteProxyActiveAttempts).mockResolvedValue(snap(sequence));
  await act(async () => {});
  finish();
  fireEvent.click(screen.getByRole("button", { name: "Replay" }));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
});

it.each([
  { amount_micros: 0, currency: "usd" }, { amount_micros: -1, currency: "cny" },
  { amount_micros: 1.5, currency: "usd" }, { amount_micros: Number.MAX_SAFE_INTEGER + 1, currency: "usd" },
  { amount_micros: 100, currency: "eur" },
])("does not animate an invalid live amount %j", async (charge) => {
  mount(); await screen.findByText("WorkBuddy");
  await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  const event = { epoch: "test-runtime", sequence: 1, action: "finished" as const, attempt, charge };
  act(() => onEvent?.(event as ActiveProxyAttemptEvent));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
});


it("clears real charge timers on simulation and unmount without replaying simulation-time finishes", async () => {
  const view = mount();
  await screen.findByText("WorkBuddy");
  await waitFor(() => expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  const finish = (sequence: number) => act(() => onEvent?.({
    epoch: "test-runtime", sequence, action: "finished", attempt,
    charge: { amount_micros: 1000, currency: "usd" },
  }));
  finish(1);
  expect(screen.getByTestId("traffic-charge-animation")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Simulate traffic" }));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  finish(2);
  fireEvent.click(screen.getByRole("button", { name: "Stop simulation" }));
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  finish(3);
  expect(screen.getByTestId("traffic-charge-animation")).toBeInTheDocument();
  const clear = vi.spyOn(window, "clearTimeout");
  view.unmount();
  expect(clear).toHaveBeenCalled();
  expect(unsubscribe).toHaveBeenCalled();
  finish(4);
  expect(screen.queryByTestId("traffic-charge-animation")).not.toBeInTheDocument();
  clear.mockRestore();
});


it("keeps a finished non-pool charge visible beyond the twelve-row viewport", async () => {
  vi.mocked(listRouteProxyAccountSummaries).mockResolvedValue(Array.from({length:12},(_,i)=>({
    id:`account-${i}`,platform:"codex",display_name:`Account ${i}`,kind:"api",status:"ok",route_priority:0,max_concurrency:1,active_request_count:0,
  })));
  vi.mocked(getRouteProxyPoolMemberIds).mockResolvedValue(Array.from({length:12},(_,i)=>`account-${i}`));
  mount(); await screen.findByText("WorkBuddy");
  await waitFor(()=>expect(getRouteProxyActiveAttempts).toHaveBeenCalled());
  act(()=>onEvent?.({epoch:"test-runtime",sequence:1,action:"finished",attempt:{...attempt,credential_id:"outside",credential_name:"Outside pool"},charge:{amount_micros:125000,currency:"usd"}}));
  expect(screen.getByRole("button",{name:"Outside pool"})).toHaveTextContent("$0.125");
  expect(screen.getAllByTestId("traffic-account")).toHaveLength(12);
});
