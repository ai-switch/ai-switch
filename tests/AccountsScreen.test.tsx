import { QueryClientProvider } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  startSubscriptionOAuth,
  cancelSubscriptionOAuth,
  clearRouteCredentialFailureState,
  clearRouteCredentialModelState,
  createBatch,
  copyRouteCredential,
  createApiRouteCredential,
  createRoutePoolGroup,
  deleteClaudeBackupGroup,
  deleteRouteCredential,
  deleteRoutePoolGroup,
  fetchRouteModels,
  getRoutePool,
  getRouteProxyKey,
  getRouteProxyStatus,
  getClientDirectModes,
  getClientDirectTargets,
  enableClientDirectMode,
  getUsageOverview,
  getSettings,
  importExternalClientAccounts,
  importOfficialRouteCredentialsFromFiles,
  importOfficialRouteCredentialsFromText,
  listConfigWriteClients,
  listPlatformCapabilities,
  accountProviderCatalog,
  matchAccountProvider,
  previewAccountProvider,
  applyAccountProvider,
  grantAccountProviderFeature,
  runAccountProviderFeature,
  listBuiltinPlugins,
  listEnabledPluginPresets,
  listPluginPacks,
  listRouteCredentials,
  listRouteCredentialPage,
  reorderRouteCredentials,
  refreshRouteCredentialQuota,
  refreshRouteCredentialRelayBalance,
  refreshRouteCredentialsQuota,
  refreshRouteCredentialsRelayBalance,
  routePoolTestModel,
  saveSettings,
  setRouteCredentialRecovery,
  setRouteCredentialModelStatus,
  setRouteCredentialCooldown,
  setRouteCredentialStatuses,
  moveRoutePoolGroupMembers,
  setRoutePoolBaselineModels,
  setRoutePoolMembers,
  setRoutePoolModelMode,
  startRouteProxy,
  stopRouteProxy,
  updateRouteCredential,
  updateRoutePoolGroup,
  routeConfigWriteIsStale,
  writeRouteProxyConfigs,
  previewExternalClientImport,
} from "../src/lib/api/client";
import { recognizeApiKeysFromImageBlob } from "../src/lib/ocr/apiKeyOcr";
import type { FetchedRouteModel } from "../src/lib/api/types";
import { ACCOUNT_LIST_LAYOUT_STORAGE_KEY } from "../src/lib/accountListLayout";
import { ACCOUNT_DISPLAY_PREFERENCES_STORAGE_KEY } from "../src/lib/accountDisplayPreferences";
import { CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY } from "../src/lib/codexModelTestEndpoint";
import { MODEL_TEST_MODELS_STORAGE_KEY } from "../src/lib/modelTestModels";
import { openExternal } from "../src/lib/openExternal";
import { createQueryClient } from "../src/lib/query/queryClient";
import { settingsFixture } from "../src/test/fixtures";
import { AccountsScreen, routeProxyPollInterval } from "../src/screens/AccountsScreen";
import { CodexChannelsScreen } from "../src/screens/CodexChannelsScreen";
import { I18nProvider } from "../src/lib/i18n";
import { isDesktop } from "../src/lib/transport";
import xingchi from "../examples/providers/xingchi/plugin.json";
import builtinManifest from "../src-tauri/src/services/builtin_plugins/scripts/manifest.json";
import type {
  BuiltinPluginDescriptor,
  PipelineConfig,
  CapabilityAvailability,
  CapabilityRule,
  ConfigWriteClientStatus,
  ExternalClientAccountPreviewItem,
  ExternalClientImportPreview,
  PlatformCapability,
  PlatformId,
  RouteCredential,
  RouteCredentialActivityEvent,
  RouteCredentialModelState,
  RoutePoolModelTestOutcome,
  RoutePoolGroup,
  RoutePoolStats,
  RoutePoolUsageLog,
} from "../src/lib/api/types";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
}));

vi.mock("../src/lib/api/client", () => ({
  prepareSubscriptionLogin: vi.fn(),
  clearRouteCredentialFailureState: vi.fn(),
  clearRouteCredentialModelState: vi.fn(),
  createBatch: vi.fn(),
  copyRouteCredential: vi.fn(),
  createApiRouteCredential: vi.fn(),
  createRoutePoolGroup: vi.fn(),
  deleteClaudeBackupGroup: vi.fn(),
  deleteRouteCredential: vi.fn(),
  deleteRoutePoolGroup: vi.fn(),
  fetchRouteModels: vi.fn(),
  getRoutePool: vi.fn(),
  getRouteProxyKey: vi.fn(),
  getRouteProxyStatus: vi.fn(),
  getClientDirectModes: vi.fn(),
  getClientDirectTargets: vi.fn(),
  enableClientDirectMode: vi.fn(),
  startSubscriptionOAuth: vi.fn(async () => ({ session_id: "s", phase: "waiting" })),
  getSubscriptionOAuthStatus: vi.fn(async () => ({ session_id: "s", phase: "waiting" })),
  cancelSubscriptionOAuth: vi.fn(async () => ({ session_id: "s", phase: "cancelled" })),
  getUsageOverview: vi.fn(),
  importExternalClientAccounts: vi.fn(),
  importOfficialRouteCredentialsFromFiles: vi.fn(),
  importOfficialRouteCredentialsFromText: vi.fn(),
  listConfigWriteClients: vi.fn(),
  listPlatformCapabilities: vi.fn(),
  accountProviderCatalog: vi.fn(),
  matchAccountProvider: vi.fn(),
  previewAccountProvider: vi.fn(),
  applyAccountProvider: vi.fn(),
  grantAccountProviderFeature: vi.fn(),
  runAccountProviderFeature: vi.fn(),
  listBuiltinPlugins: vi.fn(),
  listEnabledPluginPresets: vi.fn(),
  listPluginPacks: vi.fn(),
  listRouteCredentials: vi.fn(),
  listRouteCredentialPage: vi.fn(),
  reorderRouteCredentials: vi.fn(),
  refreshRouteCredentialQuota: vi.fn(),
  refreshRouteCredentialRelayBalance: vi.fn(),
  refreshRouteCredentialsQuota: vi.fn(),
  refreshRouteCredentialsRelayBalance: vi.fn(),
  routePoolTestModel: vi.fn(),
  getSettings: vi.fn(),
  saveSettings: vi.fn(),
  setRouteCredentialRecovery: vi.fn(),
  setRouteCredentialModelStatus: vi.fn(),
  setRouteCredentialCooldown: vi.fn(),
  setRouteCredentialStatuses: vi.fn(),
  moveRoutePoolGroupMembers: vi.fn(),
  setRoutePoolMembers: vi.fn(),
  setRoutePoolBaselineModels: vi.fn(),
  setRoutePoolModelMode: vi.fn(),
  startRouteProxy: vi.fn(),
  stopRouteProxy: vi.fn(),
  updateRouteCredential: vi.fn(),
  updateRoutePoolGroup: vi.fn(),
  routeConfigWriteIsStale: vi.fn(),
  writeRouteProxyConfigs: vi.fn(),
  previewExternalClientImport: vi.fn(),
}));

const transportTestState = vi.hoisted(() => ({
  activityHandler: null as ((payload: unknown) => void) | null,
  statusHandler: null as ((payload: unknown) => void) | null,
  subscribe: vi.fn(),
}));

vi.mock("../src/lib/transport", () => ({
  getTransport: () => transportTestState,
  isDesktop: vi.fn(() => true),
  isTauriRuntime: () => false,
}));

vi.mock("../src/lib/openExternal", () => ({
  openExternal: vi.fn(async () => {}),
}));

vi.mock("../src/lib/ocr/apiKeyOcr", async () => {
  const actual = await vi.importActual<typeof import("../src/lib/ocr/apiKeyOcr")>("../src/lib/ocr/apiKeyOcr");
  return {
    ...actual,
    recognizeApiKeysFromImageBlob: vi.fn(),
  };
});

const credentialsFixture: RouteCredential[] = [
  {
    id: "cred-official-1",
    platform: "codex",
    kind: "official",
    provider: "openai",
    display_name: "Team Account",
    email: "team@example.com",
    status: "ok",
    sort_order: 0,
    route_priority: 3,
    max_concurrency: 1,
    batch_id: "batch-1",
    batch_name: "Codex Batch",
    secret_payload_json: "{\"access_token\":\"at\",\"refresh_token\":\"rt\"}",
    config_json: "{\"type\":\"codex\"}",
    preview_json: "{\"auth_json\":{}}",
    request_count: 3,
    success_count: 2,
    failure_count: 1,
    success_rate: 66.6667,
    active_request_count: 0,
    created_at: "2026-07-13T00:00:00Z",
    updated_at: "2026-07-13T00:00:00Z",
  },
  {
    id: "cred-api-1",
    platform: "codex",
    kind: "api",
    display_name: "API Account",
    email: null,
    status: "ok",
    sort_order: 1,
    route_priority: 3,
    max_concurrency: 1,
    batch_id: null,
    batch_name: null,
    secret_payload_json: "{\"api_key\":\"sk-test\"}",
    config_json: "{\"base_url\":\"https://api.example.com/v1\",\"interface_format\":\"openai\",\"model_mappings\":[{\"from\":\"gpt-5\",\"to\":\"old-upstream\"}]}",
    preview_json: "{\"config_toml\":\"\"}",
    request_count: 0,
    success_count: 0,
    failure_count: 0,
    success_rate: null,
    active_request_count: 0,
    created_at: "2026-07-13T00:00:00Z",
    updated_at: "2026-07-13T00:00:00Z",
  },
];

let poolStateByPlatform = new Map<string, string[]>();

function externalPreviewItemFixture(
  overrides: Partial<ExternalClientAccountPreviewItem> = {},
): ExternalClientAccountPreviewItem {
  return {
    source_id: "codex:p1",
    display_name: "kktoken",
    platform: "codex",
    kind: "api",
    interface_format: "openai-responses",
    base_url: "https://kktoken.cc/v1",
    api_key_masked: "sk-1***7890",
    model_mapping_count: 1,
    disposition: "create",
    existing_credential_id: null,
    existing_display_name: null,
    issue_codes: [],
    ...overrides,
  };
}

function externalPreviewFixture(
  items: ExternalClientAccountPreviewItem[],
  overrides: Partial<ExternalClientImportPreview["counts"]> = {},
): ExternalClientImportPreview {
  const importable = items.filter(
    (item) => item.disposition === "create" || item.disposition === "overwrite",
  );
  return {
    client: "cc-switch",
    source_path: "C:/Users/example/.cc-switch/cc-switch.db",
    counts: {
      total: items.length,
      importable: importable.length,
      create: items.filter((item) => item.disposition === "create").length,
      overwrite: items.filter((item) => item.disposition === "overwrite").length,
      errors: items.filter((item) => item.disposition === "error").length,
      official: items.filter((item) => item.kind === "official").length,
      other_platform: 0,
      other_platform_counts: {},
      unsupported: 0,
      unsupported_counts: {},
      ...overrides,
    },
    items,
  };
}

/** What `list_config_write_clients` returns for Codex once ZCode is seeded. */
const configWriteClientsFixture: ConfigWriteClientStatus[] = [
  {
    client_key: "codex",
    display_name: "Codex CLI",
    native: true,
    restart_required: false,
    target_key: "codex",
    platform: "codex",
    config_path: "/home/u/.codex/config.toml",
    file_status: "managed",
    error_code: null,
  },
  {
    client_key: "zcode",
    display_name: "ZCode",
    native: false,
    restart_required: true,
    target_key: "zcode_codex",
    platform: "codex",
    config_path: "/home/u/.zcode/v2/config.json",
    file_status: "unmanaged",
    error_code: null,
  },
];

function statsFixture(overrides: Partial<RoutePoolStats> = {}): RoutePoolStats {
  return {
    member_count: 0,
    request_count: 0,
    token_count: 0,
    input_token_count: 0,
    output_token_count: 0,
    cache_token_count: 0,
    cost_micros: 0,
    recent_logs: [],
    requests: [],
    request_row_count: 0,
    request_page: 1,
    request_page_size: 20,
    ...overrides,
  };
}

function routePoolGroupsFixture(platform = "codex"): RoutePoolGroup[] {
  return [
    {
      id: `${platform}-default`,
      platform,
      name: "默认组",
      sort_order: 0,
      is_internal: false,
      is_active: true,
      account_count: platform === "codex" ? 1 : 0,
      created_at: "2026-09-08T00:00:00Z",
      updated_at: "2026-09-08T00:00:00Z",
    },
    {
      id: `${platform}-out`,
      platform,
      name: "未入池",
      sort_order: 1,
      is_internal: false,
      is_active: false,
      account_count: platform === "codex" ? 1 : 0,
      created_at: "2026-09-08T00:00:00Z",
      updated_at: "2026-09-08T00:00:00Z",
    },
    {
      id: `${platform}-archived`,
      platform,
      name: "已归档",
      sort_order: 2,
      is_internal: false,
      is_active: false,
      account_count: 0,
      created_at: "2026-09-08T00:00:00Z",
      updated_at: "2026-09-08T00:00:00Z",
    },
  ];
}

function modelTestOutcomeFixture(
  overrides: Partial<RoutePoolModelTestOutcome> = {},
): RoutePoolModelTestOutcome {
  return {
    platform: "codex",
    selected_account_id: "cred-official-1",
    selected_account_name: "Team Account",
    interface_format: "openai",
    request_path: "/chat/completions",
    base_url: "https://api.example.com/v1",
    target_url: "https://api.example.com/v1/chat/completions",
    request_body_json: JSON.stringify(
      {
        model: "gpt-5",
        messages: [{ role: "user", content: "Reply with exactly: ai-switch-ok" }],
        temperature: 0,
        max_tokens: 16,
      },
      null,
      2,
    ),
    response_status: 200,
    response_body: "{\"choices\":[{\"message\":{\"content\":\"ai-switch-ok\"}}]}",
    response_text: "ai-switch-ok",
    error_message: null,
    success: true,
    duration_ms: 321,
    stats: statsFixture({
      member_count: 1,
      request_count: 1,
      token_count: 8,
      cost_micros: 42,
    }),
    ...overrides,
  };
}

function renderScreen(
  platform: PlatformId = "codex",
  initialView: "in_pool" | "out_of_pool" | "archived" = "out_of_pool",
  sidebarCollapsed = false,
  queryClient = createQueryClient(),
  capabilityFilter?: string,
  onOpenClientSetup: (platform: string, clientKey?: string) => void = vi.fn(),
) {
  const result = render(
    <QueryClientProvider client={queryClient}>
      <AccountsScreen
        capabilityFilter={capabilityFilter}
        onOpenClientSetup={onOpenClientSetup}
        platform={platform}
        sidebarCollapsed={sidebarCollapsed}
      />
    </QueryClientProvider>,
  );
  if (initialView !== "in_pool") {
    const label = initialView === "archived" ? "已归档" : "未入池";
    act(() => {
      fireEvent.click(screen.getByTitle(new RegExp(`^${label}`)));
    });
  }
  return result;
}

async function selectAccountView(name: "默认组" | "未入池" | "已归档") {
  const button = screen.getByTitle(new RegExp(`^${name}`));
  if (button.getAttribute("aria-pressed") !== "true") {
    await userEvent.click(button);
  }
  await waitFor(() =>
    expect(screen.getByTitle(new RegExp(`^${name}`))).toHaveAttribute("aria-pressed", "true"),
  );
}

/**
 * 列表/卡片切换现在收在「刷新」下拉里。helper 只负责把菜单打开（已经开着就复用），
 * 点哪一项仍由调用方决定，这样断言「切换后菜单关闭」的用例不会被 helper 抹平。
 */
async function openMoreMenu() {
  const menu = screen.queryByRole("menu", { name: "更多操作" });
  if (!menu) {
    const trigger = await screen.findByRole("button", { name: "更多操作" });
    await waitFor(() => expect(trigger).toBeEnabled());
    await userEvent.click(trigger);
  }
  return screen.getByRole("menu", { name: "更多操作" });
}

async function selectProviderFilter(label: string) {
  await userEvent.click(screen.getByRole("combobox", { name: "账号来源筛选" }));
  await userEvent.click(screen.getByRole("option", { name: label }));
}

async function selectAccountLayout(name: "列表模式" | "卡片模式") {
  await openMoreMenu();
  await userEvent.click(within(screen.getByRole("menu", { name: "更多操作" })).getByRole("menuitemradio", { name }));
}

async function openFormTab(name: "基础" | "请求处理" | "高级" | "代理" | "其他") {
  await userEvent.click(await screen.findByRole("tab", { name }));
}

async function editRequestPipeline(fields: Record<string, unknown> = {}) {
  const api = { ...credentialsFixture[1], config_json: JSON.stringify({
    base_url: "https://api.example.com/v1", interface_format: "openai-responses",
    model_mappings: [], unrelated: "keep", ...fields,
  }) };
  vi.mocked(listRouteCredentials).mockResolvedValue([api]);
  vi.mocked(updateRouteCredential).mockResolvedValue(api);
  renderScreen();
  await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
  await openFormTab("请求处理");
  await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
  await userEvent.click(screen.getByRole("tab", { name: "Request" }));
}

async function saveRequestPipeline() {
  await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
  await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
  const saved = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
  expect(saved.unrelated).toBe("keep");
  expect(saved).not.toHaveProperty("failure_policy");
  const request = (saved.pipeline as PipelineConfig).request;
  return { saved, request, plugin: (id: string) => request.chain.find(item => item.id === `builtin.request.${id}`) };
}

async function openRecoveryPlugin(name: "失败重试" | "账号故障处理" | "流式恢复") {
  await openFormTab("请求处理");
  await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
  await userEvent.click(screen.getByRole("tab", { name: "Responses & errors" }));
  const lane = within(screen.getByRole("region", { name: "Failures & interruptions" }));
  const button = lane.queryByRole("button", { name: `Configure ${name}` });
  if (button) {
    if (button.getAttribute("aria-expanded") !== "true") await userEvent.click(button);
  } else {
    await userEvent.click(lane.getByRole("button", { name: "添加中间件" }));
    await userEvent.click(lane.getByRole("button", { name: `添加 ${name}` }));
  }
}

/**
 * Let a settled 真实生成测试 reach the screen while fake timers are installed.
 *
 * React Query hands cache updates to its subscribers on a zero-delay timer, so
 * awaiting microtasks alone leaves the panel unrendered and the assertion looks
 * like a product bug.
 */
async function flushModelTest() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1);
  });
}

// jsdom has no layout, and the pointer drag reads row geometry to decide where the
// placeholder goes, so the rows under test get their rects handed to them.
function stubRect(
  element: HTMLElement,
  top: number,
  height: number,
  left = 0,
  width = 320,
) {
  element.getBoundingClientRect = () =>
    ({
      top,
      bottom: top + height,
      height,
      left,
      right: left + width,
      width,
      x: left,
      y: top,
      toJSON: () => ({}),
    }) as DOMRect;
}

const ROW_HEIGHT = 40;
const ROW_PITCH = 42;
const CARD_HEIGHT = 90;
const CARD_PITCH = 98;
const CARD_WIDTH = 150;
const CARD_COLUMN_PITCH = 158;

function stubAccountRowGeometry(rows: HTMLElement[]) {
  stubRect(screen.getByTestId("account-workspace-scroll-region"), 0, 600);
  rows.forEach((row, index) => stubRect(row, index * ROW_PITCH, ROW_HEIGHT));
}

// Two cards per grid row, which is what a 320px list area fits.
function stubAccountCardGeometry(cards: HTMLElement[]) {
  stubRect(screen.getByTestId("account-workspace-scroll-region"), 0, 600);
  cards.forEach((card, index) =>
    stubRect(
      card,
      Math.floor(index / 2) * CARD_PITCH,
      CARD_HEIGHT,
      (index % 2) * CARD_COLUMN_PITCH,
      CARD_WIDTH,
    ),
  );
}

function dispatchPointerEvent(
  target: EventTarget,
  type: "pointerdown" | "pointermove" | "pointerup",
  { button = 0, clientX = 0, clientY = 0, pointerId = 1 } = {},
) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperties(event, {
    button: { configurable: true, value: button },
    clientX: { configurable: true, value: clientX },
    clientY: { configurable: true, value: clientY },
    pointerId: { configurable: true, value: pointerId },
  });
  act(() => {
    target.dispatchEvent(event);
  });
}

describe("AccountsScreen", () => {
  it("shows one unified stats strip with model count, success rate, concurrency and TPS", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[1],
      recent_tps_milli: 45_000,
      active_request_count: 3,
      max_concurrency: 5,
      request_count: 20,
      success_count: 19,
      success_rate: 95,
    }]);
    renderScreen();

    const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
    expect(strip).toHaveTextContent("1个模型");
    expect(strip).toHaveTextContent(/成功率\s*95%/);
    expect(strip).toHaveTextContent("3/5并发");
    expect(strip).toHaveTextContent("45.0tok/s");
  });

  it("includes output speed in request details and keeps the detail popover dismissible", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[1],
      recent_tps_milli: 12_500,
      request_count: 4,
      success_count: 3,
      success_rate: 75,
    }]);
    renderScreen();

    const trigger = await screen.findByRole("button", { name: "成功率 75% 详情" });
    await userEvent.hover(trigger);
    const detail = await screen.findByLabelText("请求统计详情");
    expect(detail).toHaveTextContent("输出速度");
    expect(detail).toHaveTextContent("12.5 tok/s");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByLabelText("请求统计详情")).not.toBeInTheDocument());
  });

  it.each(["列表模式", "卡片模式"] as const)(
    "keeps the unified stats interactive in %s despite legacy hidden preferences",
    async (layout) => {
      window.localStorage.setItem(
        ACCOUNT_DISPLAY_PREFERENCES_STORAGE_KEY,
        JSON.stringify({ showModelList: false, showRequestStats: false, showLatencyStats: false }),
      );
      renderScreen();
      if (layout === "卡片模式") await selectAccountLayout(layout);

      const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
      expect(strip.closest("button, p")).toBeNull();
      expect(strip).toHaveTextContent("1个模型");
      expect(strip).toHaveTextContent("0/1并发");
      await userEvent.click(within(strip).getByRole("button", { name: "1个模型" }));
      expect(await screen.findByLabelText("模型映射详情")).toHaveTextContent("gpt-5 → old-upstream");
      await userEvent.keyboard("{Escape}");
      await userEvent.click(within(strip).getByRole("button", { name: "当前并发 0/1，点击修改" }));
      expect(screen.getByRole("dialog", { name: "最大并发数" })).toBeInTheDocument();
    },
  );

  it("replaces legacy model and request display switches with always-visible unified stats", async () => {
    renderScreen();
    await screen.findByTestId("account-stats-strip-cred-api-1");
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.queryByLabelText("显示模型列表")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("显示请求统计")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("显示请求耗时")).not.toBeInTheDocument();
    expect(screen.getByLabelText("显示账号来源")).toBeInTheDocument();
    expect(screen.getByLabelText("显示重置时间")).toBeInTheDocument();
  });

  it("直连首次说明取消时不写入任何客户端", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "启用 Team Account 的直连模式" }));
    const dialog = screen.getByRole("dialog", { name: "启用直连模式" });
    expect(within(dialog).getByText(/精确模式/)).toBeInTheDocument();
    expect(within(dialog).getByText(/其他客户端/)).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "取消" }));
    expect(enableClientDirectMode).not.toHaveBeenCalled();
    expect(localStorage.getItem("ai-switch:direct-mode-notice:v1")).toBeNull();
  });

  it("直连成功后显示绑定账号并记住首次确认", async () => {
    const status = {client_key:"codex",credential_id:"cred-official-1",platform:"codex",credential_kind:"official",status:"active",updated_at:"2026-10-06T00:00:00Z",restart_required:true} as const;
    vi.mocked(enableClientDirectMode).mockImplementation(async () => {
      vi.mocked(getClientDirectModes).mockResolvedValue([status]);
      return status;
    });
    const onOpenClientSetup = vi.fn();
    renderScreen("codex", "out_of_pool", false, createQueryClient(), undefined, onOpenClientSetup);
    await userEvent.click(await screen.findByRole("button", { name: "启用 Team Account 的直连模式" }));
    await userEvent.click(screen.getByRole("button", { name: "确认启用直连" }));
    await waitFor(() => expect(enableClientDirectMode).toHaveBeenCalledWith(
      "cred-official-1",
      "codex",
      "codex",
    ));
    expect(await screen.findByRole("button", { name: "Team Account 直连中，恢复算力池" })).toBeInTheDocument();
    expect(localStorage.getItem("ai-switch:direct-mode-notice:v1")).toBe("accepted");
    expect(screen.getByRole("status")).toHaveTextContent(/重启/);
    await userEvent.click(screen.getByRole("button", { name: "Team Account 直连中，恢复算力池" }));
    // 恢复算力池现在跳到客户端接入页并预选该客户端，写入发生在那里。
    expect(onOpenClientSetup).toHaveBeenCalledWith("codex", "codex");
  });

  it("API 账号可以跨平台选择兼容原生直连客户端并按真实名称提示热加载", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[1]]);
    vi.mocked(getClientDirectTargets).mockResolvedValue([
      { client_key: "grok", client_name: "Grok", platform: "grok", restart_required: true },
      { client_key: "opencode", client_name: "OpenCode", platform: "opencode", restart_required: false },
    ]);
    const status = {
      client_key: "opencode", credential_id: "cred-api-1", platform: "opencode", credential_kind: "api",
      status: "active", updated_at: "2026-10-06T00:00:00Z", restart_required: false,
    } as const;
    vi.mocked(enableClientDirectMode).mockImplementation(async () => {
      vi.mocked(getClientDirectModes).mockResolvedValue([status]);
      return status;
    });
    const onOpenClientSetup = vi.fn();
    renderScreen("grok", "out_of_pool", false, createQueryClient(), undefined, onOpenClientSetup);
    await userEvent.click(await screen.findByRole("button", { name: "启用 API Account 的直连模式" }));
    const dialog = await screen.findByRole("dialog", { name: "启用直连模式" });
    const picker = await within(dialog).findByRole("combobox", { name: "直连客户端" });
    expect(getClientDirectTargets).toHaveBeenCalledWith("cred-api-1");
    await userEvent.selectOptions(picker, "opencode");
    await userEvent.click(within(dialog).getByRole("button", { name: "确认启用直连" }));
    await waitFor(() => expect(enableClientDirectMode).toHaveBeenCalledWith("cred-api-1", "opencode", "opencode"));
    expect(await screen.findByText(/已为 OpenCode 启用直连模式；热加载配置后新会话生效/)).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: "API Account 直连中，恢复算力池" }));
    expect(onOpenClientSetup).toHaveBeenCalledWith("opencode", "opencode");
  });

  it("直连目标读取失败可以重试，无可用目标不能写入", async () => {
    vi.mocked(getClientDirectTargets).mockRejectedValueOnce(new Error("目标读取失败")).mockResolvedValue([]);
    const queryClient = createQueryClient();
    queryClient.setDefaultOptions({ queries: { retry: false } });
    renderScreen("codex", "out_of_pool", false, queryClient);
    await userEvent.click(await screen.findByRole("button", { name: "启用 Team Account 的直连模式" }));
    const dialog = screen.getByRole("dialog", { name: "启用直连模式" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("目标读取失败");
    await userEvent.click(within(dialog).getByRole("button", { name: "重试检查" }));
    expect(await within(dialog).findByText(/没有可用的原生直连客户端/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "确认启用直连" })).toBeDisabled();
    expect(enableClientDirectMode).not.toHaveBeenCalled();
  });

  it("直连失败不记确认状态也不显示直连中", async () => {
    vi.mocked(enableClientDirectMode).mockRejectedValue(new Error("凭据缺少 scopes"));
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "启用 Team Account 的直连模式" }));
    await userEvent.click(screen.getByRole("button", { name: "确认启用直连" }));
    const dialog = screen.getByRole("dialog", { name: "启用直连模式" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/scopes/);
    expect(localStorage.getItem("ai-switch:direct-mode-notice:v1")).toBeNull();
    expect(screen.queryByRole("button", { name: /直连中，恢复算力池/ })).not.toBeInTheDocument();
  });

  it("再次启用直连仍需确认目标客户端", async () => {
    localStorage.setItem("ai-switch:direct-mode-notice:v1","accepted");
    vi.mocked(enableClientDirectMode).mockResolvedValue({client_key:"codex",credential_id:"cred-official-1",platform:"codex",credential_kind:"official",status:"active",updated_at:"2026-10-06T00:00:00Z",restart_required:true});
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "启用 Team Account 的直连模式" }));
    const dialog = await screen.findByRole("dialog", { name: "启用直连模式" });
    expect(await within(dialog).findByText("Codex CLI")).toBeInTheDocument();
    expect(within(dialog).queryByRole("combobox")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "确认启用直连" }));
    await waitFor(() => expect(enableClientDirectMode).toHaveBeenCalledWith("cred-official-1", "codex", "codex"));
    expect(await screen.findByText(/已为 Codex CLI 启用直连模式/)).toBeInTheDocument();
  });

  it("远端界面不提供修改宿主认证的直连按钮", async () => {
    vi.mocked(isDesktop).mockReturnValue(false);
    renderScreen();
    await screen.findByText("Team Account");
    expect(screen.queryByRole("button",{name:"启用 Team Account 的直连模式"})).not.toBeInTheDocument();
    expect(getClientDirectModes).not.toHaveBeenCalled();
    expect(getClientDirectTargets).not.toHaveBeenCalled();
    expect(enableClientDirectMode).not.toHaveBeenCalled();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  beforeEach(() => {
    vi.mocked(getClientDirectModes).mockReset().mockResolvedValue([]);
    vi.mocked(getClientDirectTargets).mockReset().mockResolvedValue([
      { client_key: "codex", client_name: "Codex CLI", platform: "codex", restart_required: true },
    ]);
    vi.mocked(enableClientDirectMode).mockReset();
    window.localStorage.clear();
    vi.mocked(isDesktop).mockReturnValue(true);
    vi.mocked(open).mockReset();
    vi.mocked(openExternal).mockReset();
    vi.mocked(openExternal).mockResolvedValue(undefined);
    vi.mocked(createBatch).mockReset();
    vi.mocked(copyRouteCredential).mockReset();
    vi.mocked(createApiRouteCredential).mockReset();
    vi.mocked(deleteRouteCredential).mockReset();
    vi.mocked(fetchRouteModels).mockReset();
    vi.mocked(getRoutePool).mockReset();
    vi.mocked(getRouteProxyKey).mockReset();
    vi.mocked(getRouteProxyStatus).mockReset();
    vi.mocked(getUsageOverview).mockReset();
    // Default to an empty overview so tests that only switch to the stats view
    // resolve the panel's query instead of leaving it pending.
    vi.mocked(getUsageOverview).mockResolvedValue({
      totals: {
        request_count: 0,
        input_tokens: 0,
        output_tokens: 0,
        cache_write_tokens: 0,
        cache_read_tokens: 0,
        cost_micros: 0,
      },
      rows: [],
      groups: { by_model: [], by_platform: [], by_account: [], by_source: [] },
      series: {
        unit: "day",
        buckets: [],
        by_model: [],
        by_platform: [],
        by_account: [],
        by_source: [],
        undated_request_count: 0,
      },
      row_count: 0,
      page: 1,
      page_size: 20,
      integrity: {
        scanned_file_count: 0,
        truncated: false,
        unpriced_request_count: 0,
        estimated_price_request_count: 0,
        unmatchable_proxy_row_count: 0,
      },
    });
    vi.mocked(importExternalClientAccounts).mockReset();
    vi.mocked(importOfficialRouteCredentialsFromFiles).mockReset();
    vi.mocked(importOfficialRouteCredentialsFromText).mockReset();
    vi.mocked(previewExternalClientImport).mockReset();
    // The panel only reads another app's config when its tab is open, so the
    // default is an empty preview rather than a rejection.
    vi.mocked(previewExternalClientImport).mockResolvedValue(externalPreviewFixture([]));
    vi.mocked(listConfigWriteClients).mockReset();
    vi.mocked(listConfigWriteClients).mockResolvedValue(configWriteClientsFixture);
    vi.mocked(listPlatformCapabilities).mockReset();
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "initial", providers: [], stored_ids: [], warnings: [] });
    vi.mocked(matchAccountProvider).mockResolvedValue({ status: "none", selected: null, candidates: [], reason: "", revision: "initial" });
    vi.mocked(previewAccountProvider).mockReset();
    vi.mocked(applyAccountProvider).mockReset();
    vi.mocked(listBuiltinPlugins).mockReset();
    vi.mocked(listBuiltinPlugins).mockResolvedValue(builtinManifest as BuiltinPluginDescriptor[]);
    vi.mocked(listEnabledPluginPresets).mockReset().mockResolvedValue([]);
    vi.mocked(listPluginPacks).mockReset();
    vi.mocked(listPluginPacks).mockResolvedValue([]);
    vi.mocked(listRouteCredentials).mockReset();
    vi.mocked(listRouteCredentialPage).mockReset();
    vi.mocked(reorderRouteCredentials).mockReset();
    vi.mocked(refreshRouteCredentialQuota).mockReset();
    vi.mocked(refreshRouteCredentialsQuota).mockReset();
    vi.mocked(routePoolTestModel).mockReset();
    vi.mocked(setRouteCredentialRecovery).mockReset();
    vi.mocked(setRouteCredentialModelStatus).mockReset();
    vi.mocked(clearRouteCredentialModelState).mockReset();
    vi.mocked(setRouteCredentialCooldown).mockReset();
    vi.mocked(clearRouteCredentialFailureState).mockReset();
    transportTestState.activityHandler = null;
    transportTestState.statusHandler = null;
    transportTestState.subscribe.mockReset();
    transportTestState.subscribe.mockImplementation(
      async (event: string, handler: (payload: unknown) => void) => {
        if (event === "route-credential-activity") {
          transportTestState.activityHandler = handler;
        }
        if (event === "route-credential-status") {
          transportTestState.statusHandler = handler;
        }
        return () => undefined;
      },
    );
    vi.mocked(setRoutePoolBaselineModels).mockReset();
    vi.mocked(setRoutePoolMembers).mockReset();
    vi.mocked(createRoutePoolGroup).mockReset();
    vi.mocked(updateRoutePoolGroup).mockReset();
    vi.mocked(deleteRoutePoolGroup).mockReset();
    vi.mocked(deleteClaudeBackupGroup).mockReset();
    vi.spyOn(window, "confirm").mockRestore();
    vi.mocked(moveRoutePoolGroupMembers).mockReset();
    vi.mocked(startRouteProxy).mockReset();
    vi.mocked(stopRouteProxy).mockReset();
    vi.mocked(updateRouteCredential).mockReset();
    vi.mocked(writeRouteProxyConfigs).mockReset();
    vi.mocked(routeConfigWriteIsStale).mockReset();
    vi.mocked(routeConfigWriteIsStale).mockResolvedValue(false);
    vi.mocked(recognizeApiKeysFromImageBlob).mockReset();

    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: vi.fn().mockResolvedValue(undefined),
        read: vi.fn().mockResolvedValue([]),
      },
    });

    vi.mocked(open).mockResolvedValue(null);
    const rule = (
      availability: CapabilityAvailability,
      reason_code: string | null = null,
      credential_kinds: string[] = [],
    ): CapabilityRule => ({
      availability,
      reason_code,
      credential_kinds,
      requires_base_url: availability === "partial",
      requires_api_dialect: availability === "partial",
    });
    const supportedCapability = (platform: PlatformId, display_name: string): PlatformCapability => ({
      platform,
      display_name,
      support_level: "supported",
      operations: {
        route_credentials: rule("supported"),
        generic_api_routing: rule("supported"),
        config_write: rule("supported"),
        official_import: rule("supported"),
        official_account_routing: rule("supported"),
        deeplink_import: rule("supported"),
        official_quota:
          platform === "gemini"
            ? rule("unavailable", "capability.quota_unavailable")
            : rule("supported"),
        model_test: rule("supported"),
        terminal_launch: rule("supported"),
        session_resume: rule("supported"),
      },
    });
    const partialCapability = (platform: PlatformId, display_name: string): PlatformCapability => ({
      platform,
      display_name,
      support_level: "partial",
      operations: {
        route_credentials: rule("supported"),
        generic_api_routing: rule("partial", "capability.api_credentials_only", ["api"]),
        // These three have real config-write adapters; what stays unavailable is
        // everything tied to an official vendor account.
        config_write: rule("supported"),
        official_import: rule("unavailable", "capability.official_account_unavailable"),
        official_account_routing: rule("unavailable", "capability.official_account_unavailable"),
        deeplink_import: rule("unavailable", "capability.deeplink_unavailable"),
        official_quota: rule("unavailable", "capability.quota_unavailable"),
        model_test: rule("partial", "capability.api_credentials_only", ["api"]),
        terminal_launch: rule("supported"),
        session_resume: rule("supported"),
      },
    });
    vi.mocked(listPlatformCapabilities).mockResolvedValue([
      supportedCapability("codex", "Codex"),
      supportedCapability("claude", "Claude"),
      supportedCapability("gemini", "Gemini"),
      supportedCapability("grok", "Grok"),
      partialCapability("opencode", "OpenCode"),
      partialCapability("openclaw", "OpenClaw"),
      partialCapability("hermes", "Hermes"),
    ]);
    vi.mocked(createBatch).mockResolvedValue({
      id: "batch-api-1",
      name: "Upstream API 批量",
      source: "api_route_credentials",
      notes: null,
      sort_order: 0,
      created_at: "2026-07-13T00:00:00Z",
      updated_at: "2026-07-13T00:00:00Z",
    });
    vi.mocked(listRouteCredentials).mockResolvedValue(credentialsFixture);
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockReset();
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);
    vi.mocked(refreshRouteCredentialQuota).mockResolvedValue({
      credential: credentialsFixture[0],
      updated: false,
      source: "none",
      message: null,
    });
    vi.mocked(refreshRouteCredentialsQuota).mockResolvedValue([]);
    poolStateByPlatform = new Map<string, string[]>([["codex", []]]);
    vi.mocked(getRoutePool).mockImplementation(async (platform, groupId) => {
      // 统一账号池（G-P8 P4a）：所有对接平台共用同一个 codex 池的分组；
      // platform 只决定客户端对接身份，不再产生各平台独立分组。
      const selectedGroupId = groupId ?? "codex-default";
      const poolIds = poolStateByPlatform.get(platform) ?? [];
      const accountIds =
        selectedGroupId === "codex-out"
          ? ["cred-official-1", "cred-api-1"].filter((id) => !poolIds.includes(id))
          : selectedGroupId === "codex-archived"
            ? []
            : poolIds;
      return {
      platform,
      groups: routePoolGroupsFixture("codex"),
      group_id: selectedGroupId,
      active_group_id: "codex-default",
      account_ids: accountIds,
      model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      stats: statsFixture({
        member_count: accountIds.length,
      }),
      };
    });
    vi.mocked(listRouteCredentialPage).mockImplementation(async (input) => {
      const poolIds = poolStateByPlatform.get(input.platform) ?? [];
      const source = await vi.mocked(listRouteCredentials)(input.platform);
      const scoped = source.filter((credential) => {
        // 与统一池的 getRoutePool mock 一致：视图组是 codex 系统组，
        // 与发起请求的对接平台无关。
        const groupId = input.group_id ?? "";
        if (groupId.endsWith("-out")) {
          return !credential.archived_at && !poolIds.includes(credential.id);
        }
        if (groupId.endsWith("-archived")) {
          return Boolean(credential.archived_at);
        }
        if (groupId) {
          return !credential.archived_at && poolIds.includes(credential.id);
        }
        return input.pool_scope === "in_pool"
          ? !credential.archived_at && poolIds.includes(credential.id)
          : !credential.archived_at && !poolIds.includes(credential.id);
      });
      const filtered = input.filters.length
        ? scoped.filter((credential) => input.filters.includes(credential.batch_id ?? "__single__"))
        : scoped;
      const keyword = (input as typeof input & { keyword?: string | null }).keyword?.trim().toLocaleLowerCase() ?? "";
      const keywordFiltered = keyword
        ? filtered.filter((credential) => [
            credential.display_name,
            credential.email,
            credential.provider,
            credential.batch_name,
          ].some((value) => value?.toLocaleLowerCase().includes(keyword)))
        : filtered;
      return {
        items: keywordFiltered,
        total: keywordFiltered.length,
        page: 1,
        page_count: 1,
        page_size: input.page_size,
        previous_page_account_id: null,
        next_page_account_id: null,
        filter_options: [
          ...Array.from(
            new Map(
              source.map((credential) => [
                credential.batch_id ?? "__single__",
                credential.batch_name ?? "单账号",
              ]),
            ),
          ).map(([key, label]) => ({ key, label })),
        ],
        official_account_count: keywordFiltered.filter((credential) => credential.kind === "official").length,
      };
    });
    vi.mocked(reorderRouteCredentials).mockResolvedValue({
      items: credentialsFixture,
      total: credentialsFixture.length,
      page: 1,
      page_count: 1,
      page_size: 20,
      previous_page_account_id: null,
      next_page_account_id: null,
      filter_options: [],
      official_account_count: 1,
    });
    vi.mocked(getRouteProxyStatus).mockResolvedValue({
      running: false,
      route_access_enabled: false,
      bind_host: "127.0.0.1",
      port: null,
      base_url: null,
    });
    vi.mocked(getRouteProxyKey).mockResolvedValue("sk-ai-switch-codex-key");
    vi.mocked(setRoutePoolMembers).mockImplementation(async (input) => {
      poolStateByPlatform.set(input.platform, [...input.account_ids]);
      return {
        platform: input.platform,
        groups: [],
        group_id: null,
        active_group_id: null,
        account_ids: [...input.account_ids],
        model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
        stats: statsFixture({
          member_count: input.account_ids.length,
          request_count: 1,
          token_count: 4096,
          cost_micros: 2500,
        }),
      };
    });
    vi.mocked(moveRoutePoolGroupMembers).mockImplementation(async (input) => {
      if (input.group_id === `${input.platform}-default`) {
        poolStateByPlatform.set(input.platform, [...input.account_ids]);
      } else {
        const current = poolStateByPlatform.get(input.platform) ?? [];
        poolStateByPlatform.set(
          input.platform,
          current.filter((id) => !input.account_ids.includes(id)),
        );
      }
      return {
        platform: input.platform,
        groups: routePoolGroupsFixture(input.platform),
        group_id: input.group_id,
        active_group_id: `${input.platform}-default`,
        account_ids: [...input.account_ids],
        model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
        stats: statsFixture({
          member_count: input.account_ids.length,
        }),
      };
    });
    vi.mocked(routePoolTestModel).mockResolvedValue(modelTestOutcomeFixture());
    vi.mocked(setRouteCredentialStatuses).mockResolvedValue(undefined);
    vi.mocked(setRouteCredentialRecovery).mockResolvedValue(credentialsFixture[0]);
    vi.mocked(startRouteProxy).mockResolvedValue({
      running: true,
      route_access_enabled: true,
      bind_host: "127.0.0.1",
      port: 43111,
      base_url: "http://127.0.0.1:43111",
    });
    vi.mocked(stopRouteProxy).mockResolvedValue({
      running: false,
      route_access_enabled: false,
      bind_host: "127.0.0.1",
      port: null,
      base_url: null,
    });
    vi.mocked(writeRouteProxyConfigs).mockResolvedValue([
      {
        operation_id: "operation-1",
        snapshot_id: "snapshot-1",
        target_app_id: "target-codex",
        target_key: "codex",
        platform: "codex",
        path: "C:\\Users\\test\\.codex\\config.toml",
        status: "succeeded",
        before_hash: "before-hash",
        after_hash: "after-hash",
        error_code: null,
      },
    ]);
    vi.mocked(importOfficialRouteCredentialsFromText).mockResolvedValue({
      imported: [credentialsFixture[0]],
      failed: [],
    });
    vi.mocked(importOfficialRouteCredentialsFromFiles).mockResolvedValue({
      imported: [credentialsFixture[0]],
      failed: [],
    });
    vi.mocked(createApiRouteCredential).mockResolvedValue(credentialsFixture[1]);
    vi.mocked(copyRouteCredential).mockImplementation(async (id: string) => {
      const source = credentialsFixture.find((item) => item.id === id) ?? credentialsFixture[0];
      return {
        ...source,
        id: `${source.id}-copy`,
        display_name: `${source.display_name} 2026-07-25`,
      };
    });
    vi.mocked(updateRouteCredential).mockResolvedValue({
      ...credentialsFixture[0],
      display_name: "Updated Team Account",
    });
    vi.mocked(deleteRouteCredential).mockResolvedValue(undefined);
    vi.mocked(fetchRouteModels).mockResolvedValue([
      { id: "gpt-4o", owned_by: "openai" },
      { id: "gpt-5", owned_by: "openai" },
    ]);
  });

  it("shows the native account-load diagnosis and retries without reporting an empty list", async () => {
    const queryClient = createQueryClient();
    queryClient.setDefaultOptions({ queries: { retry: false } });
    vi.mocked(listRouteCredentialPage).mockRejectedValue({
      code: "NATIVE_COMMAND_RETIRED",
      message: "账号命令未注册",
      details: "list_route_credential_page is unavailable in the loaded native module",
      recoverable: true,
    });
    renderScreen("codex", "in_pool", false, queryClient);

    const alert = await screen.findByRole("alert", { name: "账号加载失败" });
    expect(alert).toHaveTextContent("账号命令未注册");
    expect(alert).toHaveTextContent("NATIVE_COMMAND_RETIRED");
    await userEvent.click(within(alert).getByText("诊断详情"));
    expect(alert).toHaveTextContent("list_route_credential_page is unavailable");
    expect(screen.queryByTestId("account-empty-state")).not.toBeInTheDocument();

    vi.mocked(listRouteCredentialPage).mockResolvedValue({
      items: [credentialsFixture[1]], total: 1, page: 1, page_count: 1, page_size: 20,
      previous_page_account_id: null, next_page_account_id: null,
      filter_options: [], official_account_count: 0,
    });
    await waitFor(() => expect(screen.getByRole("button", { name: "重试加载账号" })).toBeEnabled());
    const retry = screen.getByRole("button", { name: "重试加载账号" });
    await userEvent.click(retry);
    expect(await screen.findByText("API Account")).toBeInTheDocument();
    expect(screen.queryByRole("alert", { name: "账号加载失败" })).not.toBeInTheDocument();
  });

  it("keeps gateway and client controls out of the supplier workspace without polling them", async () => {
    renderScreen();
    await screen.findByText("API Account");
    expect(screen.queryByTestId("pool-status-strip")).not.toBeInTheDocument();
    for (const label of ["启用算力池路由接入", "写入路由配置文件", "实时路由", "打开算力池测试菜单", "真实生成测试算力池路由"]) {
      expect(screen.queryByLabelText(label)).not.toBeInTheDocument();
    }
    expect(getRouteProxyStatus).not.toHaveBeenCalled();
    expect(routeConfigWriteIsStale).not.toHaveBeenCalled();
    expect(screen.getByLabelText("测试 API Account")).toBeEnabled();
  });

  it.each([
    { segment: "image" as const, title: "图片接入信息", capability: "image.generate", endpoints: [
      ["图片端点", "http://127.0.0.1:43111/v1/images/generations"],
      ["图片编辑端点", "http://127.0.0.1:43111/v1/images/edits"],
    ] },
    { segment: "video" as const, title: "视频接入信息", capability: "video.generate", endpoints: [
      ["视频生成端点", "http://127.0.0.1:43111/v1/video/generations"],
      ["视频任务端点", "http://127.0.0.1:43111/v1/videos"],
    ] },
    { segment: "audio" as const, title: "音频接入信息", capability: "audio.generate", endpoints: [
      ["语音生成端点", "http://127.0.0.1:43111/v1/audio/speech"],
      ["音频转录端点", "http://127.0.0.1:43111/v1/audio/transcriptions"],
      ["音频翻译端点", "http://127.0.0.1:43111/v1/audio/translations"],
    ] },
  ])("keeps $segment endpoint access and accounts in one shell without text-only actions", async ({ segment, title, capability, endpoints }) => {
    vi.mocked(getRouteProxyStatus).mockResolvedValue({
      running: true, route_access_enabled: true, bind_host: "127.0.0.1",
      port: 43111, base_url: "http://127.0.0.1:43111/v1/",
    });
    vi.mocked(routeConfigWriteIsStale).mockResolvedValue(true);
    const account = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({ base_url: "https://api.example.com/v1", interface_format: "openai", model_mappings: [
        { from: "media-model", to: "media-model", capabilities: [capability] },
      ] }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([account]);
    poolStateByPlatform.set("codex", [account.id]);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN">
      <CodexChannelsScreen modality={segment} hideSegmentTabs />
    </I18nProvider></QueryClientProvider>);

    const panel = await screen.findByRole("region", { name: title });
    for (const [label, endpoint] of endpoints) {
      await waitFor(() => expect(within(panel).getByLabelText(label)).toHaveValue(endpoint));
    }
    const key = within(panel).getByLabelText("渠道密钥");
    await waitFor(() => expect(key).toHaveValue("sk-ai-switch-codex-key"));
    expect(key).toHaveAttribute("type", "password");
    await userEvent.click(within(panel).getByLabelText("显示 渠道密钥"));
    expect(key).toHaveAttribute("type", "text");
    await userEvent.click(within(panel).getByLabelText("复制 渠道密钥"));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith("sk-ai-switch-codex-key");
    expect(await screen.findByRole("button", { name: "编辑 API Account" })).toBeInTheDocument();
    expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ capability, kind: "api" }));

    const workspace = screen.getByTestId("account-workspace");
    expect(panel.parentElement).toBe(workspace);
    expect(screen.getByTestId("account-workspace-toolbar").nextElementSibling).toBe(panel);
    expect(panel.nextElementSibling).toBe(screen.getByTestId("account-workspace-scroll-region"));
    expect(workspace.lastElementChild).toBe(screen.getByTestId("account-workspace-status-bar"));
    expect(within(screen.getByTestId("account-workspace-scroll-region")).queryByRole("region", { name: title })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "打开生图工作台" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("写入路由配置文件")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "配置 Codex 基线模型" })).not.toBeInTheDocument();
    expect(screen.queryByText("配置已变更，需重新写入")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("真实生成测试算力池路由")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("测试 API Account")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("启用 API Account 的直连模式")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("打开算力池测试菜单")).not.toBeInTheDocument();
    expect(routeConfigWriteIsStale).not.toHaveBeenCalled();
    expect(routePoolTestModel).not.toHaveBeenCalled();
  });

  it("shows stopped media endpoints at the default port without claiming they are ready", async () => {
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN">
      <AccountsScreen platform="codex" capabilityFilter="image.generate" />
    </I18nProvider></QueryClientProvider>);
    const panel = await screen.findByRole("region", { name: "图片接入信息" });
    expect(within(panel).getByLabelText("图片端点")).toHaveValue("http://127.0.0.1:43111/v1/images/generations");
    await waitFor(() => expect(within(panel).getByRole("status")).toHaveTextContent(/未启动/));
    expect(within(panel).getByRole("status")).toHaveTextContent(/默认地址/);
  });

  it("keeps vector access explicitly unavailable without an embeddings endpoint or account list", async () => {
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN">
      <CodexChannelsScreen modality="vector" hideSegmentTabs />
    </I18nProvider></QueryClientProvider>);
    const panel = await screen.findByRole("region", { name: "向量接入信息" });
    expect(within(panel).getByText(/尚未开放/)).toBeInTheDocument();
    await waitFor(() => expect(within(panel).getByLabelText("渠道密钥")).toHaveValue("sk-ai-switch-codex-key"));
    expect(screen.queryByLabelText(/向量.*端点/)).not.toBeInTheDocument();
    expect(screen.queryByTestId("account-list")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("写入路由配置文件")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("配置 Codex 基线模型")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("真实生成测试算力池路由")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("打开算力池测试菜单")).not.toBeInTheDocument();
    expect(listRouteCredentialPage).not.toHaveBeenCalled();
    expect(routePoolTestModel).not.toHaveBeenCalled();
  });

  it.each([
    { name: "general", capability: undefined },
    { name: "image", capability: "image.generate" },
    { name: "video", capability: "video.generate" },
    { name: "audio", capability: "audio.generate" },
  ])("keeps only filters and list actions in the $name supplier toolbar", async ({ capability }) => {
    renderScreen("codex", "in_pool", false, createQueryClient(), capability);
    const toolbar = screen.getByTestId("account-workspace-toolbar");
    const listActions = within(toolbar).getByRole("group", { name: "账号列表操作" });
    expect(screen.queryByTestId("pool-status-strip")).not.toBeInTheDocument();
    expect(within(toolbar).queryByRole("group", { name: "算力池操作" })).not.toBeInTheDocument();
    expect(toolbar.firstElementChild).toBe(within(toolbar).getByRole("group", { name: "账号筛选条件" }));
    expect(toolbar.lastElementChild).toBe(listActions);
    expect(within(listActions).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
      "搜索账号", "刷新账号列表", "更多操作", "新增账号",
    ]);
    expect(within(listActions).getByRole("button", { name: "新增账号" })).toHaveTextContent("新增");
    expect(within(listActions).getByRole("button", { name: "刷新账号列表" })).toBeInTheDocument();
    expect(within(screen.getByTestId("account-workspace-scroll-region")).queryByRole("button", { name: "新增账号" })).not.toBeInTheDocument();
    expect(within(toolbar).queryByRole("button", { name: "配置 Codex 基线模型" })).not.toBeInTheDocument();
    // 展示模式收进了更多菜单，工具栏上不再单摆切换按钮。
    expect(within(listActions).queryByRole("button", { name: "列表模式" })).not.toBeInTheDocument();

    await userEvent.click(within(listActions).getByRole("button", { name: "更多操作" }));
    expect(within(listActions).getByRole("menu", { name: "更多操作" })).toBeInTheDocument();
    await userEvent.click(within(listActions).getByRole("menuitemradio", { name: "卡片模式" }));
    expect(screen.getByTestId("account-list")).toHaveAttribute("data-account-layout", "card");
    await userEvent.click(within(listActions).getByRole("button", { name: "新增账号" }));
    expect(await screen.findByRole("heading", { name: "新增账号" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "关闭新增账号" }));
    expect(screen.queryByRole("heading", { name: "新增账号" })).not.toBeInTheDocument();
    await waitFor(() => expect(within(listActions).getByRole("button", { name: "更多操作" })).toBeEnabled());
    await userEvent.click(within(listActions).getByRole("button", { name: "更多操作" }));
    expect(within(listActions).getByRole("menu", { name: "更多操作" })).toBeInTheDocument();
  });

  it("renders route credentials under the selected first-level agent tab and toggles pool membership", async () => {
    renderScreen();

    expect(await screen.findByRole("group", { name: "账号筛选条件" })).toBeInTheDocument();
    const workspace = screen.getByTestId("account-workspace");
    const scrollRegion = screen.getByTestId("account-workspace-scroll-region");
    expect(workspace.children).toHaveLength(3);
    expect(scrollRegion.parentElement).toBe(workspace);
    expect(workspace).toHaveClass("bg-transparent");
    expect(scrollRegion).toHaveClass("bg-transparent");
    expect(screen.queryByTestId("pool-status-strip")).not.toBeInTheDocument();
    expect(screen.getByTestId("account-workspace-toolbar")).toContainElement(screen.getByRole("group", { name: "账号筛选条件" }));
    expect(screen.queryByTestId("workspace-toolbar-leading")).not.toBeInTheDocument();
    expect(screen.getByLabelText("刷新账号列表")).toBeInTheDocument();
    expect(screen.queryByRole("menu", { name: "更多操作" })).not.toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "更多操作" })).toBeEnabled());
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: "更多操作" }));
    });
    expect(screen.getByRole("button", { name: "更多操作" })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("menu", { name: "更多操作" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "刷新账号列表" })).toBeInTheDocument();
    expect(screen.getByText("刷新账号额度")).toBeInTheDocument();
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: "更多操作" }));
    });
    expect(screen.queryByLabelText("Codex 已支持")).not.toBeInTheDocument();
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    expect(screen.getByText("API Account")).toBeInTheDocument();
    // The API credential derives a clickable domain link from its base_url.
    const openLinkButton = screen.getByLabelText("打开 api.example.com");
    expect(openLinkButton).toHaveAttribute("title", "https://api.example.com");
    // Kept out of the way until the row is hovered, but reachable by keyboard —
    // opacity rather than `hidden` is what preserves that.
    expect(openLinkButton).toHaveClass(
      "opacity-0",
      "group-hover/name:opacity-100",
      "focus-visible:opacity-100",
    );
    // The hover-only link belongs to the same fixed-width name column, so API
    // and official credentials leave their badges at the same horizontal offset.
    expect(openLinkButton.parentElement).toHaveClass("basis-64");
    expect(openLinkButton.previousElementSibling).toHaveClass("min-w-0", "flex-1", "truncate");
    // The desktop webview swallows `window.open`, so the link has to go through
    // the opener adapter instead.
    await userEvent.click(openLinkButton);
    expect(openExternal).toHaveBeenCalledWith("https://api.example.com");
    expect(screen.queryByText("算力中心")).not.toBeInTheDocument();
    const officialStats = screen.getByTestId("account-stats-strip-cred-official-1");
    expect(officialStats).toHaveTextContent("成功率 66.7%");
    expect(screen.getByTestId("account-stats-strip-cred-api-1")).toHaveTextContent("成功率 -");
    await userEvent.click(within(officialStats).getByRole("button", { name: "成功率 66.7% 详情" }));
    const detail = screen.getByLabelText("请求统计详情");
    expect(detail.querySelector("dl")).toHaveTextContent("请求3成功 / 失败2 / 1");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByText("team@example.com ·", { exact: false })).not.toBeInTheDocument();
    expect(screen.getAllByText("P3-")).toHaveLength(2);
    expect(screen.queryByText("并发 1")).not.toBeInTheDocument();

    expect(screen.queryByLabelText("导出选中账号")).not.toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "账号批量操作" })).getByLabelText("导出选中账号")).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "账号列表操作" })).queryByLabelText("导出选中账号")).not.toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-default");

    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenCalledWith({
        platform: "codex",
        group_id: "codex-default",
        account_ids: ["cred-official-1"],
      }),
    );
    expect(screen.getByTitle(/^默认组/)).toBeInTheDocument();
  });

  it("customizes account badges while the unified stats remain visible", async () => {
    renderScreen();
    await screen.findByText("Team Account");
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.getByRole("group", { name: "显示内容自定义" })).toBeInTheDocument();
    const accountType = screen.getByLabelText("显示账号类型（API/Token）");
    const provider = screen.getByLabelText("显示账号来源");
    expect(accountType).not.toBeChecked();
    expect(provider).not.toBeChecked();
    expect(screen.getByLabelText("显示API Key 用户组名")).not.toBeChecked();
    await userEvent.click(accountType);
    await userEvent.click(provider);
    expect(screen.getByText("Token")).toBeInTheDocument();
    expect(within(screen.getByLabelText("放置在 API Account 前")).getByText("API")).toBeInTheDocument();
    expect(screen.getByTestId("account-stats-strip-cred-official-1")).toHaveTextContent("成功率 66.7%");
    expect(JSON.parse(window.localStorage.getItem(ACCOUNT_DISPLAY_PREFERENCES_STORAGE_KEY)!)).toMatchObject({
      showProvider: true, showAccountType: true,
    });
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.getByLabelText("显示账号类型（API/Token）")).toBeChecked();
    expect(screen.getByLabelText("显示账号来源")).toBeChecked();
  });

  it("uses the red status treatment for paused accounts", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "paused",
      },
    ]);

    renderScreen();

    const pausedStatus = await screen.findByText("暂停");
    expect(pausedStatus).toHaveClass("bg-red-50", "text-red-800");
    // 徽章行里没有一个 tag 带描边，暂停也不例外。
    expect(pausedStatus.className).not.toMatch(/\bring-/);
  });

  it("switches to the imported account pool scope and consumes the focus nonce", async () => {
    const onPoolScopeFocusConsumed = vi.fn();
    render(
      <QueryClientProvider client={createQueryClient()}>
        <AccountsScreen
          onPoolScopeFocusConsumed={onPoolScopeFocusConsumed}
          platform="codex"
          poolScopeFocus={{ platform: "codex", scope: "in_pool", nonce: 42 }}
        />
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(onPoolScopeFocusConsumed).toHaveBeenCalledWith(42);
      expect(screen.getByTitle(/^默认组/)).toHaveAttribute(
        "aria-pressed",
        "true",
      );
    });
  });

  it("batch updates selected account statuses and clears the selection", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.click(screen.getByLabelText("选择 API Account"));
    await userEvent.selectOptions(screen.getByLabelText("批量设置状态"), "paused");
    await userEvent.click(screen.getByLabelText("应用批量状态"));

    await waitFor(() =>
      expect(setRouteCredentialStatuses).toHaveBeenCalledWith(
        ["cred-official-1", "cred-api-1"],
        "paused",
      ),
    );
    expect(screen.queryByText("已选 2 个账号")).not.toBeInTheDocument();
  });

  it("keeps the account selection and shows an error when batch status update fails", async () => {
    vi.mocked(setRouteCredentialStatuses).mockRejectedValueOnce(
      new Error("批量设置状态失败"),
    );
    renderScreen();

    await screen.findByText("Team Account");
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("批量设置状态"), "paused");
    await userEvent.click(screen.getByLabelText("应用批量状态"));

    expect(await screen.findByText("批量设置状态失败")).toBeInTheDocument();
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
  });

  it("updates the account activity indicator from transport events", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        max_concurrency: 2,
      },
      credentialsFixture[1],
    ]);
    renderScreen();

    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    expect(screen.getAllByText("P3-")).toHaveLength(2);
    expect(screen.queryByText("并发 2")).not.toBeInTheDocument();
    expect(screen.queryByTestId("credential-activity-cred-official-1")).not.toBeInTheDocument();
    await waitFor(() => expect(transportTestState.activityHandler).toBeTruthy());

    const event: RouteCredentialActivityEvent = {
      platform: "codex",
      credential_id: "cred-official-1",
      active_request_count: 1,
      max_concurrency: 2,
    };
    act(() => {
      transportTestState.activityHandler?.(event);
    });
    expect(await screen.findByLabelText("正在处理请求，当前 1/2")).toBeInTheDocument();

    act(() => {
      transportTestState.activityHandler?.({
        ...event,
        active_request_count: 0,
      });
    });
    await waitFor(() =>
      expect(screen.queryByTestId("credential-activity-cred-official-1")).not.toBeInTheDocument(),
    );
  });

  it("edits the route priority through the P(N) prefix without opening the drawer", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await userEvent.click(screen.getByTestId("credential-priority-cred-official-1"));

    const dialog = await screen.findByRole("dialog", { name: "路由优先级" });
    expect(within(dialog).getByText("Team Account")).toBeInTheDocument();
    // 抽屉没被打开：快捷编辑只带这一个字段。
    expect(screen.queryByLabelText("编辑账号名称")).not.toBeInTheDocument();

    const select = within(dialog).getByLabelText("快捷编辑路由优先级") as HTMLSelectElement;
    expect(select.value).toBe("3");
    await userEvent.selectOptions(select, "1");
    await userEvent.click(within(dialog).getByRole("button", { name: "保存" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const [id, payload] = vi.mocked(updateRouteCredential).mock.calls[0];
    expect(id).toBe("cred-official-1");
    expect(payload.route_priority).toBe(1);
    // 其余字段照抄，免得快捷编辑顺手清空了账号的其他配置。
    expect(payload).toMatchObject({
      display_name: "Team Account",
      email: "team@example.com",
      status: "ok",
      max_concurrency: 1,
      secret_payload_json: credentialsFixture[0].secret_payload_json,
      config_json: credentialsFixture[0].config_json,
      preview_json: credentialsFixture[0].preview_json,
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "路由优先级" })).not.toBeInTheDocument(),
    );
  });

  it("edits the max concurrency through the live counter and rejects a value below 1", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], active_request_count: 1, max_concurrency: 2 },
    ]);
    renderScreen();

    await screen.findByText("Team Account");
    await userEvent.click(screen.getByTestId("credential-activity-cred-official-1"));

    const dialog = await screen.findByRole("dialog", { name: "最大并发数" });
    const field = within(dialog).getByLabelText("快捷编辑最大并发数") as HTMLInputElement;
    expect(field.value).toBe("2");

    // 校验在前端就拦下来，不白跑一次 IPC。
    fireEvent.change(field, { target: { value: "0" } });
    await userEvent.click(within(dialog).getByRole("button", { name: "保存" }));
    expect(await screen.findByText("最大并发数必须是大于等于 1 的整数")).toBeInTheDocument();
    expect(updateRouteCredential).not.toHaveBeenCalled();

    fireEvent.change(field, { target: { value: "5" } });
    await userEvent.click(within(dialog).getByRole("button", { name: "保存" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const [id, payload] = vi.mocked(updateRouteCredential).mock.calls[0];
    expect(id).toBe("cred-official-1");
    expect(payload.max_concurrency).toBe(5);
    expect(payload.route_priority).toBe(3);
  });

  it("keeps the quick edit open and shows why when saving the priority fails", async () => {
    vi.mocked(updateRouteCredential).mockRejectedValueOnce(new Error("优先级保存失败"));
    renderScreen();

    await screen.findByText("Team Account");
    await userEvent.click(screen.getByTestId("credential-priority-cred-api-1"));

    const dialog = await screen.findByRole("dialog", { name: "路由优先级" });
    await userEvent.selectOptions(
      within(dialog).getByLabelText("快捷编辑路由优先级"),
      "5",
    );
    await userEvent.click(within(dialog).getByRole("button", { name: "保存" }));

    expect(await screen.findByText("优先级保存失败")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "路由优先级" })).toBeInTheDocument();
  });

  it("refreshes account and pool caches after a route credential status event", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await waitFor(() => expect(transportTestState.statusHandler).not.toBeNull());
    const pageCallCount = vi.mocked(listRouteCredentialPage).mock.calls.length;
    const allCredentialsCallCount = vi.mocked(listRouteCredentials).mock.calls.length;
    const poolCallCount = vi.mocked(getRoutePool).mock.calls.length;

    act(() => {
      transportTestState.statusHandler?.({
        platform: "codex",
        credential_id: "cred-official-1",
      });
    });

    await waitFor(() => {
      expect(vi.mocked(listRouteCredentialPage).mock.calls.length).toBeGreaterThan(pageCallCount);
      expect(vi.mocked(listRouteCredentials).mock.calls.length).toBeGreaterThan(allCredentialsCallCount);
      expect(vi.mocked(getRoutePool).mock.calls.length).toBeGreaterThan(poolCallCount);
    });
  });

  it("shows all account model mappings through the unified model count", async () => {
    const account = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [
          { from: "gpt-5.6-sol", to: "sol-upstream" },
          { from: "gpt-5.6-terra", to: "terra-upstream" },
          { from: "gpt-5.6-luna", to: "luna-upstream" },
          { from: "gpt-5.5", to: "gpt-5.5-upstream" },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([account]);

    renderScreen();

    const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
    await userEvent.click(within(strip).getByRole("button", { name: "4个模型" }));
    const detail = screen.getByLabelText("模型映射详情");
    for (const mapping of ["gpt-5.6-sol → sol-upstream", "gpt-5.6-terra → terra-upstream", "gpt-5.6-luna → luna-upstream", "gpt-5.5 → gpt-5.5-upstream"]) {
      expect(within(detail).getByText(mapping)).toBeInTheDocument();
    }
  });

  it("keeps filters without duplicate controls when the sidebar is collapsed", async () => {
    renderScreen("codex", "out_of_pool", true);
    await screen.findByRole("group", { name: "账号筛选条件" });
    expect(screen.queryByTestId("workspace-toolbar-leading")).not.toBeInTheDocument();
    expect(screen.queryByTestId("pool-status-strip")).not.toBeInTheDocument();
  });

  it("reorders accounts when a dragged handle is released over the placeholder slot", async () => {
    renderScreen();

    const dragHandle = await screen.findByLabelText("拖动 Team Account");
    const firstRow = screen.getByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    stubAccountRowGeometry([firstRow, secondRow]);

    dispatchPointerEvent(dragHandle, "pointerdown", { clientY: 20 });
    dispatchPointerEvent(document, "pointermove", { clientY: 70 });

    expect(dragHandle).toHaveAttribute("aria-grabbed", "true");
    expect(firstRow.style.position).toBe("fixed");
    // The placeholder marks the slot the row lands in, below the row it passed.
    const placeholder = screen.getByTestId("account-drop-placeholder");
    expect(placeholder.previousElementSibling).toBe(secondRow);

    dispatchPointerEvent(document, "pointerup", { clientY: 70 });

    await waitFor(() =>
      expect(reorderRouteCredentials).toHaveBeenCalledWith({
        platform: "codex",
        moved_account_id: "cred-official-1",
        group_id: "codex-out",
        keyword: null,
        previous_account_id: "cred-api-1",
        next_account_id: null,
        filters: [],
        pool_scope: "out_of_pool",
        page_size: 20,
        // 拖拽排序要回同一批账号，所以能力过滤跟着走（这里没有过滤，故为 null）
        capability: null,
        kind: null,
        provider: null,
      }),
    );
    expect(screen.queryByTestId("account-drop-placeholder")).not.toBeInTheDocument();
    expect(firstRow.style.position).toBe("");
  });

  it("moves the last account to the front when dragged over the first row", async () => {
    renderScreen();

    const dragHandle = await screen.findByLabelText("拖动 API Account");
    const firstRow = screen.getByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    stubAccountRowGeometry([firstRow, secondRow]);

    dispatchPointerEvent(dragHandle, "pointerdown", { clientY: 60 });
    dispatchPointerEvent(document, "pointermove", { clientY: 8 });

    const placeholder = screen.getByTestId("account-drop-placeholder");
    expect(placeholder.nextElementSibling).toBe(firstRow);

    dispatchPointerEvent(document, "pointerup", { clientY: 8 });

    await waitFor(() =>
      expect(reorderRouteCredentials).toHaveBeenCalledWith({
        platform: "codex",
        moved_account_id: "cred-api-1",
        group_id: "codex-out",
        keyword: null,
        previous_account_id: null,
        next_account_id: "cred-official-1",
        filters: [],
        pool_scope: "out_of_pool",
        page_size: 20,
        // 拖拽排序要回同一批账号，所以能力过滤跟着走（这里没有过滤，故为 null）
        capability: null,
        kind: null,
        provider: null,
      }),
    );
  });

  it("reports a rejected reorder instead of silently snapping the row back", async () => {
    vi.mocked(reorderRouteCredentials).mockRejectedValueOnce({
      code: "validation.route_credential_reorder",
      message: "Route credential neighbors are not adjacent",
    });
    renderScreen();

    const dragHandle = await screen.findByLabelText("拖动 API Account");
    stubAccountRowGeometry([
      screen.getByLabelText("放置在 Team Account 前"),
      screen.getByLabelText("放置在 API Account 前"),
    ]);

    dispatchPointerEvent(dragHandle, "pointerdown", { clientY: 60 });
    dispatchPointerEvent(document, "pointermove", { clientY: 8 });
    dispatchPointerEvent(document, "pointerup", { clientY: 8 });

    expect(
      await screen.findByText("Route credential neighbors are not adjacent"),
    ).toHaveAttribute("role", "alert");
  });

  it("leaves the order alone when a drag is released where it started", async () => {
    renderScreen();

    const dragHandle = await screen.findByLabelText("拖动 API Account");
    stubAccountRowGeometry([
      screen.getByLabelText("放置在 Team Account 前"),
      screen.getByLabelText("放置在 API Account 前"),
    ]);

    dispatchPointerEvent(dragHandle, "pointerdown", { clientY: 60 });
    dispatchPointerEvent(document, "pointermove", { clientY: 52 });
    dispatchPointerEvent(document, "pointerup", { clientY: 52 });

    expect(reorderRouteCredentials).not.toHaveBeenCalled();
  });

  it("switches the account list to cards and remembers the choice", async () => {
    const { unmount } = renderScreen();

    await screen.findByText("Team Account");
    expect(screen.getByTestId("account-list")).toHaveAttribute("data-account-layout", "list");
    expect(
      within(await openMoreMenu()).getByRole("menuitemradio", { name: "列表模式" }),
    ).toHaveAttribute("aria-checked", "true");

    await selectAccountLayout("卡片模式");

    const list = screen.getByTestId("account-list");
    expect(list).toHaveAttribute("data-account-layout", "card");
    expect(list).toHaveClass(
      "grid",
      "grid-cols-[repeat(auto-fill,minmax(min(272px,100%),1fr))]",
    );
    expect(screen.getByTestId("account-card-cred-official-1")).toBeInTheDocument();
    expect(window.localStorage.getItem(ACCOUNT_LIST_LAYOUT_STORAGE_KEY)).toBe("card");

    unmount();
    renderScreen();

    expect(await screen.findByTestId("account-card-cred-api-1")).toBeInTheDocument();
    expect(
      within(await openMoreMenu()).getByRole("menuitemradio", { name: "卡片模式" }),
    ).toHaveAttribute("aria-checked", "true");
  });

  it("keeps card backgrounds neutral regardless of account status", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], status: "warning" },
      { ...credentialsFixture[1], status: "error" },
    ]);
    renderScreen();

    await screen.findByText("Team Account");
    await selectAccountLayout("卡片模式");

    expect(screen.getByTestId("account-card-cred-official-1")).toHaveClass("bg-white");
    expect(screen.getByTestId("account-card-cred-official-1")).not.toHaveClass("bg-amber-50/50");
    expect(screen.getByTestId("account-card-cred-api-1")).toHaveClass("bg-white");
    expect(screen.getByTestId("account-card-cred-api-1")).not.toHaveClass("bg-red-50/50");
  });

  it("raises a card above following cards while its action menu is open", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await selectAccountLayout("卡片模式");

    const card = screen.getByTestId("account-card-cred-official-1");
    expect(card).not.toHaveClass("z-50");

    await userEvent.click(within(card).getByLabelText("更多操作 Team Account"));

    expect(card).toHaveClass("relative", "z-50");

    await userEvent.keyboard("{Escape}");

    expect(card).not.toHaveClass("z-50");
  });

  it("keeps every account detail on a card and folds the row actions into its menu", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await selectAccountLayout("卡片模式");

    const card = screen.getByTestId("account-card-cred-official-1");
    expect(card).toHaveTextContent("P3-");
    expect(card).toHaveTextContent("Team Account");
    expect(within(card).queryByText("官方")).not.toBeInTheDocument();
    expect(within(card).queryByText("Token")).not.toBeInTheDocument();
    expect(within(card).getByText("正常")).toBeInTheDocument();
    expect(card).toHaveTextContent("成功率 66.7%");
    await userEvent.click(within(card).getByRole("button", { name: "成功率 66.7% 详情" }));
    expect(screen.getByLabelText("请求统计详情").querySelector("dl")).toHaveTextContent("请求3成功 / 失败2 / 1");
    await userEvent.keyboard("{Escape}");
    expect(within(card).getByLabelText("选择 Team Account")).toBeInTheDocument();
    expect(within(card).getByLabelText("拖动 Team Account")).toBeInTheDocument();

    expect(screen.queryByRole("button", { name: "编辑 Team Account" })).not.toBeInTheDocument();
    await userEvent.click(within(card).getByLabelText("更多操作 Team Account"));
    expect(
      within(card).getByRole("menuitem", { name: "编辑 Team Account" }),
    ).toBeInTheDocument();
  });

  it("shows request durations in stats details without a display switch", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], last_duration_ms: 2_480, avg_recent_duration_ms: 1_910.4 },
    ]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "成功率 66.7% 详情" }));
    const detail = screen.getByLabelText("请求统计详情");
    expect(within(detail).getByText("最近耗时").nextElementSibling).toHaveTextContent("2.5s");
    expect(within(detail).getByText("平均耗时").nextElementSibling).toHaveTextContent("1.9s");
  });

  it("places reset time after unified stats and lets the refresh menu hide it", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], reset_primary: "2026-09-07T12:00:00Z", last_duration_ms: 384 },
    ]);
    renderScreen();
    const row = await screen.findByLabelText("放置在 Team Account 前");
    const strip = within(row).getByTestId("account-stats-strip-cred-official-1");
    const reset = within(row).getByTestId("account-reset-time-cred-official-1");
    expect(strip.compareDocumentPosition(reset) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    const toggle = screen.getByLabelText("显示重置时间");
    expect(toggle).toBeChecked();
    await userEvent.click(toggle);
    expect(within(row).queryByTestId("account-reset-time-cred-official-1")).not.toBeInTheDocument();
  });

  it("keeps reset time after unified stats in card footer", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], reset_primary: "2026-09-07T12:00:00Z", last_duration_ms: 384 },
    ]);
    renderScreen();
    await selectAccountLayout("卡片模式");
    const footer = await screen.findByTestId("account-card-footer-cred-official-1");
    const strip = within(footer).getByTestId("account-stats-strip-cred-official-1");
    const reset = within(footer).getByTestId("account-reset-time-cred-official-1");
    expect(strip.compareDocumentPosition(reset) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("explicitly shows unavailable provider quota without inventing zero", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[0], provider: "gemini", quota_updated_at: "2026-11-30T12:00:00Z",
      config_json: JSON.stringify({ quota_provider: "gemini", quota_windows: [], quota_message: "未返回项目标识，请先在官方 CLI 完成初始化" }),
    }]);
    renderScreen();
    const notice = await screen.findByTestId("account-quota-unavailable-cred-official-1");
    expect(notice).toHaveTextContent("额度暂未提供");
    expect(notice).toHaveAttribute("title", "未返回项目标识，请先在官方 CLI 完成初始化");
    expect(screen.queryByText(/5H额度 0|周额度 0/)).not.toBeInTheDocument();
  });

  it("shows separate provider quota resets and last refresh time", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[0], provider: "claude", primary_remain: 15, weekly_remain: 60,
      reset_primary: "2026-12-01T01:00:00Z", reset_weekly: "2026-12-06T00:00:00Z",
      quota_updated_at: "2026-11-30T12:00:00Z",
    }]);
    renderScreen();
    const resets = await screen.findByTestId("account-reset-time-cred-official-1");
    expect(resets).toHaveTextContent("5H重置 2026-12-01T01:00:00Z");
    expect(resets).toHaveTextContent("周额度重置 2026-12-06T00:00:00Z");
    expect(resets).not.toHaveTextContent("2026-11-30T12:00:00Z");
    expect(screen.getByTestId("account-quota-updated-cred-official-1")).toHaveTextContent("2026-11-30T12:00:00Z");
  });

  it("shows Gemini model quotas in the unified pool without five-hour or weekly badges", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[0], provider: "gemini", primary_remain: 99, weekly_remain: 99,
      config_json: JSON.stringify({ quota_provider: "gemini", quota_windows: [
        { id: "gemini-pro:0", label: "gemini-pro", remaining: 42.5, unit: "percent", reset_at: "2026-12-01T00:00:00Z" },
      ] }),
    }]);
    renderScreen();
    expect(await screen.findByText("gemini-pro 42.5%")).toBeInTheDocument();
    expect(screen.queryByText(/5H额度|周额度/)).not.toBeInTheDocument();
    expect(screen.getByTestId("account-reset-time-cred-official-1")).toHaveTextContent("gemini-pro重置 2026-12-01T00:00:00Z");
  });

  it("shows a friendly subscription type and keeps the raw value in hover metadata", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], subscription_type: "self_serve_business_prolite" },
      credentialsFixture[1],
    ]);
    renderScreen();

    const badge = await screen.findByTestId("account-subscription-type-cred-official-1");
    expect(badge).toHaveTextContent("订阅 Business 高级版");
    expect(badge).not.toHaveTextContent("self_serve_business_prolite");
    expect(badge).toHaveAttribute(
      "title",
      "订阅类型：Business 高级版\n原始订阅类型：self_serve_business_prolite",
    );
    expect(badge).toHaveAttribute(
      "aria-label",
      "订阅类型：Business 高级版；原始订阅类型：self_serve_business_prolite",
    );
  });

  it("shows Codex credits and reset-card count only when the API returns them", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        primary_remain: 82,
        config_json: JSON.stringify({
          credits_has_credits: true,
          credits_unlimited: false,
          credits_balance: "12.34",
          rate_limit_reset_credits_available_count: 3,
        }),
      },
      credentialsFixture[1],
    ]);
    renderScreen();

    const row = await screen.findByLabelText("放置在 Team Account 前");
    expect(within(row).getByTestId("account-credits-cred-official-1")).toHaveTextContent("充值额度 12.34");
    expect(within(row).getByTestId("account-reset-credits-cred-official-1")).toHaveTextContent("额度卡 3 次");
    expect(within(row).getByText("5H额度 82")).toBeInTheDocument();
    expect(within(row).queryByText(/主额度/)).not.toBeInTheDocument();
    const apiRow = screen.getByLabelText("放置在 API Account 前");
    expect(within(apiRow).queryByTestId("account-credits-cred-api-1")).not.toBeInTheDocument();
    expect(within(apiRow).queryByTestId("account-reset-credits-cred-api-1")).not.toBeInTheDocument();
  });

  it("does not show stale Codex credits on a different subscription provider", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([{
      ...credentialsFixture[0], provider: "gemini",
      config_json: JSON.stringify({ credits_has_credits: true, credits_balance: "99", rate_limit_reset_credits_available_count: 3 }),
    }]);
    renderScreen();
    const row = within(await screen.findByLabelText("放置在 Team Account 前"));
    expect(row.queryByTestId("account-credits-cred-official-1")).not.toBeInTheDocument();
    expect(row.queryByTestId("account-reset-credits-cred-official-1")).not.toBeInTheDocument();
  });

  it("reports missing quota separately from failures even when another subscription updates", async () => {
    const credential = credentialsFixture[0];
    vi.mocked(refreshRouteCredentialsQuota).mockResolvedValue([
      { credential, updated: true, source: "codex.default_wham_usage", message: null },
      { credential: { ...credential, id: "second" }, updated: true, source: "none", message: null },
      { credential: { ...credential, id: "third" }, updated: false, source: "error", message: "unavailable" },
    ]);
    renderScreen();
    await screen.findByText("Team Account");
    await openMoreMenu();
    await userEvent.click(screen.getByRole("menuitem", { name: "刷新官方账号额度" }));
    expect(await screen.findByTestId("quota-refresh-toast")).toHaveTextContent(
      "官方账号 3 个 · 更新 1 · 失败 1 · 暂无额度数据 1",
    );
    await userEvent.click(screen.getByRole("button", { name: "关闭额度刷新提示" }));
    expect(screen.queryByTestId("quota-refresh-toast")).not.toBeInTheDocument();
  });

  it("shows the quota refresh success message for three seconds", async () => {
    vi.mocked(refreshRouteCredentialQuota).mockResolvedValue({
      credential: {
        ...credentialsFixture[0],
        config_json: JSON.stringify({ credits_has_credits: true, credits_balance: "12.34" }),
      },
      updated: true,
      source: "codex.default_wham_usage",
      message: null,
    });
    renderScreen();

    await screen.findByText("Team Account");
    vi.useFakeTimers();
    fireEvent.click(screen.getByLabelText("刷新 Team Account 额度"));
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(screen.getByText("已更新额度（codex.default_wham_usage）")).toBeInTheDocument();
    const notices = screen.getByTestId("floating-operation-notices");
    expect(notices).toHaveClass("fixed");
    expect(notices).toContainElement(screen.getByTestId("quota-refresh-toast"));
    expect(screen.getByTestId("account-workspace")).not.toContainElement(notices);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2999);
    });
    expect(screen.getByText("已更新额度（codex.default_wham_usage）")).toBeInTheDocument();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(screen.queryByText("已更新额度（codex.default_wham_usage）")).not.toBeInTheDocument();
  });

  it("keeps sub-second durations precise and an unknown average empty in details", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], last_duration_ms: 384, avg_recent_duration_ms: null },
    ]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "成功率 66.7% 详情" }));
    const detail = screen.getByLabelText("请求统计详情");
    expect(within(detail).getByText("最近耗时").nextElementSibling).toHaveTextContent("384ms");
    expect(within(detail).getByText("平均耗时").nextElementSibling).toHaveTextContent("—");
  });

  it("does not fabricate zero duration or TPS for an untimed account", async () => {
    renderScreen();
    const strip = await screen.findByTestId("account-stats-strip-cred-official-1");
    expect(strip).not.toHaveTextContent("0.0tok/s");
    await userEvent.click(within(strip).getByRole("button", { name: "成功率 66.7% 详情" }));
    const detail = screen.getByLabelText("请求统计详情");
    for (const label of ["最近耗时", "平均耗时", "输出速度"]) {
      expect(within(detail).getByText(label).nextElementSibling).toHaveTextContent("—");
    }
  });

  it("opens full model mappings without replacing any account stats", async () => {
    renderScreen();
    const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
    await userEvent.click(within(strip).getByRole("button", { name: "1个模型" }));
    const detail = screen.getByLabelText("模型映射详情");
    expect(detail).toHaveTextContent("gpt-5 → old-upstream");
    expect(strip).toHaveTextContent("成功率 -");
    expect(screen.getByTestId("account-stats-strip-cred-official-1")).toHaveTextContent("成功率 66.7%");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByLabelText("模型映射详情")).not.toBeInTheDocument());
  });

  it("keeps stats details and concurrency independently focusable without nested buttons", async () => {
    renderScreen();
    const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
    expect(strip.closest("button, p")).toBeNull();
    for (const trigger of within(strip).getAllByRole("button")) {
      expect(trigger.parentElement?.closest("button")).toBeNull();
      expect(trigger).toHaveAttribute("type", "button");
    }
  });

  it("keeps the quick-edit numbers free of the button chrome too", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], active_request_count: 1, max_concurrency: 2 },
    ]);
    renderScreen();

    // P(N) 和并发计数也是"可点的数字"，同样会被那圈圆角投影框住。`shadow-none`
    // 压不过 .accounts-screen 的选择器，只有这个属性能让 styles.css 跳过它们。
    await screen.findByText("Team Account");
    expect(screen.getByTestId("credential-priority-cred-official-1")).toHaveAttribute(
      "data-plain-text",
    );
    const counter = screen.getByTestId("credential-activity-cred-official-1");
    expect(counter).toHaveAttribute("data-plain-text");
    // 免了那条规则占着 box-shadow，计数的焦点环才画得出来；hover 底色仍是个药丸。
    expect(counter.className).toContain("focus-visible:ring-2");
    expect(counter.className).toContain("rounded-full");
  });

  it("keeps long duration readings available in the detail popover", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], last_duration_ms: 110_900, avg_recent_duration_ms: 98_100 },
    ]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "成功率 66.7% 详情" }));
    const detail = screen.getByLabelText("请求统计详情");
    expect(within(detail).getByText("最近耗时").nextElementSibling).toHaveTextContent("110.9s");
    expect(within(detail).getByText("平均耗时").nextElementSibling).toHaveTextContent("98.1s");
  });

  it("shows baseline model details through the model-count trigger", async () => {
    renderScreen();
    const strip = await screen.findByTestId("account-stats-strip-cred-official-1");
    await userEvent.click(within(strip).getByRole("button", { name: "0个模型" }));
    expect(screen.getByLabelText("模型映射详情")).toHaveTextContent("基线模型");
  });

  it("uses the same compact model details in list and card layouts", async () => {
    renderScreen();
    await screen.findByText("Team Account");
    for (const layout of ["列表模式", "卡片模式"] as const) {
      await selectAccountLayout(layout);
      const strip = await screen.findByTestId("account-stats-strip-cred-api-1");
      await userEvent.click(within(strip).getByRole("button", { name: "1个模型" }));
      expect(screen.getByLabelText("模型映射详情")).toHaveTextContent("gpt-5 → old-upstream");
      await userEvent.keyboard("{Escape}");
      await waitFor(() => expect(screen.queryByLabelText("模型映射详情")).not.toBeInTheDocument());
    }
  });

  it("keeps card concurrency in unified stats and cooldown in the footer", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], active_request_count: 1, cooldown_until: new Date(Date.now() + 45_000).toISOString(), max_concurrency: 2 },
    ]);
    renderScreen();
    await selectAccountLayout("卡片模式");
    const card = screen.getByTestId("account-card-cred-official-1");
    const footer = within(card).getByTestId("account-card-footer-cred-official-1");
    expect(card.lastElementChild).toBe(footer);
    expect(footer).toContainElement(within(card).getByRole("button", { name: "当前并发 1/2，点击修改" }));
    expect(footer).toContainElement(within(card).getByTestId("credential-cooldown-cred-official-1"));
    await selectAccountLayout("列表模式");
    const row = screen.getByLabelText("放置在 Team Account 前");
    const badges = within(row).getByText("正常").closest("div");
    expect(badges).toContainElement(within(row).getByTestId("credential-activity-cred-official-1"));
    expect(badges).toContainElement(within(row).getByTestId("credential-cooldown-cred-official-1"));
  });

  it("keeps card stats and concurrency despite the retired hidden-stats preference", async () => {
    window.localStorage.setItem(ACCOUNT_DISPLAY_PREFERENCES_STORAGE_KEY, JSON.stringify({ showRequestStats: false }));
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], active_request_count: 1, max_concurrency: 2 },
    ]);
    renderScreen();
    await selectAccountLayout("卡片模式");
    const footer = await screen.findByTestId("account-card-footer-cred-official-1");
    expect(footer).toHaveTextContent("成功率 66.7%");
    expect(within(footer).getByRole("button", { name: "当前并发 1/2，点击修改" })).toBeInTheDocument();
  });

  it("reorders accounts when a card is dropped on the right half of its neighbour", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await selectAccountLayout("卡片模式");

    const dragHandle = screen.getByLabelText("拖动 Team Account");
    const firstCard = screen.getByTestId("account-card-cred-official-1");
    const secondCard = screen.getByTestId("account-card-cred-api-1");
    stubAccountCardGeometry([firstCard, secondCard]);

    dispatchPointerEvent(dragHandle, "pointerdown", { clientX: 10, clientY: 60 });
    dispatchPointerEvent(document, "pointermove", { clientX: 240, clientY: 60 });

    expect(dragHandle).toHaveAttribute("aria-grabbed", "true");
    // A lifted card follows the pointer on both axes, unlike a lifted row.
    expect(firstCard.style.transform).toBe("translate3d(230px, 0px, 0)");
    const placeholder = screen.getByTestId("account-drop-placeholder");
    expect(placeholder).toHaveClass("rounded-xl");
    expect(placeholder).not.toHaveClass("mx-1");
    expect(placeholder.previousElementSibling).toBe(secondCard);

    dispatchPointerEvent(document, "pointerup", { clientX: 240, clientY: 60 });

    await waitFor(() =>
      expect(reorderRouteCredentials).toHaveBeenCalledWith({
        platform: "codex",
        moved_account_id: "cred-official-1",
        group_id: "codex-out",
        keyword: null,
        previous_account_id: "cred-api-1",
        next_account_id: null,
        filters: [],
        pool_scope: "out_of_pool",
        page_size: 20,
        // 拖拽排序要回同一批账号，所以能力过滤跟着走（这里没有过滤，故为 null）
        capability: null,
        kind: null,
        provider: null,
      }),
    );
  });

  it("reorders a picked-up card with the horizontal arrow keys", async () => {
    renderScreen();

    await screen.findByText("Team Account");
    await selectAccountLayout("卡片模式");

    const dragHandle = screen.getByLabelText("拖动 Team Account");
    dragHandle.focus();
    await userEvent.keyboard(" ");
    expect(dragHandle).toHaveAttribute("aria-grabbed", "true");
    await userEvent.keyboard("{ArrowRight}");

    await waitFor(() =>
      expect(reorderRouteCredentials).toHaveBeenCalledWith({
        platform: "codex",
        moved_account_id: "cred-official-1",
        group_id: "codex-out",
        keyword: null,
        previous_account_id: "cred-api-1",
        next_account_id: null,
        filters: [],
        pool_scope: "out_of_pool",
        page_size: 20,
        // 拖拽排序要回同一批账号，所以能力过滤跟着走（这里没有过滤，故为 null）
        capability: null,
        kind: null,
        provider: null,
      }),
    );
  });

  it("leaves session management to navigation even on non-Codex platforms", async () => {
    renderScreen("claude");

    await screen.findByRole("group", { name: "账号筛选条件" });
    expect(screen.queryByRole("button", { name: "会话管理" })).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "配置 Codex 基线模型" }),
    ).not.toBeInTheDocument();
  });

  it("leaves baseline editing in settings and restores focus when closing the supplier menu", async () => {
    renderScreen();
    await screen.findByText("Team Account");
    const trigger = screen.getByRole("button", { name: "更多操作" });
    await userEvent.click(trigger);
    expect(screen.queryByLabelText("配置 Codex 基线模型")).not.toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "刷新官方账号额度" })).toBeInTheDocument();
    screen.getByRole("menuitemradio", { name: "卡片模式" }).focus();
    await userEvent.keyboard("{Escape}");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(trigger).toHaveFocus();
    expect(setRoutePoolBaselineModels).not.toHaveBeenCalled();
  });

  it("keeps side toolbar content visible when the window is not pinned to the top", () => {
    vi.useFakeTimers();
    renderScreen();

    const workspace = screen.getByTestId("account-workspace");
    const toolbar = screen.getByTestId("account-workspace-toolbar");
    expect(workspace).toHaveStyle("grid-template-rows: auto minmax(0, 1fr) 32px");

    act(() => {
      vi.advanceTimersByTime(2600);
    });
    expect(workspace).toHaveStyle("grid-template-rows: auto minmax(0, 1fr) 32px");
    expect(screen.queryByTestId("pool-status-strip")).not.toBeInTheDocument();
    expect(screen.queryByTestId("workspace-toolbar-leading")).not.toBeInTheDocument();
    expect(within(toolbar).getByRole("button", { name: "搜索账号" })).toBeInTheDocument();
  });

  it.each([
    ["general", true], ["image", true], ["video", true], ["audio", true],
    ["general", false], ["image", false], ["video", false], ["audio", false],
  ] as const)("keeps %s account workspace filling the page when segment tabs are hidden: %s", async (modality, hideSegmentTabs) => {
    vi.mocked(listRouteCredentials).mockResolvedValue([]);
    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <CodexChannelsScreen modality={modality} hideSegmentTabs={hideSegmentTabs} />
        </I18nProvider>
      </QueryClientProvider>,
    );
    const emptyState = await screen.findByTestId("account-empty-state");
    const workspace = screen.getByTestId("account-workspace");
    const accountScreen = workspace.parentElement!;
    const modalityShell = accountScreen.parentElement!;
    expect(modalityShell).toHaveClass("flex", "h-full", "min-h-0", "flex-col");
    expect(accountScreen).toHaveClass("flex-1", "min-h-0");
    expect(screen.getByTestId("account-workspace-scroll-region")).toHaveClass("flex", "flex-col");
    expect(emptyState.parentElement!.parentElement!).toHaveClass("flex-1", "flex-col");
    expect(screen.getByTestId("account-list")).toHaveClass("hidden");
    expect(workspace.lastElementChild).toBe(screen.getByTestId("account-workspace-status-bar"));
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument();
    if (hideSegmentTabs) {
      expect(screen.queryByRole("combobox", { name: "渠道类型" })).not.toBeInTheDocument();
    } else {
      expect(within(screen.getByTestId("account-workspace-toolbar")).getByRole("combobox", { name: "渠道类型" })).toBeInTheDocument();
    }
  });

  it("lets the sticky filter container grow with a long account list", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue(
      Array.from({ length: 40 }, (_, index) => ({
        ...credentialsFixture[1],
        id: `long-list-${index}`,
        display_name: `Long list account ${index}`,
      })),
    );
    renderScreen();
    await screen.findByText("Long list account 0");
    const body = screen.getByTestId("account-list").parentElement!;
    const stickyContainer = body.parentElement!;
    const animatedView = stickyContainer.parentElement!;
    expect(stickyContainer).toHaveClass("min-h-min", "flex-1");
    expect(animatedView).toHaveClass("min-h-min", "flex-1");
  });

  it("keeps card rows compact while their list fills the remaining space", async () => {
    renderScreen();
    await selectAccountLayout("卡片模式");
    expect(screen.getByTestId("account-list")).toHaveClass("grid", "flex-1", "content-start");
  });

  describe("legacy claude backup group presentation", () => {
    const claudeGroupsFixture = (): RoutePoolGroup[] => [
      {
        id: "claude-default",
        platform: "codex",
        name: "默认组",
        sort_order: 3,
        is_internal: false,
        is_active: false,
        account_count: 2,
        created_at: "2026-09-08T00:00:00Z",
        updated_at: "2026-09-08T00:00:00Z",
      },
      {
        id: "claude-out",
        platform: "codex",
        name: "未入池",
        sort_order: 4,
        is_internal: false,
        is_active: false,
        account_count: 1,
        created_at: "2026-09-08T00:00:00Z",
        updated_at: "2026-09-08T00:00:00Z",
      },
      {
        id: "claude-archived",
        platform: "codex",
        name: "已归档",
        sort_order: 5,
        is_internal: false,
        is_active: false,
        account_count: 1,
        created_at: "2026-09-08T00:00:00Z",
        updated_at: "2026-09-08T00:00:00Z",
      },
    ];

    async function renderBackupScreen(groups: RoutePoolGroup[]) {
      poolStateByPlatform = new Map<string, string[]>([
        ["codex", ["cred-official-1", "cred-api-1"]],
      ]);
      vi.mocked(getRoutePool).mockImplementation(async (platform, groupId) => {
        const selectedGroupId = groupId ?? "codex-default";
        return {
          platform,
          groups,
          group_id: selectedGroupId,
          active_group_id: "codex-default",
          account_ids: poolStateByPlatform.get(platform) ?? [],
          model_mode: "aggregate",
          baseline_models: [],
          default_baseline_models: [],
          stats: statsFixture({ member_count: 2 }),
        };
      });
      vi.mocked(listRouteCredentials).mockResolvedValue(credentialsFixture);
      renderScreen("codex", "in_pool");
      await waitFor(() =>
        expect(vi.mocked(getRoutePool).mock.calls.length).toBeGreaterThan(0),
      );
    }

    it("collapses the legacy claude trio into one backup entry at the end of the group bar", async () => {
      const groups = [...routePoolGroupsFixture("codex"), ...claudeGroupsFixture()];
      await renderBackupScreen(groups);

      const footer = screen.getByTestId("account-workspace-status-bar");
      await within(footer).findByRole("button", { name: /^Claude(?:备份分组| backup group)$/ });
      // codex views stay; the legacy claude trio must collapse into one entry.
      expect(within(footer).getByRole("button", { name: "默认组，当前激活" })).toBeInTheDocument();
      expect(within(footer).queryByRole("button", { name: /^默认组 · 2 个账号/ })).not.toBeInTheDocument();
      expect(within(footer).queryByRole("button", { name: /^未入池 · 1 个账号/ })).not.toBeInTheDocument();
      expect(within(footer).queryByRole("button", { name: /^已归档 · 0 个账号 · / })).not.toBeInTheDocument();
      // 备份入口在分组栏末尾，右侧紧邻清理按钮，其后是新建分组按钮。
      const groupButtons = within(footer).getAllByRole("button").filter(
        (button) => button.closest('[aria-label="账号分组"]') !== null,
      );
      expect(groupButtons.at(-3)).toBe(await within(footer).findByRole("button", { name: /^Claude(?:备份分组| backup group)$/ }));
      expect(groupButtons.at(-2)).toHaveAttribute("data-testid", "claude-backup-group-delete");
    });

    it("merges accounts from every surviving legacy group in one list", async () => {
      const groups = [...routePoolGroupsFixture("codex"), ...claudeGroupsFixture()];
      await renderBackupScreen(groups);
      await userEvent.click(await screen.findByRole("button", { name: /^Claude(?:备份分组| backup group)$/ }));

      // The merged view asks the backend once for the union of the surviving
      // legacy groups — no sub-view tabs, no per-group stitching.
      const pageRequest = vi.mocked(listRouteCredentialPage).mock.calls.at(-1)?.[0];
      expect(pageRequest?.group_ids).toEqual(["claude-default", "claude-out", "claude-archived"]);
      expect(pageRequest?.group_id).toBeNull();

      // Both legacy accounts render in the same list.
      expect(await screen.findByText("Team Account")).toBeInTheDocument();
      expect(screen.getByText("API Account")).toBeInTheDocument();
      expect(screen.queryByRole("radiogroup", { name: /Claude备份分组子视图/ })).not.toBeInTheDocument();

      // The container exposes no context-menu edit and no move/delete path.
      const footer = screen.getByTestId("account-workspace-status-bar");
      await fireEvent.contextMenu(within(footer).getByRole("button", { name: /^Claude(?:备份分组| backup group)$/ }));
      expect(screen.queryByRole("dialog", { name: "编辑分组" })).not.toBeInTheDocument();
    });

    it("cleans up the backup group after confirmation", async () => {
      const groups = [...routePoolGroupsFixture("codex"), ...claudeGroupsFixture()];
      await renderBackupScreen(groups);
      const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
      vi.mocked(deleteClaudeBackupGroup).mockResolvedValue({
        platform: "codex",
        groups: routePoolGroupsFixture("codex"),
        group_id: "codex-default",
        active_group_id: "codex-default",
        account_ids: [],
        model_mode: "aggregate",
        baseline_models: [],
        default_baseline_models: [],
        stats: statsFixture({ member_count: 2 }),
      });

      // 三个遗留组 account_count 之和：2 + 1 + 1。
      await userEvent.click(await screen.findByTestId("claude-backup-group-delete"));

      expect(confirmSpy).toHaveBeenCalledTimes(1);
      expect(confirmSpy.mock.calls[0][0]).toContain("4");
      expect(vi.mocked(deleteClaudeBackupGroup)).toHaveBeenCalledWith({ platform: "codex" });
      await waitFor(() =>
        expect(screen.getByText("备份分组已清理。")).toBeInTheDocument(),
      );
    });

    it("exits the backup view after cleanup instead of listing live accounts", async () => {
      const groups = [...routePoolGroupsFixture("codex"), ...claudeGroupsFixture()];
      await renderBackupScreen(groups);
      await userEvent.click(await screen.findByTestId("claude-backup-group-button"));
      await waitFor(() => {
        const pageRequest = vi.mocked(listRouteCredentialPage).mock.calls.at(-1)?.[0];
        expect(pageRequest?.group_ids).toEqual(["claude-default", "claude-out", "claude-archived"]);
      });

      // 清理成功：返回的池状态已无遗留组。
      const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
      vi.mocked(deleteClaudeBackupGroup).mockResolvedValue({
        platform: "codex",
        groups: routePoolGroupsFixture("codex"),
        group_id: "codex-default",
        active_group_id: "codex-default",
        account_ids: [],
        model_mode: "aggregate",
        baseline_models: [],
        default_baseline_models: [],
        stats: statsFixture({ member_count: 2 }),
      });
      await userEvent.click(await screen.findByTestId("claude-backup-group-delete"));

      expect(confirmSpy).toHaveBeenCalledTimes(1);
      // 恢复后的查询必须是普通组视图。哨兵残留的 group_ids: [] 会落进 InPool
      // 兜底，把当前活跃组的真实账号填进一个已经不存在的"备份"列表里。
      await waitFor(() => {
        const pageRequest = vi.mocked(listRouteCredentialPage).mock.calls.at(-1)?.[0];
        expect(pageRequest?.group_ids).toBeUndefined();
        expect(pageRequest?.group_id).toBe("codex-default");
      });
    });

    it("does nothing when the confirmation is dismissed", async () => {
      const groups = [...routePoolGroupsFixture("codex"), ...claudeGroupsFixture()];
      await renderBackupScreen(groups);
      const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(false);

      await userEvent.click(await screen.findByTestId("claude-backup-group-delete"));

      expect(confirmSpy).toHaveBeenCalledTimes(1);
      expect(vi.mocked(deleteClaudeBackupGroup)).not.toHaveBeenCalled();
    });

    it("labels legacy claude groups in the move menu without folding same-named custom groups", async () => {
      const groups = [
        ...routePoolGroupsFixture("codex"),
        ...claudeGroupsFixture(),
        {
          id: "custom-uuid",
          platform: "codex",
          name: "默认组",
          sort_order: 9,
          is_internal: false,
          is_active: false,
          account_count: 0,
          created_at: "2026-09-08T00:00:00Z",
          updated_at: "2026-09-08T00:00:00Z",
        },
      ];
      await renderBackupScreen(groups);
      await screen.findByText("Team Account");
      await userEvent.click(screen.getByLabelText("选择 Team Account"));
      const moveSelect = screen.getByLabelText("移动到分组");
      const backupOptions = within(moveSelect)
        .getAllByRole("option")
        .filter((option) => option.getAttribute("value")?.startsWith("claude-"));
      expect(backupOptions.map((option) => option.getAttribute("value"))).toEqual([
        "claude-default",
        "claude-out",
        "claude-archived",
      ]);
      const customOption = within(moveSelect)
        .getAllByRole("option")
        .find((option) => option.getAttribute("value") === "custom-uuid");
      expect(customOption).toBeDefined();
      expect(customOption).toHaveTextContent("默认组");
    });
  });

  it("fills the account list area and centers the empty state when no accounts exist", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([]);

    renderScreen();

    const emptyState = await screen.findByTestId("account-empty-state");
    expect(emptyState).toHaveTextContent("空空如也");
    expect(emptyState).toHaveClass("flex-1", "items-center", "justify-center");
  });

  it("filters accounts by batch name and single-account option", async () => {
    renderScreen();

    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    expect(screen.getByText("API Account")).toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("打开账号筛选"));
    await userEvent.click(screen.getByLabelText("筛选 Codex Batch"));
    expect(screen.getByText("Team Account")).toBeInTheDocument();
    expect(screen.queryByText("API Account")).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("筛选 单账号"));
    expect(screen.getByText("Team Account")).toBeInTheDocument();
    expect(screen.getByText("API Account")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("menuitemcheckbox", { name: "筛选 Codex Batch" }));
    expect(screen.queryByText("Team Account")).not.toBeInTheDocument();
    expect(screen.getByText("API Account")).toBeInTheDocument();
  });

  it("opens a same-platform-only copy dialog for official accounts", async () => {
    renderScreen();

    await userEvent.click(await screen.findByLabelText("复制 Team Account"));
    const dialog = screen.getByRole("dialog", { name: "复制账号" });
    const targetSelect = within(dialog).getByLabelText("复制目标");
    expect(targetSelect).toHaveValue("codex");
    expect(within(targetSelect).getAllByRole("option")).toHaveLength(1);
    expect(within(dialog).getByText("官方账号仅支持复制到当前智能体。")).toBeInTheDocument();
    expect(within(dialog).queryByLabelText("新 API Key（可选）")).not.toBeInTheDocument();
    expect(copyRouteCredential).not.toHaveBeenCalled();

    await userEvent.click(within(dialog).getByRole("button", { name: "确认复制" }));
    await waitFor(() =>
      expect(copyRouteCredential).toHaveBeenCalledWith("cred-official-1", {
        target_platform: "codex",
      }),
    );
    expect(screen.getByLabelText("复制 Team Account")).toHaveTextContent("已复制");
  });

  it("copies an API account to another agent with a compatibility warning and optional key", async () => {
    vi.mocked(copyRouteCredential).mockResolvedValueOnce({
      ...credentialsFixture[1],
      id: "cred-api-claude-copy",
      platform: "claude",
      display_name: "API Account 2026-08-31",
      secret_payload_json: '{"api_key":"sk-override"}',
      config_json: '{"base_url":"https://api.example.com","interface_format":"anthropic"}',
    });
    renderScreen();

    await userEvent.click(await screen.findByLabelText("复制 API Account"));
    const dialog = screen.getByRole("dialog", { name: "复制账号" });
    expect(within(dialog).getByText("API Account")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("复制目标")).toHaveValue("codex");
    expect(within(dialog).getByLabelText("新 API Key（可选）")).toHaveAttribute(
      "placeholder",
      "不填则复制原 API Key",
    );
    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();

    await userEvent.selectOptions(within(dialog).getByLabelText("复制目标"), "claude");
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "复制到其他智能体不会保留模型映射、已获取模型等不兼容配置",
    );
    await userEvent.type(within(dialog).getByLabelText("新 API Key（可选）"), "sk-override");
    await userEvent.click(within(dialog).getByRole("button", { name: "确认复制" }));

    await waitFor(() =>
      expect(copyRouteCredential).toHaveBeenCalledWith("cred-api-1", {
        target_platform: "claude",
        api_key: "sk-override",
      }),
    );
    expect(screen.queryByRole("dialog", { name: "复制账号" })).not.toBeInTheDocument();
    expect(screen.queryByText("API Account 2026-08-31")).not.toBeInTheDocument();
  });

  it("keeps the original API key when the optional copy field is blank", async () => {
    renderScreen();

    await userEvent.click(await screen.findByLabelText("复制 API Account"));
    const dialog = screen.getByRole("dialog", { name: "复制账号" });
    await userEvent.click(within(dialog).getByRole("button", { name: "确认复制" }));

    await waitFor(() =>
      expect(copyRouteCredential).toHaveBeenCalledWith("cred-api-1", {
        target_platform: "codex",
      }),
    );
  });

  it("keeps the copy dialog open and reports API errors", async () => {
    vi.mocked(copyRouteCredential).mockRejectedValueOnce(new Error("copy request failed"));
    renderScreen();

    await userEvent.click(await screen.findByLabelText("复制 API Account"));
    const dialog = screen.getByRole("dialog", { name: "复制账号" });
    await userEvent.click(within(dialog).getByRole("button", { name: "确认复制" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("copy request failed");
    expect(screen.getByRole("dialog", { name: "复制账号" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "确认复制" })).toBeEnabled();
  });

  it("keeps a copied account visible in the compute pool", async () => {
    let copiedCredential: RouteCredential | null = null;
    vi.mocked(listRouteCredentials).mockImplementation(async () => [
      ...credentialsFixture,
      ...(copiedCredential ? [copiedCredential] : []),
    ]);
    vi.mocked(copyRouteCredential).mockImplementationOnce(async (id: string) => {
      const source = credentialsFixture.find((item) => item.id === id) ?? credentialsFixture[0];
      copiedCredential = {
        ...source,
        id: `${source.id}-copy`,
        display_name: `${source.display_name} 2026-07-25`,
      };
      poolStateByPlatform.set("codex", ["cred-official-1", copiedCredential.id]);
      return copiedCredential;
    });
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("复制 Team Account"));
    await userEvent.click(
      within(screen.getByRole("dialog", { name: "复制账号" })).getByRole("button", {
        name: "确认复制",
      }),
    );

    expect(await screen.findByText("Team Account 2026-07-25")).toBeInTheDocument();
    expect(setRoutePoolMembers).not.toHaveBeenCalled();
  });

  it("supports batch remove from pool and batch delete for selected accounts", async () => {
    renderScreen();

    await selectAccountView("未入池");
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.click(screen.getByLabelText("选择 API Account"));
    expect(screen.getByText("已选 2 个账号")).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-default");

    await waitFor(() => {
      expect(moveRoutePoolGroupMembers).toHaveBeenCalled();
      const lastCall = vi.mocked(moveRoutePoolGroupMembers).mock.calls.at(-1)?.[0];
      expect(lastCall?.platform).toBe("codex");
      expect(lastCall?.group_id).toBe("codex-default");
      expect(new Set(lastCall?.account_ids ?? [])).toEqual(new Set(["cred-official-1", "cred-api-1"]));
    });
    await selectAccountView("默认组");
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    expect(screen.getByText("API Account")).toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-out");

    await waitFor(() => {
      const lastCall = vi.mocked(moveRoutePoolGroupMembers).mock.calls.at(-1)?.[0];
      expect(lastCall?.group_id).toBe("codex-out");
      expect(lastCall?.account_ids).toEqual(["cred-official-1"]);
    });
    await waitFor(() => expect(screen.queryByText("Team Account")).not.toBeInTheDocument());
    expect(screen.getByText("API Account")).toBeInTheDocument();
    await selectAccountView("未入池");
    await userEvent.click(await screen.findByLabelText("选择 Team Account"));
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("批量删除账号"));
    expect(deleteRouteCredential).not.toHaveBeenCalled();
    await userEvent.click(await screen.findByLabelText("确认删除"));

    await waitFor(() => {
      expect(deleteRouteCredential).toHaveBeenCalledTimes(1);
      expect(deleteRouteCredential).toHaveBeenCalledWith("cred-official-1");
    });
    await waitFor(() => {
      const lastCall = vi.mocked(moveRoutePoolGroupMembers).mock.calls.at(-1)?.[0];
      expect(lastCall?.group_id).toBe("codex-out");
      expect(lastCall?.account_ids).toEqual(["cred-official-1"]);
      expect(vi.mocked(moveRoutePoolGroupMembers).mock.calls).toHaveLength(2);
    });
  });

  it("keeps selected accounts when batch delete confirmation is cancelled", async () => {
    renderScreen();

    await userEvent.click(await screen.findByLabelText("选择 Team Account"));
    await userEvent.click(screen.getByLabelText("批量删除账号"));

    expect(await screen.findByLabelText("删除确认弹窗")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "取消" }));

    await waitFor(() =>
      expect(screen.queryByLabelText("删除确认弹窗")).not.toBeInTheDocument(),
    );
    expect(deleteRouteCredential).not.toHaveBeenCalled();
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
  });

  it.each(["in_pool", "out_of_pool", "archived"] as const)(
    "uses group moves without archive or restore shortcuts in %s",
    async (view) => {
      if (view === "archived") {
        vi.mocked(listRouteCredentials).mockResolvedValue([
          { ...credentialsFixture[0], archived_at: "2026-08-05T00:00:00Z" },
          credentialsFixture[1],
        ]);
      }
      if (view !== "out_of_pool") {
        poolStateByPlatform.set("codex", ["cred-official-1"]);
      }
      renderScreen("codex", view);

      await userEvent.click(await screen.findByLabelText("选择 Team Account"));
      expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "批量归档账号" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "批量恢复账号" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "批量删除账号" })).toBeInTheDocument();

      const targetGroupId = view === "archived" ? "codex-out" : "codex-archived";
      await userEvent.selectOptions(screen.getByRole("combobox", { name: "移动到分组" }), targetGroupId);

      await waitFor(() =>
        expect(moveRoutePoolGroupMembers).toHaveBeenCalledWith({
          platform: "codex",
          group_id: targetGroupId,
          account_ids: ["cred-official-1"],
        }),
      );
      expect(screen.queryByText("已选 1 个账号")).not.toBeInTheDocument();
    },
  );

  it("shows a centered empty state for archived accounts", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([]);
    renderScreen("codex", "archived");

    const emptyState = await screen.findByTestId("account-empty-state");
    expect(emptyState).toHaveTextContent("空空如也");
    expect(emptyState).toHaveClass("flex-1", "items-center", "justify-center");
  });

  it("distinguishes a retained legacy Claude default without changing its saved name", async () => {
    const groups = routePoolGroupsFixture();
    groups.push({ ...groups[0], id: "claude-default", account_count: 0, is_active: false });
    vi.mocked(getRoutePool).mockImplementation(async (platform, groupId) => ({
      platform,
      groups,
      group_id: groupId ?? "codex-default",
      active_group_id: "codex-default",
      account_ids: [],
      model_mode: "aggregate",
      baseline_models: [],
      default_baseline_models: [],
      stats: statsFixture(),
    }));
    renderScreen("codex", "in_pool");

    const footer = screen.getByTestId("account-workspace-status-bar");
    expect(await within(footer).findByRole("button", { name: "默认组，当前激活" })).toBeInTheDocument();
    const legacy = await within(footer).findByRole("button", { name: /默认组 · (旧 Claude 分组|Legacy Claude group)/ });
    fireEvent.contextMenu(legacy);
    expect(within(screen.getByRole("dialog", { name: "编辑分组" })).getByLabelText("分组名称")).toHaveValue("默认组");
  });

  it("renders dynamic groups and supports creation, editing, and moving accounts", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen();

    expect(screen.getByTitle(/^默认组/)).toBeInTheDocument();
    expect(screen.getByTitle(/^未入池/)).toBeInTheDocument();
    expect(screen.getByTitle(/^已归档/)).toBeInTheDocument();
    expect(screen.getByLabelText("新建分组")).toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("新建分组"));
    await userEvent.type(
      within(screen.getByRole("dialog", { name: "新建分组" })).getByLabelText("分组名称"),
      "备选组",
    );
    vi.mocked(createRoutePoolGroup).mockResolvedValue({
      platform: "codex",
      groups: [...routePoolGroupsFixture(), {
        id: "codex-new",
        platform: "codex",
        name: "备选组",
        sort_order: 3,
        is_internal: false,
        is_active: false,
        account_count: 0,
        created_at: "2026-09-08T00:00:00Z",
        updated_at: "2026-09-08T00:00:00Z",
      }],
      group_id: "codex-new",
      active_group_id: "codex-default",
      account_ids: [],
      model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      stats: statsFixture(),
    });
    await userEvent.click(
      within(screen.getByRole("dialog", { name: "新建分组" })).getByRole("button", { name: "保存" }),
    );
    await waitFor(() =>
      expect(createRoutePoolGroup).toHaveBeenCalledWith({
        platform: "codex",
        name: "备选组",
        is_internal: false,
      }),
    );

    fireEvent.contextMenu(screen.getByTitle(/^默认组/));
    expect(screen.getByRole("dialog", { name: "编辑分组" })).toBeInTheDocument();
    await userEvent.clear(
      within(screen.getByRole("dialog", { name: "编辑分组" })).getByLabelText("分组名称"),
    );
    await userEvent.type(
      within(screen.getByRole("dialog", { name: "编辑分组" })).getByLabelText("分组名称"),
      "主分组",
    );
    vi.mocked(updateRoutePoolGroup).mockResolvedValue({
      platform: "codex",
      groups: routePoolGroupsFixture().map((group) =>
        group.id === "codex-default" ? { ...group, name: "主分组" } : group,
      ),
      group_id: "codex-default",
      active_group_id: "codex-default",
      account_ids: ["cred-official-1"],
      model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      stats: statsFixture(),
    });
    await userEvent.click(
      within(screen.getByRole("dialog", { name: "编辑分组" })).getByRole("button", { name: "保存" }),
    );
    await waitFor(() =>
      expect(updateRoutePoolGroup).toHaveBeenCalledWith(
        expect.objectContaining({ id: "codex-default", name: "主分组" }),
      ),
    );

    await userEvent.click(await screen.findByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-default");
    await waitFor(() => {
      const lastCall = vi.mocked(moveRoutePoolGroupMembers).mock.calls.at(-1)?.[0];
      expect(lastCall?.group_id).toBe("codex-default");
      expect(lastCall?.account_ids).toContain("cred-official-1");
    });
  });

  it("switches between dynamic groups with scoped actions", async () => {
    renderScreen("codex", "in_pool");

    await waitFor(() =>
      expect(screen.getByTitle(/^默认组/)).toHaveAttribute("aria-pressed", "true"),
    );
    const activeGroup = screen.getByRole("button", { name: "默认组，当前激活" });
    expect(within(activeGroup).queryByText("激活")).not.toBeInTheDocument();
    expect(within(activeGroup).getByTestId("active-route-group-dot")).toBeInTheDocument();
    await waitFor(() =>
      expect(listRouteCredentialPage).toHaveBeenLastCalledWith(
        expect.objectContaining({ platform: "codex", group_id: "codex-default" }),
      ),
    );

    await userEvent.click(screen.getByTitle(/^未入池/));
    expect(screen.getByTitle(/^未入池/)).toHaveAttribute("aria-pressed", "true");
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    expect(screen.getByLabelText("移动到分组")).toBeInTheDocument();

    await userEvent.click(screen.getByTitle(/^已归档/));
    expect(screen.getByTitle(/^已归档/)).toHaveAttribute("aria-pressed", "true");
    await waitFor(() =>
      expect(listRouteCredentialPage).toHaveBeenLastCalledWith(
        expect.objectContaining({ group_id: "codex-archived" }),
      ),
    );

    // 统计不再挂在算力池底栏：它是左侧导航里的独立页面。
    expect(screen.queryByRole("button", { name: "统计" })).not.toBeInTheDocument();
    expect(screen.queryByText("用量总览")).not.toBeInTheDocument();
  });

  it("keeps Hermes account restrictions without a duplicate configuration entry", async () => {
    const hermesCredentials: RouteCredential[] = credentialsFixture.map((credential) => ({
      ...credential,
      id: credential.kind === "official" ? "hermes-official" : "hermes-api",
      platform: "hermes",
      display_name: credential.kind === "official" ? "Hermes Official" : "Hermes API",
    }));
    vi.mocked(listRouteCredentials).mockResolvedValue(hermesCredentials);
    vi.mocked(listConfigWriteClients).mockResolvedValue([
      {
        client_key: "hermes",
        display_name: "Hermes Agent",
        native: true,
        restart_required: false,
        target_key: "hermes",
        platform: "hermes",
        config_path: "/home/u/.hermes/config.yaml",
        file_status: "unmanaged",
        error_code: null,
      },
    ]);
    vi.mocked(getRoutePool).mockResolvedValue({
      platform: "hermes",
      groups: [],
      group_id: null,
      active_group_id: null,
      account_ids: hermesCredentials.map((credential) => credential.id),
      model_mode: "aggregate",
      baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      default_baseline_models: ["gpt-6-astra", "gpt-6.2-astra", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.3-sol", "gpt-6.4-astra", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-5.5"],
      stats: statsFixture({ member_count: 2 }),
    });
    vi.mocked(getRouteProxyStatus).mockResolvedValue({
      running: true,
      route_access_enabled: true,
      bind_host: "127.0.0.1",
      port: 43111,
      base_url: "http://127.0.0.1:43111",
    });

    const onOpenClientSetup = vi.fn();
    renderScreen("hermes", "out_of_pool", false, createQueryClient(), undefined, onOpenClientSetup);

    await screen.findByText("Hermes API");
    expect(screen.queryByLabelText("写入路由配置文件")).not.toBeInTheDocument();
    expect(onOpenClientSetup).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.getByLabelText("刷新官方账号额度")).toBeDisabled();
    await waitFor(() => expect(refreshRouteCredentialsQuota).not.toHaveBeenCalled());

    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    expect(screen.getByRole("button", { name: "API 账号" })).toBeEnabled();
    const officialImport = screen.getByRole("button", { name: "批量导入" });
    expect(officialImport).toBeDisabled();
    expect(officialImport).toHaveAttribute("title", expect.stringContaining("官方账号"));
    // The dialect has no default on this platform, so it must be selectable
    // rather than silently pinned to openai.
    expect(screen.getByLabelText("接口格式")).toBeInTheDocument();

    expect(screen.getByLabelText("测试 Hermes Official")).toBeDisabled();
    expect(screen.getByLabelText("测试 Hermes API")).toBeEnabled();
  });

  it("allows an error-status account to be added to and removed from the pool", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], status: "error" },
    ]);
    renderScreen();

    expect(await screen.findByText("异常")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-default");
    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenLastCalledWith({
        platform: "codex",
        group_id: "codex-default",
        account_ids: ["cred-official-1"],
      }),
    );

    await selectAccountView("默认组");
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-out");
    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenLastCalledWith(
        expect.objectContaining({
          platform: "codex",
          group_id: "codex-out",
          account_ids: expect.arrayContaining(["cred-official-1"]),
        }),
      ),
    );
    await selectAccountView("未入池");
    expect(await screen.findByText("Team Account")).toBeInTheDocument();
  });

  it("stays in the current group after moving an account to another group", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await waitFor(() =>
      expect(screen.getByTitle(/^默认组/)).toHaveAttribute("aria-pressed", "true"),
    );
    await userEvent.click(await screen.findByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-out");

    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenLastCalledWith({
        platform: "codex",
        group_id: "codex-out",
        account_ids: ["cred-official-1"],
      }),
    );
    expect(screen.getByTitle(/^默认组/)).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTitle(/^未入池/)).toHaveAttribute("aria-pressed", "false");
    await waitFor(() =>
      expect(screen.queryByText("Team Account")).not.toBeInTheDocument(),
    );
    expect(screen.getByText("已移动 1 个账号。")).toBeInTheDocument();
  });

  it.each(["列表模式", "卡片模式"] as const)("selects, inverts and clears accounts from the action strip in %s", async (layout) => {
    renderScreen();
    await screen.findByLabelText("选择 Team Account");
    if (layout === "卡片模式") await selectAccountLayout(layout);

    expect(screen.queryByRole("checkbox", { name: "全选当前页账号" })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "账号选择操作" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("批量设置状态")).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
    const actions = screen.getByRole("group", { name: "账号选择操作" });
    const buttons = within(actions).getAllByRole("button");
    expect(buttons.map((button) => button.textContent)).toEqual(["全选", "反选", "取消选择"]);
    const selectAll = within(actions).getByRole("button", { name: "全选当前页账号" });
    const invert = within(actions).getByRole("button", { name: "反选当前页账号" });
    const clear = within(actions).getByRole("button", { name: "取消账号选择" });
    expect(selectAll).toBeEnabled();
    expect(invert).toBeEnabled();
    expect(clear).toBeEnabled();

    await userEvent.click(selectAll);
    await userEvent.click(selectAll);
    expect(screen.getByText("已选 2 个账号")).toBeInTheDocument();
    expect(screen.getByLabelText("选择 Team Account")).toBeChecked();
    expect(screen.getByLabelText("选择 API Account")).toBeChecked();

    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    await userEvent.click(invert);
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
    expect(screen.getByLabelText("选择 Team Account")).toBeChecked();
    expect(screen.getByLabelText("选择 API Account")).not.toBeChecked();

    await userEvent.click(clear);
    expect(screen.queryByText(/已选 \d+ 个账号/)).not.toBeInTheDocument();
    expect(screen.getByLabelText("选择 Team Account")).not.toBeChecked();
    expect(screen.getByLabelText("选择 API Account")).not.toBeChecked();
    expect(screen.queryByRole("group", { name: "账号选择操作" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("批量设置状态")).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("选择 API Account"));
    const reopened = screen.getByRole("group", { name: "账号选择操作" });
    await userEvent.click(within(reopened).getByRole("button", { name: "全选当前页账号" }));
    await userEvent.click(within(reopened).getByRole("button", { name: "反选当前页账号" }));
    expect(screen.queryByText(/已选 \d+ 个账号/)).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "账号选择操作" })).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    expect(screen.getByRole("group", { name: "账号选择操作" })).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("选择 Team Account"));
    expect(screen.queryByRole("group", { name: "账号选择操作" })).not.toBeInTheDocument();
  });

  it("changes only the current page with select-all and invert while clear removes every selection", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue(Array.from({ length: 21 }, (_, index) => ({
      ...credentialsFixture[1], id: `page-account-${index}`, display_name: `Page Account ${index}`,
    })));
    vi.mocked(listRouteCredentialPage).mockImplementation(async (input) => {
      const source = await listRouteCredentials(input.platform);
      const start = (input.page - 1) * input.page_size;
      return {
        items: source.slice(start, start + input.page_size), total: source.length,
        page: input.page, page_count: 2, page_size: input.page_size,
        previous_page_account_id: null, next_page_account_id: null,
        filter_options: [], official_account_count: 0,
      };
    });
    renderScreen();
    await userEvent.click(await screen.findByLabelText("选择 Page Account 0"));
    const statusBar = screen.getByTestId("account-workspace-status-bar");
    await userEvent.click(within(statusBar).getByRole("button", { name: "下一页账号" }));
    await screen.findByLabelText("选择 Page Account 20");
    await waitFor(() => expect(screen.queryByLabelText("选择 Page Account 0")).not.toBeInTheDocument());

    await userEvent.click(screen.getByRole("button", { name: "全选当前页账号" }));
    expect(screen.getByText("已选 2 个账号")).toBeInTheDocument();
    expect(screen.getByLabelText("选择 Page Account 20")).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "反选当前页账号" }));
    expect(screen.getByText("已选 1 个账号")).toBeInTheDocument();
    expect(screen.getByLabelText("选择 Page Account 20")).not.toBeChecked();

    await userEvent.click(within(statusBar).getByRole("button", { name: "上一页账号" }));
    expect(await screen.findByLabelText("选择 Page Account 0")).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "取消账号选择" }));
    expect(screen.getByLabelText("选择 Page Account 0")).not.toBeChecked();
    expect(screen.queryByText(/已选 \d+ 个账号/)).not.toBeInTheDocument();
  });

  it("shows the stored failure response for error and cooldown accounts", async () => {
    const retryAt = new Date(Date.now() + 60_000).toISOString();
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message: "upstream rejected the request",
        last_failure_response_json: '{"error":{"message":"bad key"}}',
      },
      {
        ...credentialsFixture[1],
        cooldown_until: retryAt,
        next_retry_at: retryAt,
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 429",
        last_failure_response_json: '{"error":{"message":"rate limited"}}',
      },
      {
        ...credentialsFixture[0],
        id: "cred-no-response",
        display_name: "No Response Account",
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    const thirdRow = screen.getByLabelText("放置在 No Response Account 前");
    expect(within(firstRow).getByText(/bad key/)).toBeInTheDocument();
    expect(within(secondRow).getAllByText(/rate limited/)).toHaveLength(2);
    expect(within(thirdRow).queryByText(/失败类型：/)).not.toBeInTheDocument();
  });

  it("adds a sensitive-word hint when the upstream reports sensitive_words_detected", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "error",
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 400",
        last_failure_response_json:
          '{"error":{"code":"sensitive_words_detected","message":"sensitive words detected (request id: 20260829114519886186250zsjglFr21CX8y)","type":"new_api_error"}}',
      },
      {
        ...credentialsFixture[1],
        status: "error",
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 429",
        last_failure_response_json: '{"error":{"message":"rate limited"}}',
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    expect(
      within(firstRow).getByText(
        /当前中转站似乎对项目存在关键词检测，您的项目可能存在敏感词，也不排除是中转站误判。/,
      ),
    ).toBeInTheDocument();
    expect(within(secondRow).queryByText(/关键词检测/)).not.toBeInTheDocument();
  });

  it("writes content rejection compatibility when creating an API account", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Compat API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-compat");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("内容过滤兼容"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Compat API",
          content_rejection_compat: "trim_old_tool_outputs",
        }),
      ),
    );
  });

  it.each(["openai", "openai-responses", "anthropic", "gemini"])(
    "uses only the request pipeline for %s processing options when editing",
    async interface_format => {
      await editRequestPipeline({ interface_format });
      await openFormTab("高级");
      expect(screen.getByRole("button", { name: "前往请求头设置" })).toBeInTheDocument();
      expect(screen.queryByLabelText(/Brotli|内容过滤兼容|图片超限兼容|兼容 custom 工具|明文推理兼容|跨资源状态剥离|推理兼容清理|强制回传推理内容|内联远程图片|纠偏提醒/)).not.toBeInTheDocument();
      const { saved } = await saveRequestPipeline();
      for (const key of ["request_brotli_compression", "content_rejection_compat", "image_limit_compat",
        "responses_custom_tool_compat", "responses_plaintext_reasoning_compat", "responses_cross_resource_strip",
        "responses_encrypted_content_cleanup", "responses_encrypted_content_aggressive_strip",
        "force_reasoning_content", "inline_remote_images", "turn_reminder", "turn_reminder_text"]) {
        expect(saved).not.toHaveProperty(key);
      }
    },
  );

  it.each([
    ["content_rejection_compat", "trim_old_tool_outputs", "历史工具输出裁剪", "contentRejection"],
    ["responses_custom_tool_compat", true, "自定义工具兼容", "customToolCompat"],
    ["force_reasoning_content", true, "推理字段补齐", "forceReasoning"],
    ["turn_reminder", true, "每轮纠偏提醒", "turnReminder"],
  ] as const)("disables a migrated %s only in the request pipeline", async (key, value, name, id) => {
    await editRequestPipeline({ [key]: value });
    const toggle = await screen.findByRole("switch", { name: `Enable plugin ${name}` });
    expect(toggle).toBeChecked();
    await userEvent.click(toggle);
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin(id)?.enabled).toBe(false);
    expect(saved[key]).toEqual(value);
    expect(saved).not.toHaveProperty("inline_remote_images");
  });

  it("changes image trimming without losing the migrated remote image option", async () => {
    await editRequestPipeline({ inline_remote_images: true, image_limit_compat: "trim_old_images" });
    await userEvent.click(await screen.findByRole("button", { name: "Configure 图片处理" }));
    const trim = screen.getByLabelText("图片处理 限制历史图片数量");
    expect(trim).toBeChecked();
    await userEvent.click(trim);
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin("imageProcessing")?.config).toMatchObject({ inline_remote: true, trim_old_images: false });
    expect(saved.image_limit_compat).toBe("trim_old_images");
  });

  it("enables image trimming without writing a legacy image setting", async () => {
    await editRequestPipeline();
    await userEvent.click(screen.getByRole("button", { name: "添加中间件" }));
    await userEvent.click(screen.getByRole("button", { name: "添加 图片处理" }));
    await userEvent.click(screen.getByLabelText("图片处理 限制历史图片数量"));
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin("imageProcessing")?.config.trim_old_images).toBe(true);
    expect(saved).not.toHaveProperty("image_limit_compat");
    expect(saved).not.toHaveProperty("inline_remote_images");
  });

  it("points at the image limit compatibility switch when the upstream caps images", async () => {
    const cappedResponse = JSON.stringify({
      error: {
        message:
          "OpenAI Responses bad request: Exceeded maximum number of images (50) allowed in the request.",
        type: "invalid_request_error",
        code: null,
      },
    });
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[1],
        id: "cred-image-on",
        display_name: "Image On",
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message:
          "OpenAI Responses bad request: Exceeded maximum number of images (50) allowed in the request.",
        last_failure_response_json: cappedResponse,
        config_json: JSON.stringify({ image_limit_compat: "trim_old_images" }),
      },
      {
        ...credentialsFixture[0],
        id: "cred-image-off",
        display_name: "Image Off",
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message:
          "OpenAI Responses bad request: Exceeded maximum number of images (50) allowed in the request.",
        last_failure_response_json: cappedResponse,
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Image On 前");
    const secondRow = screen.getByLabelText("放置在 Image Off 前");
    expect(within(firstRow).getByText(/已开启图片超限兼容/)).toBeInTheDocument();
    expect(within(secondRow).getByText(/请求处理.*图片处理.*限制历史图片数量/)).toBeInTheDocument();
  });

  it("labels content rejection and explains content-blocked with the B1 state", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[1],
        id: "cred-b1-on",
        display_name: "B1 Enabled",
        status: "error",
        last_failure_kind: "content_rejected",
        last_failure_message: "content-blocked",
        last_failure_response_json:
          '{"error":{"code":"content-blocked","message":"blocked by edge"}}',
        config_json: JSON.stringify({ content_rejection_compat: "trim_old_tool_outputs" }),
      },
      {
        ...credentialsFixture[0],
        id: "cred-b1-off",
        display_name: "B1 Disabled",
        status: "error",
        last_failure_kind: "content_rejected",
        last_failure_message: "sensitive_words_detected",
        last_failure_response_json:
          '{"error":{"code":"sensitive_words_detected","message":"blocked"}}',
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 B1 Enabled 前");
    const secondRow = screen.getByLabelText("放置在 B1 Disabled 前");
    expect(within(firstRow).getByText("失败类型：内容被上游过滤")).toBeInTheDocument();
    expect(within(firstRow).getByText(/已开启历史工具输出裁剪/)).toBeInTheDocument();
    expect(within(secondRow).getByText(/请求处理.*历史工具输出裁剪/)).toBeInTheDocument();
  });

  it.each(["process", "passthrough"])("uses the active request pipeline for failure hints in %s mode", async mode => {
    const api = {
      ...credentialsFixture[1], status: "error" as const, last_failure_kind: "content_rejected",
      last_failure_message: "content-blocked", last_failure_response_json: '{"error":{"message":"too many images"}}',
      config_json: JSON.stringify({
        content_rejection_compat: "trim_old_tool_outputs",
        pipeline: {
          version: 2, catalog_revision: 1, response: { mode: "process", chain: [] },
          request: { mode, chain: [
            { id: "builtin.request.contentRejection", enabled: false, config: {} },
            { id: "builtin.request.imageProcessing", enabled: true, config: { trim_old_images: true } },
          ] },
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    renderScreen();
    const row = within(await screen.findByLabelText("放置在 API Account 前"));
    expect(row.getByText(/请求处理.*历史工具输出裁剪/)).toBeInTheDocument();
    expect(Boolean(row.queryByText(/已开启图片超限兼容/))).toBe(mode === "process");
  });

  it("explains that an exhausted budget pool is the relay's, not the user's own quota", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message:
          "Budget pool quota has been exhausted. Please ask an administrator to increase the limit or select another budget pool.",
        last_failure_response_json:
          '{"error":{"message":"Budget pool quota has been exhausted. Please ask an administrator to increase the limit or select another budget pool.","type":"bad_response_status_code","param":"","code":"bad_response_status_code"}}',
      },
      {
        // The user's own balance running out must NOT get the reassurance.
        ...credentialsFixture[1],
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message: "用户额度不足, 剩余额度: ＄-0.398052",
        last_failure_response_json:
          '{"error":{"type":"new_api_error","message":"用户额度不足, 剩余额度: ＄-0.398052"}}',
      },
      {
        // Recorded by status code, so the original wording survives only in the
        // body — and a relay may not capitalize it the way the sample did.
        ...credentialsFixture[0],
        id: "cred-pool-by-status",
        display_name: "Status Coded Account",
        status: "error",
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 429",
        last_failure_response_json:
          '{"error":{"message":"budget pool quota has been exhausted, please ask an administrator"}}',
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    const thirdRow = screen.getByLabelText("放置在 Status Coded Account 前");
    expect(
      within(firstRow).getByText(
        /当前中转站公共池额度耗尽，并非你个人额度耗尽，请等待下一次公共池补充额度。/,
      ),
    ).toBeInTheDocument();
    expect(within(secondRow).queryByText(/公共池/)).not.toBeInTheDocument();
    expect(within(thirdRow).getByText(/公共池额度耗尽/)).toBeInTheDocument();
  });

  it("explains that a missing scope is the key's own permission, not a pool problem", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message:
          "You have insufficient permissions for this operation. Missing scopes: api.responses.write. Check that you have the correct role in your organization (Reader, Writer, Owner) and project (Member, Owner), and if you're using a restricted API key, that it has the necessary scopes.",
        last_failure_response_json:
          '{"error":{"message":"You have insufficient permissions for this operation. Missing scopes: api.responses.write. Check that you have the correct role in your organization (Reader, Writer, Owner) and project (Member, Owner), and if you\'re using a restricted API key, that it has the necessary scopes.","type":"invalid_request_error","param":null,"code":"insufficient_permissions"}}',
      },
      {
        // A flatly rejected key names no scope, so there is nothing to go grant —
        // the hint would send the user hunting through permissions for nothing.
        ...credentialsFixture[1],
        status: "error",
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 401",
        last_failure_response_json:
          '{"error":{"message":"insufficient permissions for this key"}}',
      },
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Team Account 前");
    const secondRow = screen.getByLabelText("放置在 API Account 前");
    expect(within(firstRow).getByTestId(/^credential-missing-scope-hint-/)).toHaveTextContent(
      "把它的权限改成 All",
    );
    expect(within(secondRow).queryByText(/权限改成 All/)).not.toBeInTheDocument();
  });

  it("keeps the failure tooltip hoverable so its text can be selected", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[0],
        status: "error",
        last_failure_kind: "semantic_response_failed",
        last_failure_message: "upstream rejected the request",
        last_failure_response_json: '{"error":{"message":"bad key"}}',
      },
      credentialsFixture[1],
    ]);

    renderScreen();

    const firstRow = await screen.findByLabelText("放置在 Team Account 前");
    // The row also renders ModelMappingSummary's baseline tooltip, so reach the
    // failure one through its payload rather than by role.
    const panel = within(firstRow).getByText(/bad key/).closest("pre")
      ?.parentElement as HTMLElement;
    const tooltip = panel.parentElement as HTMLElement;
    expect(tooltip).toHaveAttribute("role", "tooltip");

    // pointer-events-none would make the panel unhittable, so the pointer could
    // never enter it to drag-select the upstream error payload.
    expect(tooltip.className).not.toContain("pointer-events-none");
    expect(panel.className).not.toContain("pointer-events-none");
    expect(panel.className).toContain("select-text");
    // Hover details must not turn the vertically scrollable account list into a
    // horizontally scrollable region when the panel is wider than its anchor.
    expect(screen.getByTestId("account-workspace-scroll-region")).toHaveClass("overflow-x-hidden");
    // Padding, not margin: a margin gap drops :hover before the pointer arrives.
    expect(tooltip.className).toContain("pt-1");
    expect(tooltip.className).not.toContain("mt-1");
  });

  it("reports route pool membership errors, rolls back, and refreshes account state", async () => {
    vi.mocked(listRouteCredentials)
      .mockResolvedValueOnce(credentialsFixture)
      .mockResolvedValue([
        { ...credentialsFixture[0], status: "error" },
        credentialsFixture[1],
      ]);
    vi.mocked(moveRoutePoolGroupMembers).mockRejectedValueOnce({
      code: "database.route_pool_commit",
      message: "Could not save route pool members",
      details: "disk I/O error",
      recoverable: true,
    });

    renderScreen();

    await userEvent.click(await screen.findByLabelText("选择 Team Account"));
    await userEvent.selectOptions(screen.getByLabelText("移动到分组"), "codex-default");

    expect(
      await screen.findByText("算力池更新失败：Could not save route pool members (disk I/O error)"),
    ).toBeInTheDocument();
    expect(
      within(screen.getByLabelText("放置在 Team Account 前")).queryByText("已入池"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("已移动 1 个账号")).not.toBeInTheDocument();
    expect(await screen.findByText("异常")).toBeInTheDocument();
  });

  it("keeps a vendor-neutral batch import example as placeholder and rejects an empty submission", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    const input = screen.getByLabelText("账号 JSON");
    expect(input).toHaveValue("");
    // 厂商来源逐条从数据识别，占位符不再随任何来源下拉切换。
    expect(input.getAttribute("placeholder")).toContain('"provider": "claude"');
    expect(screen.queryByLabelText("官方订阅来源")).not.toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("导入批量名称"), "Empty Batch");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("请粘贴账号 JSON，或选择 JSON 文件导入。");
    expect(importOfficialRouteCredentialsFromText).not.toHaveBeenCalled();
    expect(importOfficialRouteCredentialsFromFiles).not.toHaveBeenCalled();
  });

  it("accepts exported client JSON and shows individual failures from a partial import", async () => {
    vi.mocked(importOfficialRouteCredentialsFromText).mockResolvedValue({
      imported: [credentialsFixture[1]],
      failed: [{ label: "条目 2", error: "官方账号快照无效" }],
    });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    expect(screen.getByText(/支持 Codex\+\+ 完整配置导出/)).toHaveTextContent("Magpie");
    const exported = '{"schema":1,"settings":{"relayProfiles":[]}}';
    fireEvent.change(screen.getByLabelText("账号 JSON"), { target: { value: exported } });
    await userEvent.type(screen.getByLabelText("导入批量名称"), "Exported JSON");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    expect(await screen.findByText("批量导入完成：成功 1 个，失败 1 个。")).toBeInTheDocument();
    const failureDetails = screen.getByLabelText("批量导入失败明细");
    expect(failureDetails).toHaveTextContent("条目 2：官方账号快照无效");
    // Details must expand in the workspace, outside the fixed-height clipped status bar.
    expect(screen.getByTestId("account-workspace-status-bar")).not.toContainElement(failureDetails);
    expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({ text: exported, batch_name: "Exported JSON" });
  });

  it("imports a single official CPA credential from the add dialog", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    fireEvent.change(screen.getByLabelText("账号 JSON"), {
      target: {
        value: "{\"type\":\"codex\",\"email\":\"new@example.com\",\"access_token\":\"at\"}",
      },
    });
    await userEvent.type(screen.getByLabelText("导入批量名称"), "Codex Batch");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({
        text: "{\"type\":\"codex\",\"email\":\"new@example.com\",\"access_token\":\"at\"}",
        batch_name: "Codex Batch",
      }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "新增账号" })).not.toBeInTheDocument());
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    expect(screen.getByLabelText("账号 JSON")).toHaveValue("");
    expect(screen.getByLabelText("账号 JSON").getAttribute("placeholder")).toContain('"provider": "claude"');
  });

  it("imports JSON without requiring a batch name", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    expect(screen.queryByRole("button", { name: "OAuth 登录 Codex" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("OAuth 凭证列表")).not.toBeInTheDocument();
    expect(screen.getByLabelText("导入批量名称")).not.toBeRequired();
    fireEvent.change(screen.getByLabelText("账号 JSON"), { target: { value: '{"type":"codex","access_token":"synthetic"}' } });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({
      text: '{"type":"codex","access_token":"synthetic"}', batch_name: null,
    }));
  });

  it("keeps OAuth authorization disabled on the Web but permits reviewed draft import", async () => {
    vi.mocked(isDesktop).mockReturnValue(false);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "OAuth 导入" }));
    for (const vendor of ["Codex", "Claude", "Gemini", "Grok"]) {
      expect(screen.getByRole("button", { name: `OAuth 登录 ${vendor}` })).toBeDisabled();
    }
    expect(screen.getByRole("button", { name: "Codex 设备码登录" })).toBeDisabled();
    expect(screen.queryByRole("combobox", { name: "OAuth 来源" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("OAuth 凭证列表")).toHaveValue("[]");
    expect(screen.getByLabelText("OAuth 批量名称")).not.toBeRequired();
    expect(startSubscriptionOAuth).not.toHaveBeenCalled();
  });

  it.each([true, false])("stages OAuth before reviewed save with join-current-group=%s", async (join) => {
    vi.mocked(startSubscriptionOAuth).mockResolvedValue({
      session_id: "staged-gemini", vendor: "gemini", method: "browser", phase: "succeeded",
      credential_json: { type: "gemini", access_token: "synthetic" },
      authorization_url: null, user_code: null, expires_at: "2026-12-13T00:00:00Z", error: null,
    });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    fireEvent.change(screen.getByLabelText("账号 JSON"), { target: { value: "user-owned-json" } });
    await userEvent.click(screen.getByRole("button", { name: "OAuth 导入" }));
    await userEvent.click(screen.getByLabelText("提交完重置表单"));
    if (!join) await userEvent.click(screen.getByLabelText("创建后加入当前分组"));
    await userEvent.click(screen.getByRole("button", { name: "OAuth 登录 Gemini" }));
    expect(await screen.findByText(/已追加 1 条凭证，尚未保存/)).toBeInTheDocument();
    expect(startSubscriptionOAuth).toHaveBeenCalledWith({ vendor: "gemini", method: "browser" });
    expect(screen.getByRole("button", { name: "保存账号" })).toBeEnabled();
    expect(JSON.parse((screen.getByLabelText("OAuth 凭证列表") as HTMLTextAreaElement).value)).toEqual([
      { type: "gemini", access_token: "synthetic" },
    ]);
    expect(importOfficialRouteCredentialsFromText).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({ text: expect.any(String), batch_name: null }));
    expect(JSON.parse(vi.mocked(importOfficialRouteCredentialsFromText).mock.calls[0][0].text)).toEqual([{ type: "gemini", access_token: "synthetic" }]);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "新增账号" })).not.toBeInTheDocument());
    if (join) expect(moveRoutePoolGroupMembers).toHaveBeenCalledWith(expect.objectContaining({ account_ids: ["cred-official-1"] }));
    else expect(moveRoutePoolGroupMembers).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    expect(screen.getByLabelText("账号 JSON")).toHaveValue("user-owned-json");
  });

  it("blocks saving and switching OAuth imports until cancellation settles", async () => {
    const session = { session_id: "waiting", vendor: "codex", method: "device_code" } as const;
    vi.mocked(startSubscriptionOAuth).mockResolvedValueOnce({ ...session, phase: "waiting", user_code: "ABCD" });
    vi.mocked(cancelSubscriptionOAuth).mockResolvedValueOnce({ ...session, phase: "cancelled" });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "OAuth 导入" }));
    await userEvent.click(screen.getByRole("button", { name: "Codex 设备码登录" }));
    expect(startSubscriptionOAuth).toHaveBeenCalledWith({ vendor: "codex", method: "device_code" });
    expect(await screen.findByText("ABCD")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "保存账号" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "批量导入" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "OAuth 登录 Claude" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "取消授权" }));
    expect(cancelSubscriptionOAuth).toHaveBeenCalledWith("waiting");
    await waitFor(() => expect(screen.getByRole("button", { name: "批量导入" })).toBeEnabled());
    expect(screen.queryByText("ABCD")).not.toBeInTheDocument();
    expect(screen.getByLabelText("OAuth 凭证列表")).toHaveValue("[]");
    expect(importOfficialRouteCredentialsFromText).not.toHaveBeenCalled();
  });

  it("preserves failed OAuth appends on reopen and saves only the reviewed list with its own batch", async () => {
    vi.mocked(startSubscriptionOAuth).mockResolvedValueOnce({
      session_id: "resume", vendor: "grok", method: "browser", phase: "succeeded", credential_json: { type: "grok" },
    });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "OAuth 导入" }));
    fireEvent.change(screen.getByLabelText("OAuth 批量名称"), { target: { value: "  review batch  " } });
    fireEvent.change(screen.getByLabelText("OAuth 凭证列表"), { target: { value: "bad JSON" } });
    await userEvent.click(screen.getByRole("button", { name: "OAuth 登录 Grok" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("JSON");
    expect(screen.getByRole("button", { name: "保存账号" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "关闭新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    expect(screen.getByLabelText("OAuth 凭证列表")).toHaveValue("bad JSON");
    fireEvent.change(screen.getByLabelText("OAuth 凭证列表"), { target: { value: '[{"type":"claude"}]' } });
    await userEvent.click(screen.getByRole("button", { name: "重试追加凭证" }));
    expect(importOfficialRouteCredentialsFromText).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({
      text: JSON.stringify([{ type: "claude" }, { type: "grok" }], null, 2), batch_name: "review batch",
    }));
  });

  it.each(["[]", "{}", "[null]", "broken-json"])("rejects an invalid OAuth draft %s without importing", async (draft) => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "OAuth 导入" }));
    fireEvent.change(screen.getByLabelText("OAuth 凭证列表"), { target: { value: draft } });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("OAuth 凭证列表必须是非空 JSON 对象数组。");
    expect(importOfficialRouteCredentialsFromText).not.toHaveBeenCalled();
  });

  it("imports official credentials from multiple file paths", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    vi.mocked(open).mockResolvedValue(["C:\\one.json", "C:\\two.json"]);
    await userEvent.click(screen.getByRole("button", { name: "导入 JSON 文件" }));
    await userEvent.type(screen.getByLabelText("导入批量名称"), "File Batch");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(importOfficialRouteCredentialsFromFiles).toHaveBeenCalledWith({
        file_paths: ["C:\\one.json", "C:\\two.json"],
        batch_name: "File Batch",
      }),
    );
  });

  it("disables the JSON file picker in a browser instead of failing silently", async () => {
    // open() comes from the Tauri dialog plugin; unguarded in a browser it
    // rejected into an unhandled promise and the button looked like a no-op.
    vi.mocked(isDesktop).mockReturnValue(false);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));

    const picker = screen.getByRole("button", { name: "导入 JSON 文件" });
    expect(picker).toBeDisabled();
    await userEvent.click(picker);
    expect(open).not.toHaveBeenCalled();
    expect(screen.getByText("此功能仅桌面端可用。")).toBeInTheDocument();
  });

  it("imports selected cc-switch accounts and joins only the new ones to the pool", async () => {
    vi.mocked(previewExternalClientImport).mockResolvedValue(
      externalPreviewFixture([
        externalPreviewItemFixture(),
        externalPreviewItemFixture({
          source_id: "codex:p2",
          display_name: "gorouter",
          disposition: "overwrite",
          existing_credential_id: "cred-api-1",
          existing_display_name: "API Account",
        }),
      ]),
    );
    const created: RouteCredential = {
      ...credentialsFixture[1],
      id: "cred-api-new",
      display_name: "kktoken",
    };
    vi.mocked(importExternalClientAccounts).mockResolvedValue({
      created: 1,
      overwritten: 1,
      skipped: 0,
      failed: 0,
      imported: [created, credentialsFixture[1]],
      created_ids: [created.id],
    });
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "导入其他客户端" }));

    await waitFor(() =>
      expect(previewExternalClientImport).toHaveBeenCalledWith({
        client: "cc-switch",
        platform: "codex",
        source_path: null,
      }),
    );
    expect(await screen.findByText("kktoken")).toBeInTheDocument();
    expect(screen.getByText("覆盖已有")).toBeInTheDocument();
    expect(screen.getByText(/将覆盖「API Account」/)).toBeInTheDocument();
    // Everything importable starts checked, so the default action is "take all".
    expect(screen.getByRole("checkbox", { name: "导入 kktoken" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "导入 gorouter" })).toBeChecked();

    await userEvent.click(screen.getByRole("button", { name: /导入所选账号/ }));

    await waitFor(() =>
      expect(importExternalClientAccounts).toHaveBeenCalledWith({
        client: "cc-switch",
        platform: "codex",
        source_path: null,
        source_ids: ["codex:p1", "codex:p2"],
      }),
    );
    // Only the created id joins the pool: an overwrite must not move an account
    // the user had deliberately left out.
    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenCalledWith(
        expect.objectContaining({
          platform: "codex",
          group_id: "codex-out",
          account_ids: expect.arrayContaining(["cred-api-new"]),
        }),
      ),
    );
    expect(await screen.findByText(/新增 1 个，覆盖 1 个/)).toBeInTheDocument();
  });

  it("keeps unpickable cc-switch entries out of the import selection", async () => {
    vi.mocked(previewExternalClientImport).mockResolvedValue(
      externalPreviewFixture([
        externalPreviewItemFixture({
          source_id: "codex:broken",
          display_name: "No key",
          base_url: null,
          api_key_masked: null,
          interface_format: null,
          model_mapping_count: 0,
          disposition: "error",
          issue_codes: ["external_import.api_key_missing"],
        }),
      ]),
    );
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "导入其他客户端" }));

    expect(await screen.findByText("No key")).toBeInTheDocument();
    expect(screen.getByText("缺少 API Key")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "导入 No key" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "全选可导入账号" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "导入所选账号" })).toBeDisabled();
  });

  it("selects Magpie as a directory-based source and previews that directory", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "导入其他客户端" }));
    await userEvent.click(await screen.findByRole("button", { name: "Magpie" }));

    vi.mocked(open).mockResolvedValue("D:\\backup\\magpie");
    await userEvent.click(screen.getByRole("button", { name: "选择客户端配置目录" }));

    await waitFor(() =>
      expect(open).toHaveBeenLastCalledWith({
        directory: true,
        multiple: false,
        title: "选择 Magpie 配置目录",
      }),
    );
    await waitFor(() =>
      expect(previewExternalClientImport).toHaveBeenLastCalledWith({
        client: "magpie",
        platform: "codex",
        source_path: "D:\\backup\\magpie",
      }),
    );
  });

  it("re-reads the preview from a hand-picked config file", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "导入其他客户端" }));
    await waitFor(() => expect(previewExternalClientImport).toHaveBeenCalledTimes(1));

    vi.mocked(open).mockResolvedValue("D:\\backup\\cc-switch.db");
    vi.mocked(previewExternalClientImport).mockResolvedValue(
      externalPreviewFixture([externalPreviewItemFixture({ display_name: "from backup" })]),
    );
    await userEvent.click(screen.getByRole("button", { name: "选择客户端配置文件" }));

    await waitFor(() =>
      expect(previewExternalClientImport).toHaveBeenLastCalledWith({
        client: "cc-switch",
        platform: "codex",
        source_path: "D:\\backup\\cc-switch.db",
      }),
    );
    expect(await screen.findByText("from backup")).toBeInTheDocument();
  });

  it("shows the backend error when the client config cannot be read", async () => {
    vi.mocked(previewExternalClientImport).mockRejectedValue({
      code: "external_import.source_not_found",
      message: "Could not find a cc-switch configuration on this machine",
      details: "C:/Users/example/.cc-switch",
      recoverable: true,
    });
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "导入其他客户端" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not find a cc-switch configuration on this machine",
    );
    expect(screen.getByRole("button", { name: "导入所选账号" })).toBeDisabled();
  });

  it.each([
    ["audio.generate", ["openai", "minimax"], "minimax", "speech-02-hd"],
    ["video.generate", ["kling", "ark", "minimax", "zhipu", "sora"], "kling", "kling-v1"],
  ])("creates usable media accounts from the %s segment", async (capability, dialects, dialect, model) => {
    renderScreen("codex", "out_of_pool", false, createQueryClient(), capability as string);
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    const select = screen.getByLabelText("接口格式");
    expect(within(select).getAllByRole("option").map((option) => option.getAttribute("value"))).toEqual(dialects);
    await userEvent.selectOptions(select, dialect as string);
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Media provider");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-media");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.example.com/v1");
    if (!screen.queryByLabelText("请求模型 1")) {
      await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    }
    await userEvent.type(screen.getByLabelText("请求模型 1"), "public-media");
    fireEvent.change(screen.getByLabelText("上游模型 1"), { target: { value: model } });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(createApiRouteCredential).mock.calls[0][0];
    expect(payload.interface_format).toBe(dialect);
    expect(payload.platform).toBe("codex");
    expect(JSON.parse(payload.model_mappings_json ?? "[]")).toEqual([
      expect.objectContaining({ from: "public-media", to: model, capabilities: [capability] }),
    ]);
  });

  it("requires a populated media mapping before saving a TTS account", async () => {
    renderScreen("codex", "out_of_pool", false, createQueryClient(), "audio.generate");
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Empty TTS");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-media");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("媒体账号至少需要一条完整的模型映射");
    expect(createApiRouteCredential).not.toHaveBeenCalled();
  });

  it.each([
    { presetId: "google-gemini-image", label: "Nano Banana", model: "gemini-2.5-flash-image" },
    { presetId: "google-nano-banana-pro", label: "Nano Banana Pro", model: "gemini-3-pro-image-preview" },
  ])("creates a $label account with its own Gemini image model and endpoint", async ({ presetId, label, model }) => {
    renderScreen("codex", "in_pool", false, createQueryClient(), "image.generate");
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("创建 账号预设"), presetId);
    expect(screen.getByLabelText("创建 账号预设")).toHaveValue(presetId);
    expect(within(screen.getByLabelText("创建 账号预设")).getByRole("option", { selected: true })).toHaveTextContent(label);
    expect(screen.getByLabelText("接口格式")).toHaveValue("gemini");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue(model);
    expect(screen.getByLabelText("图片上游端点")).toHaveValue(`https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent`);
    await userEvent.type(screen.getByLabelText("API Key"), "test-google-image-key");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const input = vi.mocked(createApiRouteCredential).mock.calls[0][0];
    expect(input.interface_format).toBe("gemini");
    expect(input.base_url).toBe("https://generativelanguage.googleapis.com");
    expect(JSON.parse(input.model_mappings_json)).toEqual([
      { from: model, to: model, capabilities: ["image.generate"] },
    ]);
  });

  it("keeps Nano Banana Pro selected when editing accounts on the shared Google base URL", async () => {
    const account = { ...credentialsFixture[1], config_json: JSON.stringify({
      base_url: "https://generativelanguage.googleapis.com", interface_format: "gemini",
      model_mappings: [{ from: "gemini-3-pro-image-preview", to: "gemini-3-pro-image-preview", capabilities: ["image.generate"] }],
    }) };
    vi.mocked(listRouteCredentials).mockResolvedValue([account]);
    poolStateByPlatform.set("codex", [account.id]);
    renderScreen("codex", "in_pool", false, createQueryClient(), "image.generate");
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    expect(screen.getByLabelText("编辑 账号预设")).toHaveValue("google-nano-banana-pro");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gemini-3-pro-image-preview");
    await userEvent.selectOptions(screen.getByLabelText("编辑 账号预设"), "google-gemini-image");
    expect(screen.getByLabelText("编辑 账号预设")).toHaveValue("google-gemini-image");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gemini-2.5-flash-image");
  });

  it("uses image-specific protocols, provider presets and capability mappings when creating an image account", async () => {
    vi.mocked(listEnabledPluginPresets).mockResolvedValue([{
      id: "demo:primary", plugin_id: "demo", platform: "codex", label: "Text only",
      default_name: "Demo API", provider: "Demo", base_url: "https://demo.test/v1",
      interface_format: "openai", model_mappings: [],
    }]);
    renderScreen("codex", "in_pool", false, createQueryClient(), "image.generate");
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    const formats = screen.getByLabelText("接口格式");
    expect(within(formats).queryByRole("option", { name: /Chat Completions|Responses|Claude Messages/ })).not.toBeInTheDocument();
    expect(within(formats).getByRole("option", { name: /OpenAI.*图片|OpenAI Images/ })).toBeInTheDocument();
    expect(within(formats).getByRole("option", { name: /Gemini.*图片/ })).toBeInTheDocument();
    const presets = screen.getByLabelText("创建 账号预设");
    expect(within(presets).queryByRole("option", { name: /Text only/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("tab", { name: "ClaudeCode 专用映射" })).not.toBeInTheDocument();
    expect(within(presets).getByRole("option", { name: /GPT Image/ })).toBeInTheDocument();
    expect(within(presets).getAllByRole("option", { name: /Gemini.*图片/ })).toHaveLength(2);
    expect(within(presets).getByRole("option", { name: /豆包.*Seedream/ })).toBeInTheDocument();
    await userEvent.selectOptions(presets, "openai-image");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.openai.com/v1");
    expect(formats).toHaveValue("openai");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gpt-image-1");
    expect(screen.getByLabelText("图片上游端点")).toHaveValue("https://api.openai.com/v1/images/generations");
    expect(screen.queryByText(/上下文与推理程度会写进 Codex/)).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/推理程度 |上下文窗口|声明支持 1M/)).not.toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("API Key"), "test-image-only-key");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const input = vi.mocked(createApiRouteCredential).mock.calls[0][0];
    expect(input.interface_format).toBe("openai");
    expect(JSON.parse(input.model_mappings_json)).toEqual([
      { from: "gpt-image-1", to: "gpt-image-1", capabilities: ["image.generate"] },
    ]);
    expect(input.request_brotli_compression).toBeUndefined();
    expect(input.content_rejection_compat).toBeUndefined();
    expect(input.force_reasoning_content).toBeUndefined();
    expect(input.responses_custom_tool_compat).toBeUndefined();
  });

  it("applies the Gemini and Seedream image presets without using text protocols", async () => {
    renderScreen("codex", "in_pool", false, createQueryClient(), "image.generate");
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("创建 账号预设"), "google-gemini-image");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://generativelanguage.googleapis.com");
    expect(screen.getByLabelText("接口格式")).toHaveValue("gemini");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gemini-2.5-flash-image");
    expect(screen.getByLabelText("图片上游端点")).toHaveValue("https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image:generateContent");
    await userEvent.selectOptions(screen.getByLabelText("创建 账号预设"), "volcengine-seedream");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://ark.cn-beijing.volces.com/api/v3");
    expect(screen.getByLabelText("接口格式")).toHaveValue("openai");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("doubao-seedream-4-0-250828");
    expect(screen.getByLabelText("图片上游端点")).toHaveValue("https://ark.cn-beijing.volces.com/api/v3/images/generations");
  });

  it.each(["image.generate", "video.generate", "audio.generate"])("does not expose text compatibility settings when creating %s accounts", async (capability) => {
    renderScreen("codex", "in_pool", false, createQueryClient(), capability);
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("tab", { name: "高级" }));
    expect(screen.queryByLabelText(/Brotli|内容过滤兼容|强制回传推理内容|兼容 custom 工具|每轮追加纠偏提醒/)).not.toBeInTheDocument();
    expect(screen.queryByText(/压缩发往上游|明文推理兼容|密文清理/)).not.toBeInTheDocument();
    expect(screen.queryByLabelText("创建 User-Agent")).not.toBeInTheDocument();
    await openFormTab("请求处理");
    expect(screen.getByLabelText("创建 User-Agent")).toBeInTheDocument();
    expect(screen.queryByLabelText(/Brotli|内容过滤兼容|强制回传推理内容|兼容 custom 工具|每轮追加纠偏提醒/)).not.toBeInTheDocument();
  });

  it("keeps image edits on an image protocol and preserves hidden general settings", async () => {
    const config = {
      base_url: "https://api.openai.com/v1", interface_format: "openai",
      model_mappings: [{ from: "gpt-image-1", to: "gpt-image-1", capabilities: ["image.generate"] }],
      request_brotli_compression: "on", content_rejection_compat: "trim_old_tool_outputs",
      force_reasoning_content: true, turn_reminder: true, turn_reminder_text: "preserve existing text setting",
    };
    const account = { ...credentialsFixture[1], config_json: JSON.stringify(config) };
    vi.mocked(listRouteCredentials).mockResolvedValue([account]);
    poolStateByPlatform.set("codex", [account.id]);
    renderScreen("codex", "in_pool", false, createQueryClient(), "image.generate");
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    expect(within(screen.getByLabelText("编辑接口格式")).queryByRole("option", { name: /Chat Completions|Responses|Claude Messages/ })).not.toBeInTheDocument();
    expect(screen.getByLabelText("编辑图片上游端点")).toHaveValue("https://api.openai.com/v1/images/generations");
    await userEvent.click(screen.getByRole("tab", { name: "高级" }));
    expect(screen.queryByLabelText(/Brotli|内容过滤兼容|强制回传推理内容|兼容 custom 工具|每轮追加纠偏提醒|图片超限兼容|内联远程图片/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const saved = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(saved.interface_format).toBe("openai");
    expect(saved.model_mappings[0].capabilities).toContain("image.generate");
    expect(saved.request_brotli_compression).toBe("on");
    expect(saved.content_rejection_compat).toBe("trim_old_tool_outputs");
    expect(saved.force_reasoning_content).toBe(true);
    expect(saved.turn_reminder_text).toBe("preserve existing text setting");
  });

  function mockProviderPackage() {
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "demo", stored_ids: ["absent:main"], warnings: [], providers: [{
      id: "demo:main", label: "Demo Relay", kind: "api", pack_id: "demo", available: true,
      hosts: [{hostname: "api.example.com", include_subdomains: false}], presets: [], template_version: 1,
      features: [{ id: "wallet", kind: "balance", enabled_by_default: false, recommended: "sub2api", drivers: ["new_api", "sub2api"] }],
    }] });
    vi.mocked(matchAccountProvider).mockResolvedValue({revision: "demo", status: "unique", selected: "demo:main", candidates: ["demo:main"], reason: "exact_host"});
    vi.mocked(previewAccountProvider).mockResolvedValue({revision: "demo", template_version: 1, base_revision: "row", conflicts: [], changes: [{id: "provider",before:"custom",after:"demo:main"}]});
  }

  it("applies only checked provider reviews and reports conflicts per account", async () => {
    mockProviderPackage();
    const accounts = ["A", "B", "C"].map((name) => ({ ...credentialsFixture[1], id: name, display_name: `Relay ${name}` }));
    vi.mocked(listRouteCredentials).mockResolvedValue(accounts);
    vi.mocked(applyAccountProvider).mockRejectedValueOnce({ code: "provider.preview_stale" }).mockResolvedValueOnce("C");
    renderScreen();
    for (const row of accounts) await userEvent.click(await screen.findByLabelText(`选择 ${row.display_name}`));
    await userEvent.click(await screen.findByRole("button", { name: "预览供应商配置" }));
    const review = within(await screen.findByRole("dialog", { name: "预览供应商配置" }));
    const apply = await review.findByRole("button", { name: "应用到 0 个账号" });
    expect(apply).toBeDisabled();
    for (const row of accounts) expect(await review.findByLabelText(`应用到 ${row.display_name}`)).not.toBeChecked();
    expect(applyAccountProvider).not.toHaveBeenCalled();
    await userEvent.click(review.getByLabelText("应用到 Relay A"));
    await userEvent.click(review.getByLabelText("应用到 Relay C"));
    await userEvent.click(review.getByRole("button", { name: "应用到 2 个账号" }));
    expect(await review.findByText("已应用")).toBeInTheDocument();
    expect(review.getByText(/配置已变化/)).toBeInTheDocument();
    const applied = vi.mocked(applyAccountProvider).mock.calls.map(([draft]) => draft);
    expect(applied.map((draft) => draft.credential_id)).toEqual(["A", "C"]);
    expect(applied[0]).toMatchObject({ provider: "demo:main", base_revision: "row", changes: [] });
    expect(JSON.stringify(applied)).not.toContain("sk-test");
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("drops credentials and manual provider selection when cancelling an API draft without dropping the URL", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("API 账号来源"), "packycode");
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "fixture-key" } });
    fireEvent.change(screen.getByLabelText("Base URL"), { target: { value: "https://example.test/v1" } });
    await userEvent.click(screen.getByRole("button", { name: "关闭新增账号" }));
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    expect(screen.getByLabelText("API Key")).toHaveValue("");
    expect(screen.getByLabelText("API 账号来源")).toHaveValue("");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://example.test/v1");
  });

  it("resolves an immediate create before the provider debounce has finished", async () => {
    mockProviderPackage();
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    fireEvent.change(screen.getByLabelText("API 账号名称"), { target: { value: "Fast" } });
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "fixture-key" } });
    fireEvent.change(screen.getByLabelText("Base URL"), { target: { value: "https://api.example.com/v1" } });
    fireEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    expect(vi.mocked(createApiRouteCredential).mock.calls[0][0].provider).toBe("demo:main");
    expect(vi.mocked(createApiRouteCredential).mock.calls[0][1]?.provider).toBe("demo:main");
  });

  it("prefills the registered provider only for a new account and keeps queries off", async () => {
    mockProviderPackage();
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    fireEvent.change(screen.getByLabelText("Base URL"), { target: {value: "https://api.example.com/v1"} });
    await waitFor(()=>expect(screen.getByLabelText("API 账号来源")).toHaveValue("demo:main"));
    expect(screen.queryByRole("option",{name:/absent:main/})).not.toBeInTheDocument();
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.example.com/v1");
    await userEvent.type(screen.getByLabelText("API 账号名称"),"Relay");
    await userEvent.type(screen.getByLabelText("API Key"),"fixture-key");
    await userEvent.click(screen.getByRole("button",{name:"保存账号"}));
    await waitFor(()=>expect(createApiRouteCredential).toHaveBeenCalled());
    const [input,review] = vi.mocked(createApiRouteCredential).mock.calls[0];
    expect(input).toMatchObject({provider:"demo:main",relay_balance_provider:null});
    expect(review).toMatchObject({provider:"demo:main",selection:"auto",revision:"demo",changes:[]});
    expect(JSON.stringify(vi.mocked(previewAccountProvider).mock.calls)).not.toContain("fixture-key");
  });

  it("Xingchi preset stages one opt-in transform and a wallet without granting or running a request", async () => {
    const { providers, provider_presets: [preset] } = xingchi.contributes;
    const [def] = providers;
    const id = `${xingchi.id}:${def.id}`;
    const driver = `${id}:wallet`;
    const presetId = `${xingchi.id}:${preset.id}`;
    vi.mocked(listEnabledPluginPresets).mockResolvedValue([{ ...preset, id: presetId, plugin_id: xingchi.id }]);
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "r1", stored_ids: [], warnings: [], providers: [{
      id, kind: "api", pack_id: xingchi.id, label: def.label, available: true, template_version: def.template_version,
      hosts: def.hosts.map(host => ({ ...host, include_subdomains: false })), presets: [presetId],
      features: [
        { id: "responses", label: def.features[0].label, kind: "pipeline", enabled_by_default: false,
          targets: [{ lane: "request", plugin_id: "pack:xingchi", fields: ["auto_summary"] }] },
        { id: "wallet", label: def.features[1].label, kind: "balance", enabled_by_default: false,
          drivers: [driver], recommended: driver, handler: "wallet", requests: [] },
      ],
    }] });
    vi.mocked(matchAccountProvider).mockImplementation(async ({ base_url }) => base_url === preset.base_url
      ? { revision: "r1", status: "unique", selected: id, candidates: [id], reason: "exact_host" }
      : { revision: "r1", status: "none", selected: null, candidates: [], reason: "" });
    vi.mocked(previewAccountProvider).mockResolvedValue({ revision: "r1", template_version: 1, base_revision: "new", conflicts: [], changes: [] });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("创建 账号预设"), presetId);
    expect(screen.getByLabelText("Base URL")).toHaveValue(preset.base_url);
    expect(screen.getByLabelText("接口格式")).toHaveValue("openai-responses");
    const toggle = await screen.findByLabelText("启用 星驰 Responses 兼容");
    expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "fixture-xingchi" } });
    await openFormTab("高级");
    expect(screen.getByLabelText("创建 余额查询 关闭")).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByLabelText("创建 余额查询 星驰余额与用量"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledOnce());
    const [input, review] = vi.mocked(createApiRouteCredential).mock.calls[0];
    expect(input).toMatchObject({ provider: id, interface_format: "openai-responses", relay_balance_provider: null });
    expect(review?.changes).toEqual([{ id: "responses", enabled: true }, { id: "wallet", enabled: true, driver, settings: {} }]);
    expect(grantAccountProviderFeature).not.toHaveBeenCalled();
    expect(runAccountProviderFeature).not.toHaveBeenCalled();
  });

  it("previews the selected custom balance configuration only when the provider declares it", async () => {
    mockProviderPackage();
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "demo", stored_ids: [], warnings: [], providers: [{
      id: "demo:main", label: "Demo Relay", kind: "api", pack_id: "demo", available: true,
      hosts: [], presets: [], template_version: 1, features: [{ id: "wallet", kind: "balance",
        enabled_by_default: false, drivers: ["custom", "new_api"], recommended: "custom" }],
    }] });
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    fireEvent.change(screen.getByLabelText("API 账号名称"), { target: { value: "Custom" } });
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "fixture-key" } });
    fireEvent.change(screen.getByLabelText("Base URL"), { target: { value: "https://api.example.com/v1" } });
    await openFormTab("高级");
    await userEvent.click(await screen.findByLabelText("创建 余额查询 自定义"));
    fireEvent.change(screen.getByLabelText("创建 余额查询请求 URL"), { target: { value: "https://api.example.com/usage" } });
    fireEvent.change(screen.getByLabelText("创建 余额查询剩余额度路径"), { target: { value: "data.balance" } });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const [input, review] = vi.mocked(createApiRouteCredential).mock.calls[0];
    expect(input.relay_balance_provider).toBeNull();
    expect(review?.changes).toEqual([{ id: "wallet", enabled: true, driver: "custom",
      settings: { provider: "custom", endpoint: "https://api.example.com/usage", remaining_path: "data.balance" } }]);
    expect(JSON.stringify(vi.mocked(previewAccountProvider).mock.calls)).not.toContain("fixture-key");
  });

  it("preserves unavailable balance settings during unrelated edits and never queries them", async () => {
    const block = { driver_id: "gone:main:wallet", settings: { region: 2 } };
    const row = { ...credentialsFixture[1], config_json: JSON.stringify({ base_url: "https://api.example.com/v1",
      interface_format: "openai", model_mappings: [], relay_balance: block }) };
    vi.mocked(listRouteCredentials).mockResolvedValue([row]);
    vi.mocked(updateRouteCredential).mockResolvedValue(row);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    expect(screen.getByText(/不可用.*gone:main:wallet/)).toBeVisible();
    expect(screen.queryByRole("button", { name: "立即查询" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    expect(JSON.parse(vi.mocked(updateRouteCredential).mock.calls.at(-1)![1].config_json).relay_balance).toEqual(block);
  });

  function mockRecipe() {
    mockProviderPackage();
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "demo", stored_ids: [], warnings: [], providers: [{
      id: "demo:main", label: "Demo Relay", kind: "api", pack_id: "demo", available: true,
      hosts: [], presets: [], template_version: 1, features: [{ id: "tools", kind: "pipeline", label: "工具转换",
        enabled_by_default: true, targets: [{ lane: "request", plugin_id: "builtin.request.customToolCompat", fields: [] }] }],
    }] });
  }

  it("lets a new account opt out of an identified provider recipe", async () => {
    mockRecipe();
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    fireEvent.change(screen.getByLabelText("API 账号名称"), { target: { value: "No recipe" } });
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "fixture-key" } });
    const item = await screen.findByRole("checkbox", { name: "启用 工具转换" });
    expect(item).toBeChecked();
    await userEvent.click(item);
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    expect(vi.mocked(createApiRouteCredential).mock.calls[0][1]?.changes).toEqual([]);
  });

  it("stages a provider action only for the edited account without granting or running", async () => {
    mockProviderPackage();
    const account = { ...credentialsFixture[1], provider: "demo:main" };
    vi.mocked(listRouteCredentials).mockResolvedValue([account]);
    vi.mocked(updateRouteCredential).mockResolvedValue(account);
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision: "demo", stored_ids: [], warnings: [], providers: [{
      id: "demo:main", label: "Demo Relay", kind: "api", pack_id: "demo", available: true, hosts: [], presets: [], template_version: 1,
      features: [{ id:"redeem",label:"领取",kind:"action",handler:"go",enabled_by_default:false,requests:[] }],
    }] });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
    try {
      renderScreen();
      await userEvent.click(await screen.findByRole("button", {name:"编辑 API Account"}));
      await userEvent.click(await screen.findByRole("switch", {name:"Enable 领取"}));
      expect(previewAccountProvider).not.toHaveBeenCalled();
      await userEvent.click(screen.getByRole("button",{name:"保存修改"}));
      await waitFor(()=>expect(updateRouteCredential).toHaveBeenCalled());
      expect(vi.mocked(updateRouteCredential).mock.calls[0][2]).toMatchObject({ credential_id: account.id, changes:[{id:"redeem",enabled:true}] });
      expect(confirm).toHaveBeenCalledOnce();
    } finally { confirm.mockRestore(); }
  });

  it("stages only checked recipe targets and lets later account edits win", async () => {
    mockRecipe();
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    const item = await screen.findByRole("checkbox", { name: "启用 工具转换" });
    expect(item).not.toBeChecked();
    await userEvent.click(item);
    await userEvent.click(screen.getByRole("button", { name: "查看差异" }));
    await userEvent.click(await screen.findByRole("button", { name: "应用到此账号" }));
    expect(vi.mocked(previewAccountProvider).mock.calls[0][0].changes).toEqual([{ id: "tools", enabled: true }]);
    await openFormTab("请求处理");
    const toggle = screen.getByRole("switch", { name: /工具转换/ });
    expect(toggle).toBeChecked();
    await userEvent.click(toggle);
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const [, input, review] = vi.mocked(updateRouteCredential).mock.calls[0];
    expect(JSON.parse(input.config_json).pipeline.request.chain).toContainEqual(expect.objectContaining({ id: "builtin.request.customToolCompat", enabled: false }));
    expect(review).toMatchObject({ pipeline_materialized: true, base_revision: "row" });
  });

  it("only previews and stages an existing account after explicit choices", async () => {
    mockProviderPackage();
    renderScreen();
    await userEvent.click(await screen.findByRole("button",{name:"编辑 API Account"}));
    const view=await screen.findByRole("button",{name:"查看差异"});
    expect(screen.getByLabelText("编辑 API 账号来源")).toHaveValue("custom");
    expect(previewAccountProvider).not.toHaveBeenCalled();
    await userEvent.click(view);
    await userEvent.click(await screen.findByRole("button",{name:"应用到此账号"}));
    expect(screen.getByLabelText("编辑 API 账号来源")).toHaveValue("demo:main");
    expect(updateRouteCredential).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button",{name:"保存修改"}));
    await waitFor(()=>expect(updateRouteCredential).toHaveBeenCalled());
    expect(vi.mocked(updateRouteCredential).mock.calls[0][2]).toMatchObject({credential_id:"cred-api-1",base_revision:"row",provider:"demo:main"});
  });

  it("creates and edits API account provider independently of the wire protocol", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("API 账号来源"), "packycode");
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Relay source");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-provider");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    expect(vi.mocked(createApiRouteCredential).mock.calls[0][0]).toEqual(expect.objectContaining({ provider: "packycode", interface_format: "openai" }));
  });

  it("shows provider badges and filters account kinds and providers in the server query", async () => {
    const official = { ...credentialsFixture[0], platform: "codex", provider: "claude", display_name: "Subscription source" };
    const api = { ...credentialsFixture[1], provider: "openrouter", display_name: "Relay source" };
    vi.mocked(listRouteCredentials).mockResolvedValue([official, api]);
    // 模拟服务端按 kind/provider 过滤：查询参数生效时页面只返回命中的账号。
    vi.mocked(listRouteCredentialPage).mockImplementation(async (input) => {
      const scoped = [official, api]
        .filter((credential) => !input.kind || credential.kind === input.kind)
        .filter((credential) => !input.provider || credential.provider === input.provider);
      return {
        items: scoped,
        total: scoped.length,
        page: 1,
        page_count: 1,
        page_size: input.page_size,
        previous_page_account_id: null,
        next_page_account_id: null,
        official_account_count: [official, api].filter((credential) => credential.kind === "official").length,
        filter_options: [],
      };
    });
    // 账号来源徽标默认不显示；开启「显示内容自定义 → 账号来源」后才出现。
    window.localStorage.setItem(
      "ai-switch.account-display-preferences",
      JSON.stringify({ showProvider: true }),
    );
    renderScreen();
    expect(await screen.findByTitle("账号来源：Claude")).toBeInTheDocument();
    expect(screen.getByTitle("账号来源：OpenRouter")).toBeInTheDocument();
    // 紧凑供应商条件同时限定账号类型和来源。
    await selectProviderFilter("OpenRouter");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ kind: "api", provider: "openrouter" })));
    expect(screen.getByRole("combobox", { name: "账号来源筛选" })).toHaveAccessibleDescription("OpenRouter");
    expect(screen.queryByRole("button", { name: "编辑 Subscription source" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "编辑 Relay source" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "编辑 Relay source" }));
    expect(screen.getByLabelText("编辑 API 账号来源")).toHaveValue("openrouter");
    await userEvent.selectOptions(screen.getByLabelText("编辑 API 账号来源"), "custom");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    expect(vi.mocked(updateRouteCredential).mock.calls[0][1].provider).toBe("custom");
    // 显式选择全部；官方供应商同时带类型与来源。
    await selectProviderFilter("全部");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ kind: null, provider: null })));
    await selectProviderFilter("Claude");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ kind: "official", provider: "claude" })));
    await waitFor(() => expect(screen.queryByRole("button", { name: "编辑 Relay source" })).not.toBeInTheDocument());
  });

  it.each([undefined, "image.generate", "video.generate", "audio.generate"])("keeps compact supplier conditions outside the scrolling list for %s", async (capability) => {
    renderScreen("codex", "out_of_pool", false, createQueryClient(), capability);
    await screen.findByText("Team Account");
    const toolbar = screen.getByTestId("account-workspace-toolbar");
    const conditions = within(toolbar).getByRole("group", { name: "账号筛选条件" });
    expect(within(conditions).getByRole("combobox", { name: "账号来源筛选" })).toHaveAccessibleDescription("全部");
    expect(within(conditions).getByRole("button", { name: "打开账号筛选" })).toHaveTextContent("批次：全部");
    expect(within(screen.getByTestId("account-workspace-scroll-region")).queryByRole("group", { name: "账号筛选条件" })).not.toBeInTheDocument();
    expect(within(toolbar).getByRole("group", { name: "账号列表操作" })).toContainElement(screen.getByRole("button", { name: "新增账号" }));
    expect(toolbar).toHaveClass("flex-wrap");
  });

  it("supports batch filter selection, Escape focus restoration and clearing", async () => {
    renderScreen();
    await screen.findByText("Team Account");
    const trigger = screen.getByRole("button", { name: "打开账号筛选" });
    await userEvent.click(trigger);
    await userEvent.click(screen.getByRole("menuitemcheckbox", { name: "筛选 Codex Batch" }));
    expect(trigger).toHaveTextContent("批次：Codex Batch");
    expect(screen.getByRole("menuitemcheckbox", { name: "筛选 Codex Batch" })).toHaveAttribute("aria-checked", "true");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu", { name: "账号筛选" })).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
    await userEvent.click(trigger);
    await userEvent.click(screen.getByRole("menuitem", { name: "清空账号筛选" }));
    expect(trigger).toHaveTextContent("批次：全部");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ filters: [], page: 1 })));
    await userEvent.click(screen.getByRole("button", { name: "搜索账号" }));
    expect(screen.queryByRole("menu", { name: "账号筛选" })).not.toBeInTheDocument();
  });

  it("searches all account pages by keyword and clears the query on Escape", async () => {
    renderScreen();
    await screen.findByText("Team Account");

    await userEvent.click(screen.getByRole("button", { name: "搜索账号" }));
    const search = screen.getByRole("searchbox", { name: "账号关键词" });
    expect(search).toHaveFocus();
    await userEvent.type(search, " team@example.com ");
    await waitFor(() =>
      expect(listRouteCredentialPage).toHaveBeenLastCalledWith(
        expect.objectContaining({ keyword: "team@example.com", page: 1 }),
      ),
    );
    expect(await screen.findByRole("button", { name: "编辑 Team Account" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "编辑 API Account" })).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: "unmatched-batch" } });
    expect(await screen.findByText("没有匹配的账号")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "搜索账号" })).toHaveFocus();
    expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();
    await waitFor(() =>
      expect(listRouteCredentialPage).toHaveBeenLastCalledWith(
        expect.objectContaining({ keyword: null, page: 1 }),
      ),
    );
  });

  it.each(["image.generate", "video.generate", "audio.generate"])("edits request processing on a %s account without showing text settings", async capability => {
    const api = { ...credentialsFixture[1], config_json: JSON.stringify({
      base_url: "https://api.example.com/v1", interface_format: "openai", headers: { "User-Agent": "MediaBot" },
      model_mappings: [{ from: "media-v1", to: "media-v1", capabilities: [capability] }],
    }) };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    poolStateByPlatform.set("codex", [api.id]);
    renderScreen("codex", "in_pool", false, createQueryClient(), capability);
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("请求处理");
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
    await userEvent.click(screen.getByRole("tab", { name: "Request" }));
    await userEvent.click(screen.getByRole("button", { name: "Configure 请求头设置" }));
    fireEvent.change(screen.getByLabelText("请求头设置 User-Agent"), { target: { value: "MediaBot/2" } });
    await openFormTab("高级");
    expect(screen.queryByLabelText(/Brotli|内容过滤兼容|强制回传推理内容|编辑 User-Agent/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const saved = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(saved.pipeline.request.chain[0].config.user_agent).toBe("MediaBot/2");
    expect(saved.headers).toBeUndefined();
  });

  it.each(["disable", "remove", "passthrough"])("does not restore recovery middleware on save after %s", async action => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    const lane = within(screen.getByRole("region", { name: "Failures & interruptions" }));
    if (action === "disable") await userEvent.click(lane.getByRole("switch", { name: "Enable plugin 失败重试" }));
    if (action === "remove") await userEvent.click(lane.getByRole("button", { name: "Remove plugin 失败重试" }));
    if (action === "passthrough") await userEvent.click(lane.getByRole("button", { name: "Raw passthrough" }));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const saved = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    const retry = saved.pipeline.recovery.chain.find((item: { id: string }) => item.id === "builtin.recovery.retry");
    if (action === "remove") expect(retry).toBeUndefined();
    if (action === "disable") expect(retry).toMatchObject({ enabled: false, config: { retry_count: 2 } });
    if (action === "passthrough") {
      expect(saved.pipeline.recovery.mode).toBe("passthrough");
      expect(retry.config.retry_count).toBe(2);
    }
    expect(saved.failure_policy).toBeUndefined();
  });

  it("edits a request pipeline and persists the selected middleware with the account", async () => {
    vi.mocked(listBuiltinPlugins).mockResolvedValue([{
      id: "builtin.request.compression",
      name: "请求压缩",
      description: "压缩请求体",
      lane: "request",
      kind: "transform",
      config_fields: [{ key: "mode", label: "模式", kind: "select" }],
    }]);
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);
    renderScreen();
    await screen.findByText("Team Account");
    await userEvent.click(screen.getByRole("button", { name: "编辑 Team Account" }));
    await userEvent.click(await screen.findByRole("tab", { name: "请求处理" }));
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
    await userEvent.click(screen.getByRole("tab", { name: "Request" }));
    await waitFor(() => expect(screen.getAllByRole("button", { name: "添加中间件" }).some((button) => !button.hasAttribute("disabled"))).toBe(true));
    await userEvent.click(screen.getAllByRole("button", { name: "添加中间件" }).find((button) => !button.hasAttribute("disabled"))!);
    await userEvent.click(await screen.findByRole("button", { name: "添加 请求压缩" }));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls.at(-1)?.[1];
    const config = JSON.parse(payload?.config_json ?? "{}");
    expect(config.pipeline.request.chain.some((item: { id: string }) => item.id === "builtin.request.compression")).toBe(true);
  });

  it("keeps the compact provider condition available across window resizes", async () => {
    renderScreen();
    await screen.findByText("Team Account");
    const provider = screen.getByRole("combobox", { name: "账号来源筛选" });
    await selectProviderFilter("OpenRouter");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ kind: "api", provider: "openrouter", page: 1 })));
    act(() => { window.dispatchEvent(new Event("resize")); });
    expect(provider).toHaveAccessibleDescription("OpenRouter");
    await selectProviderFilter("全部");
    await waitFor(() => expect(listRouteCredentialPage).toHaveBeenLastCalledWith(expect.objectContaining({ kind: null, provider: null, page: 1 })));
  });

  it("media create screens do not offer official subscription imports", async () => {
    renderScreen("codex", "out_of_pool", false, createQueryClient(), "video.generate");
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    expect(screen.queryByRole("button", { name: "批量导入" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "导入其他客户端" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "API 账号" })).toBeInTheDocument();
  });

  it("imports subscriptions without asking for a platform — vendor comes from each entry", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "批量导入" }));
    expect(screen.queryByLabelText("官方订阅来源")).not.toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("导入批量名称"), "Claude subscriptions");
    await userEvent.clear(screen.getByLabelText("账号 JSON"));
    fireEvent.change(screen.getByLabelText("账号 JSON"), { target: { value: '{"type":"claude","access_token":"at-test"}' } });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(importOfficialRouteCredentialsFromText).toHaveBeenCalledWith({
      text: '{"type":"claude","access_token":"at-test"}',
      batch_name: "Claude subscriptions",
    }));
  });

  it("shows readable interface format labels for OpenAI and Claude options", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

    const formatSelect = screen.getByLabelText("接口格式");
    expect(screen.queryByText("Claude Messages（兼容）")).not.toBeInTheDocument();
    expect(within(formatSelect).getAllByRole("option").map((option) => option.getAttribute("value"))).toEqual([
      "openai",
      "openai-responses",
      "anthropic",
      "gemini",
    ]);
    expect(within(formatSelect).getByRole("option", { name: "OpenAI Chat Completions" })).toHaveValue(
      "openai",
    );
    expect(within(formatSelect).getByRole("option", { name: "OpenAI Responses" })).toHaveValue(
      "openai-responses",
    );
    expect(within(formatSelect).getByRole("option", { name: "Claude Messages" })).toHaveValue("anthropic");
    expect(within(formatSelect).getByRole("option", { name: "Gemini" })).toHaveValue("gemini");
  });

  it("shows four upstream interface formats for Claude API accounts", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

    const formatSelect = screen.getByLabelText("接口格式");
    expect(within(formatSelect).getAllByRole("option").map((option) => option.getAttribute("value"))).toEqual([
      "openai",
      "openai-responses",
      "anthropic",
      "gemini",
    ]);
    expect(screen.queryByLabelText("兼容 custom 工具（Responses 中转）")).not.toBeInTheDocument();
  });

  it("keeps Gemini API accounts Gemini-only without protocol controls", async () => {
    renderScreen("gemini");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

    expect(screen.queryByLabelText("接口格式")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("兼容 custom 工具（Responses 中转）")).not.toBeInTheDocument();
  });

  it("creates an API route credential with interface format and model mappings", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Upstream API");
    await userEvent.type(screen.getByLabelText("API Key"), "c2stMQ==");
    await userEvent.click(screen.getByLabelText("Base64 解码 API Key"));
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5");
    fireEvent.change(screen.getByLabelText("上游模型 1"), {
      target: { value: "up-gpt" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith({
        platform: "codex",
        display_name: "Upstream API",
        api_key: "sk-1",
        base_url: "https://api.upstream.test/v1",
        interface_format: "openai-responses",
        model_mappings_json: "[{\"from\":\"gpt-5\",\"to\":\"up-gpt\"}]",
        fetched_models_json: "[]",
        preview_json: null,
        batch_id: null,
        responses_custom_tool_compat: false,
        user_agent: null,
        relay_balance_provider: null,
      }),
    );
  });

  it("adds a newly created API account to the selected pool by default", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    expect(screen.getByLabelText("创建后加入当前分组")).toBeChecked();
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Pooled API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-pooled");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).toHaveBeenCalledWith(
        expect.objectContaining({
          platform: "codex",
          group_id: "codex-out",
          account_ids: expect.arrayContaining(["cred-api-1"]),
        }),
      ),
    );
    expect(screen.getByTitle(/^未入池/)).toHaveAttribute("aria-pressed", "true");
  });

  it("keeps a newly created API account out of the pool when unchecked", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByLabelText("创建后加入当前分组"));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Unpooled API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-unpooled");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(moveRoutePoolGroupMembers).not.toHaveBeenCalled(),
    );
    expect(screen.getByTitle(/^未入池/)).toHaveAttribute("aria-pressed", "true");
  });

  it("creates an API route credential with custom User-Agent", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "UA API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-ua");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    const tabs = within(screen.getByRole("tablist", { name: "新增账号分组" }));
    expect(tabs.getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["基础", "请求处理", "高级"]);
    await openFormTab("请求处理");
    expect(screen.getByText(/请求头设置插件：填写 User-Agent 后会自动添加到新账号/)).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("创建 User-Agent 预设"), "grok-workspace");
    await openFormTab("高级");
    expect(screen.queryByLabelText("创建 User-Agent")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "UA API",
          user_agent: "xai-grok-workspace/0.2.93",
        }),
      ),
    );
  });

  it("creates an API route credential without placeholder model mappings by default", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    expect(screen.getByText(/上游只支持有限模型.*建议.*配置模型映射/)).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Plain API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-plain");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Plain API",
          model_mappings_json: "[]",
          fetched_models_json: "[]",
        }),
      ),
    );
  });

  it("fetches upstream models and one-click configures every Codex model in order", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Fetched API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-fetch");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.fetch.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "获取模型列表" }));

    await waitFor(() =>
      expect(fetchRouteModels).toHaveBeenCalledWith({
        base_url: "https://api.fetch.test/v1",
        api_key: "sk-fetch",
        interface_format: "openai",
      }),
    );
    expect(await screen.findByText(/已获取 2 个模型/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "一键设置" }));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Fetched API",
          model_mappings_json:
            "[{\"from\":\"gpt-4o\",\"to\":\"gpt-4o\"},{\"from\":\"gpt-5\",\"to\":\"gpt-5\"}]",
          fetched_models_json: JSON.stringify([
            { id: "gpt-4o", owned_by: "openai" },
            { id: "gpt-5", owned_by: "openai" },
          ]),
        }),
      ),
    );
  });

  it.each(["claude", "gemini", "grok"] as const)(
    "only shows one-click model setup under Codex, not %s",
    async (platform) => {
      renderScreen(platform);

      await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
      await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

      expect(screen.queryByRole("button", { name: "一键设置" })).not.toBeInTheDocument();
    },
  );

  it.each(["anthropic", "openai", "openai-responses"] as const)(
    "automatically adjusts the Codex Base URL when creating with %s",
    async (interfaceFormat) => {
      renderScreen();

      await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
      await userEvent.type(screen.getByLabelText("API 账号名称"), "Adjusted API");
      await userEvent.type(screen.getByLabelText("API Key"), "sk-adjusted");
      await userEvent.clear(screen.getByLabelText("Base URL"));
      await userEvent.type(screen.getByLabelText("Base URL"), "https://gateway.test/proxy/v1");
      await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
      expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();

      await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");

      expect(screen.getByLabelText("Base URL")).toHaveValue("https://gateway.test/proxy");
      expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("已自动移除 Base URL 末尾的 /v1");
      expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("https://gateway.test/proxy");

      if (interfaceFormat !== "anthropic") {
        await userEvent.selectOptions(screen.getByLabelText("接口格式"), interfaceFormat);
        expect(screen.getByLabelText("Base URL")).toHaveValue("https://gateway.test/proxy/v1");
        expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("已自动恢复 Base URL 末尾的 /v1");
      }

      await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

      await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          base_url: interfaceFormat === "anthropic" ? "https://gateway.test/proxy" : "https://gateway.test/proxy/v1",
          interface_format: interfaceFormat,
        }),
      ));
      await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
      expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.example.com/v1");
      expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
    },
  );

  it.each(["create", "edit"] as const)(
    "does not restore an automatically adjusted Base URL after a manual change in %s",
    async (mode) => {
      renderScreen();
      const baseUrlLabel = mode === "create" ? "Base URL" : "编辑 Base URL";
      const formatLabel = mode === "create" ? "接口格式" : "编辑接口格式";

      await userEvent.click(await screen.findByRole("button", {
        name: mode === "create" ? "新增账号" : "编辑 API Account",
      }));
      await userEvent.selectOptions(screen.getByLabelText(formatLabel), "anthropic");
      expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toBeInTheDocument();

      await userEvent.clear(screen.getByLabelText(baseUrlLabel));
      await userEvent.type(screen.getByLabelText(baseUrlLabel), "https://custom.test/proxy");

      expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
      await userEvent.selectOptions(screen.getByLabelText(formatLabel), "openai-responses");
      expect(screen.getByLabelText(baseUrlLabel)).toHaveValue("https://custom.test/proxy");
      expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
    },
  );

  it.each(["create", "edit"] as const)(
    "keeps the Base URL adjustment aligned with the %s form lifecycle",
    async (mode) => {
      renderScreen();
      const openLabel = mode === "create" ? "新增账号" : "编辑 API Account";
      const formatLabel = mode === "create" ? "接口格式" : "编辑接口格式";
      const baseUrlLabel = mode === "create" ? "Base URL" : "编辑 Base URL";

      await userEvent.click(await screen.findByRole("button", { name: openLabel }));
      await userEvent.selectOptions(screen.getByLabelText(formatLabel), "anthropic");
      expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toBeInTheDocument();
      await userEvent.click(screen.getByRole("button", {
        name: mode === "create" ? "关闭新增账号" : "关闭编辑账号",
      }));
      await userEvent.click(await screen.findByRole("button", { name: openLabel }));

      if (mode === "create") {
        expect(screen.getByLabelText(baseUrlLabel)).toHaveValue("https://api.example.com");
        expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toBeInTheDocument();
        await userEvent.selectOptions(screen.getByLabelText(formatLabel), "openai");
        expect(screen.getByLabelText(baseUrlLabel)).toHaveValue("https://api.example.com/v1");
        expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("已自动恢复 Base URL 末尾的 /v1");
      } else {
        expect(screen.getByLabelText(baseUrlLabel)).toHaveValue("https://api.example.com/v1");
        expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
      }
    },
  );

  it("applies enabled plugin presets only to matching text accounts and preserves a typed name", async () => {
    const preset = {
      id: "demo:primary", plugin_id: "demo", platform: "codex", label: "Demo Relay",
      default_name: "Demo API", provider: "Demo", base_url: "https://demo.test/v1",
      interface_format: "openai-responses", model_mappings: [{ from: "local", to: "hosted" }],
    };
    vi.mocked(listEnabledPluginPresets).mockResolvedValue([
      preset, { ...preset, id: "demo:other", platform: "gemini", label: "Other relay" },
    ]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    const select = screen.getByLabelText("创建 账号预设");
    expect(await within(select).findByRole("option", { name: "Demo Relay（插件）" })).toHaveValue("demo:primary");
    expect(within(select).queryByRole("option", { name: /Other relay/ })).not.toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("API 账号名称"), "My relay");
    await userEvent.selectOptions(select, "demo:primary");
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("My relay");
    expect(screen.getByLabelText("Base URL")).toHaveValue(preset.base_url);
    expect(screen.getByLabelText("接口格式")).toHaveValue(preset.interface_format);
    expect(screen.getByLabelText("请求模型 1")).toHaveValue("local");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("hosted");
    await userEvent.type(screen.getByLabelText("API Key"), "test-only");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    expect(JSON.parse(vi.mocked(createApiRouteCredential).mock.calls[0][0].model_mappings_json)).toEqual(preset.model_mappings);
  });

  it("applies the AgentRouter preset to the create form", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    // Move the interface format off "openai" first, so the assertion below
    // proves the preset set it rather than passively matching the codex default.
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );

    expect(screen.getByLabelText("Base URL")).toHaveValue("https://agentrouter.org/v1");
    expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("接口格式")).toHaveValue("openai-responses");
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("AgentRouter");
    expect(screen.getByLabelText("请求模型 1")).toHaveValue("gpt-6.1-sol");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gpt-6.1-sol");
    expect(screen.getByLabelText("请求模型 2")).toHaveValue("gpt-6-astra");
    expect(screen.getByLabelText("上游模型 2")).toHaveValue("gpt-6-astra");
    expect(screen.getByLabelText("请求模型 3")).toHaveValue("claude-opus-5-5");
    expect(screen.getByLabelText("上游模型 3")).toHaveValue("claude-opus-5-5");
    expect(screen.getByLabelText("请求模型 4")).toHaveValue("deepseek-v4-flash");
    expect(screen.getByLabelText("上游模型 4")).toHaveValue("deepseek-v4-flash");
    expect(screen.queryByLabelText("请求模型 5")).not.toBeInTheDocument();
    expect(
      screen.getByText("已套用 AgentRouter 预设，通常只需填写 API Key。"),
    ).toBeInTheDocument();
  });

  it("keeps a name the user already typed when applying a preset", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "我的账号");
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );

    expect(screen.getByLabelText("API 账号名称")).toHaveValue("我的账号");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://agentrouter.org/v1");
  });

  it("applies the KKToken preset and names the provider in the hint", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(screen.getByLabelText("创建 账号预设"), "kktoken");

    expect(screen.getByLabelText("Base URL")).toHaveValue("https://kktoken.cc/v1");
    expect(screen.getByLabelText("接口格式")).toHaveValue("openai");
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("KKToken");
    expect(screen.getByLabelText("请求模型 1")).toHaveValue("claude-opus-5");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("claude-opus-5");
    expect(screen.queryByLabelText("请求模型 2")).not.toBeInTheDocument();
    // The hint follows the selected provider rather than hardcoding AgentRouter.
    expect(
      screen.getByText("已套用 KKToken 预设，通常只需填写 API Key。"),
    ).toBeInTheDocument();
  });

  it("replaces existing model mappings when applying a preset", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    // The create form starts with zero mapping rows, so add one to overwrite.
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "foo");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "bar");
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );

    expect(screen.getByLabelText("请求模型 1")).toHaveValue("gpt-6.1-sol");
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("gpt-6.1-sol");
    // The hand-typed row is gone rather than pushed below the preset rows.
    expect(screen.queryByDisplayValue("foo")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("请求模型 5")).not.toBeInTheDocument();
  });

  it("falls back to the custom option after the base url changes", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );
    expect(screen.getByLabelText("创建 账号预设")).toHaveValue("agentrouter-primary");

    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://other.example.com/v1");

    expect(screen.getByLabelText("创建 账号预设")).toHaveValue("");
    expect(
      screen.queryByText("已套用 AgentRouter 预设，通常只需填写 API Key。"),
    ).not.toBeInTheDocument();
  });

  it("creates an AgentRouter account from a preset on the Responses API", async () => {
    // The preset itself ships the Responses dialect, so saving must not ask
    // anything: there is no Chat Completions combination to warn about.
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );
    await userEvent.type(screen.getByLabelText("API Key"), "sk-agentrouter");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          platform: "codex",
          display_name: "AgentRouter",
          api_key: "sk-agentrouter",
          base_url: "https://agentrouter.org/v1",
          interface_format: "openai-responses",
          model_mappings_json:
            "[{\"from\":\"gpt-6.1-sol\",\"to\":\"gpt-6.1-sol\"},{\"from\":\"gpt-6-astra\",\"to\":\"gpt-6-astra\"},{\"from\":\"claude-opus-5-5\",\"to\":\"claude-opus-5-5\"},{\"from\":\"deepseek-v4-flash\",\"to\":\"deepseek-v4-flash\"}]",
        }),
      ),
    );
    expect(confirmSpy).not.toHaveBeenCalled();
    confirmSpy.mockRestore();
  });

  it("switches an AgentRouter gpt-6 account to Responses when saved on Chat Completions", async () => {
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );
    // The user overrides the preset back to Chat Completions, which is exactly
    // the combination that 400s once a client sends function tools.
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-agentrouter");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({ interface_format: "openai-responses" }),
      ),
    );
    expect(confirmSpy).toHaveBeenCalledWith(expect.stringContaining("gpt-6-astra"));
    confirmSpy.mockRestore();
  });

  it("keeps Chat Completions when the AgentRouter gpt-6 prompt is declined", async () => {
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(false);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-primary",
    );
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-agentrouter");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({ interface_format: "openai" }),
      ),
    );
    expect(confirmSpy).toHaveBeenCalled();
    confirmSpy.mockRestore();
  });

  it("switches an AgentRouter gpt-6 account to Responses when editing", async () => {
    const api = {
      ...credentialsFixture[1],
      platform: "codex" as const,
      display_name: "AgentRouter Chat API",
      config_json: JSON.stringify({
        base_url: "https://agentrouter.org/v1",
        interface_format: "openai",
        model_mappings: [{ from: "gpt-6-astra", to: "gpt-6-astra" }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);

    renderScreen();
    await userEvent.click(
      await screen.findByRole("button", { name: "编辑 AgentRouter Chat API" }),
    );
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.interface_format).toBe("openai-responses");
    expect(confirmSpy).toHaveBeenCalledWith(expect.stringContaining("gpt-6-astra"));
    confirmSpy.mockRestore();
  });

  it.each([
    ["minimax", "audio.generate"],
    ["kling", "video.generate"],
  ])("keeps the %s media dialect when an account is opened and saved", async (dialect, capability) => {
    const api = {
      ...credentialsFixture[1],
      platform: "codex" as const,
      display_name: "Media API",
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: dialect,
        model_mappings: [{ from: "media-1", to: "media-1", capabilities: [capability] }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Media API" }));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.interface_format).toBe(dialect);
  });

  it("shows an existing MiniMax audio dialect in the edit format select", async () => {
    const api = {
      ...credentialsFixture[1],
      platform: "codex" as const,
      display_name: "Media API",
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "minimax",
        model_mappings: [{ from: "speech-02", to: "speech-02", capabilities: ["audio.generate"] }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Media API" }));

    expect(screen.getByLabelText("编辑接口格式")).toHaveValue("minimax");
    expect(screen.getByRole("option", { name: "MiniMax" })).toBeInTheDocument();
  });

  it("hides the preset select on platforms without presets", async () => {
    // Claude and Codex both have presets now, so Gemini is what proves the
    // select is conditional rather than always rendered.
    renderScreen("gemini");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));

    expect(screen.queryByLabelText("创建 账号预设")).not.toBeInTheDocument();
  });

  it("applies the Claude preset, filling every role with one upstream model", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "agentrouter-claude",
    );

    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://ps.air-outer.com");
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("AgentRouter Claude");
    // All six role rows, including Subagent and the catch-all.
    for (const row of [1, 2, 3, 4, 5, 6]) {
      expect(screen.getByLabelText(`上游模型 ${row}`)).toHaveValue("claude-opus-5-5");
    }
    // 1M stays for the user to tick: an upstream without the tier answers 503.
    expect(screen.getByLabelText("声明支持 1M 1")).not.toBeChecked();
  });

  it("applies the GoRouter Claude preset to every role", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.selectOptions(
      screen.getByLabelText("创建 账号预设"),
      "gorouter-claude",
    );

    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://gorouter.app");
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("GoRouter");
    for (const row of [1, 2, 3, 4, 5, 6]) {
      expect(screen.getByLabelText(`上游模型 ${row}`)).toHaveValue("claude-opus-5");
    }
    expect(
      screen.getByText("已套用 GoRouter 预设，通常只需填写 API Key。"),
    ).toBeInTheDocument();
  });

  it("rejects the placeholder upstream model mapping before saving", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Bad API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-bad");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "upstream-model");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    expect((await screen.findAllByText(/upstream-model 只是示例占位/)).length).toBeGreaterThan(0);
    expect(createApiRouteCredential).not.toHaveBeenCalled();
  });

  it("creates multiple API keys as one batch", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Upstream API");
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "sk-one\nsk-two" },
    });
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createBatch).toHaveBeenCalledWith({
        name: "Upstream API 批量",
        source: "api_route_credentials",
        notes: null,
      }),
    );
    expect(createApiRouteCredential).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        display_name: "Upstream API 1",
        api_key: "sk-one",
        batch_id: "batch-api-1",
      }),
    );
    expect(createApiRouteCredential).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        display_name: "Upstream API 2",
        api_key: "sk-two",
        batch_id: "batch-api-1",
      }),
    );
  });

  it("recognizes an API key from a clipboard image and replaces the current input", async () => {
    const imageBlob = new Blob(["fake"], { type: "image/png" });
    const clipboardItem = {
      getType: vi.fn().mockResolvedValue(imageBlob),
      types: ["image/png"],
    };
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        read: vi.fn().mockResolvedValue([clipboardItem]),
      },
    });
    vi.mocked(recognizeApiKeysFromImageBlob).mockResolvedValue("sk-from-clipboard-123456");
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API Key"), "sk-old");
    await userEvent.click(screen.getByRole("button", { name: "OCR识别 API Key" }));

    await waitFor(() => expect(recognizeApiKeysFromImageBlob).toHaveBeenCalledWith(imageBlob));
    expect(screen.getByLabelText("API Key")).toHaveValue("sk-from-clipboard-123456");
  });

  it("falls back to a selected image file when the clipboard has no image", async () => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        read: vi.fn().mockResolvedValue([]),
      },
    });
    vi.mocked(recognizeApiKeysFromImageBlob).mockResolvedValue("sk-from-file-123456");
    const imageFile = new File(["fake"], "apikey.png", { type: "image/png" });
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "OCR识别 API Key" }));
    await userEvent.upload(screen.getByLabelText("选择图片识别 API Key"), imageFile);

    await waitFor(() => expect(recognizeApiKeysFromImageBlob).toHaveBeenCalledWith(imageFile));
    expect(screen.getByLabelText("API Key")).toHaveValue("sk-from-file-123456");
  });

  it.each(["create", "edit"] as const)(
    "shows generic-first mapping tabs for every protocol in the unified %s form",
    async (mode) => {
      renderScreen();
      if (mode === "create") {
        await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
      } else {
        await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
      }

      const formatLabel = mode === "create" ? "接口格式" : "编辑接口格式";
      for (const protocol of ["openai", "openai-responses", "anthropic", "gemini"]) {
        await userEvent.selectOptions(screen.getByLabelText(formatLabel), protocol);
        const mappingTabs = screen.getAllByRole("tab").filter((tab) =>
          ["通用映射", "ClaudeCode 专用映射"].includes(tab.textContent ?? ""),
        );
        expect(mappingTabs.map((tab) => tab.textContent)).toEqual([
          "通用映射", "ClaudeCode 专用映射",
        ]);
        expect(mappingTabs[0]).toHaveAttribute("aria-selected", "true");
        await userEvent.click(mappingTabs[1]);
        expect(screen.getByLabelText("请求模型 1")).toHaveValue("claude-sonnet-alias");
        expect(screen.getByLabelText("请求模型 6")).toHaveValue("claude-model");
        await userEvent.click(mappingTabs[0]);
      }
    },
  );

  it.each(["openai", "openai-responses", "anthropic", "gemini"])(
    "saves an edited anyrouter %s account without requiring empty Claude slots",
    async (protocol) => {
      const api = {
        ...credentialsFixture[1],
        display_name: "anyrouter",
        config_json: JSON.stringify({
          base_url: "https://anyrouter.top/v1",
          interface_format: protocol,
          responses_plaintext_reasoning_compat: "off",
          model_mappings: [
            ...["claude-sonnet-alias", "claude-opus-alias", "claude-fable-alias",
              "claude-haiku-alias", "claude-subagent", "claude-model"].map((from) => ({ from, to: "" })),
            { from: "gpt-5", to: "provider-gpt", context_window: 400_000 },
          ],
        }),
      };
      vi.mocked(listRouteCredentials).mockResolvedValue([api]);
      vi.mocked(updateRouteCredential).mockResolvedValue(api);
      renderScreen();

      await userEvent.click(await screen.findByRole("button", { name: "编辑 anyrouter" }));
      await userEvent.clear(screen.getByLabelText("上游模型 1"));
      await userEvent.type(screen.getByLabelText("上游模型 1"), "updated-gpt");
      await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

      await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
      const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
      expect(config.model_mappings).toEqual([
        { from: "gpt-5", to: "updated-gpt", context_window: 400_000 },
      ]);
      expect(config.interface_format).toBe(protocol);
      expect(config.responses_plaintext_reasoning_compat).toBe("off");
      expect(screen.queryByText("模型映射需要同时填写请求模型和上游模型。")).not.toBeInTheDocument();
    },
  );

  it("drops stray 1M flags on generic Codex rows without dropping the Claude slot declaration", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://models.test/v1", interface_format: "openai",
        model_mappings: [
          { from: "claude-sonnet-alias", to: "upstream", supports_1m: true },
          { from: "custom", to: "standard", supports_1m: true },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.model_mappings[0].supports_1m).toBe(true);
    expect(config.model_mappings[1]).toEqual({ from: "custom", to: "standard" });
  });

  it("saves only configured Claude slots with their 1M flag from the unified create form", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Optional Claude slots");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-test");
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-sonnet");
    await userEvent.click(screen.getByLabelText("声明支持 1M 1"));
    await userEvent.type(screen.getByLabelText("上游模型 2"), "   ");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    expect(JSON.parse(vi.mocked(createApiRouteCredential).mock.calls[0][0].model_mappings_json)).toEqual([
      { from: "claude-sonnet-alias", to: "provider-sonnet", label: "Sonnet", supports_1m: true },
    ]);
  });

  it.each([
    ["custom-model", ""],
    ["", "provider-model"],
  ])("still rejects an incomplete generic mapping (%s -> %s)", async (from, to) => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Incomplete generic mapping");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-test");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    if (from) await userEvent.type(screen.getByLabelText("请求模型 1"), from);
    if (to) await userEvent.type(screen.getByLabelText("上游模型 1"), to);
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    expect(await screen.findAllByText("模型映射需要同时填写请求模型和上游模型。")).not.toHaveLength(0);
    expect(createApiRouteCredential).not.toHaveBeenCalled();
  });

  it("preserves configured Claude slots when one-click setup replaces generic mappings", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "anthropic",
        model_mappings: [
          { from: "claude-sonnet-alias", to: "provider-sonnet", label: "Custom Sonnet", supports_1m: true },
          { from: "old-generic", to: "old-upstream" },
        ],
      }),
    };
    vi.mocked(fetchRouteModels).mockResolvedValue([
      { id: "gpt-4o" }, { id: "claude-sonnet-alias" }, { id: "gpt-5" },
    ] as FetchedRouteModel[]);
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.click(screen.getByRole("button", { name: "获取模型列表" }));
    await screen.findByText(/已获取 3 个模型/);
    await userEvent.click(screen.getByRole("button", { name: "一键设置" }));
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    expect(screen.getByLabelText("上游模型 1")).toHaveValue("provider-sonnet");
    expect(screen.getByLabelText("声明支持 1M 1")).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.model_mappings).toEqual([
      { from: "claude-sonnet-alias", to: "provider-sonnet", label: "Custom Sonnet", supports_1m: true },
      { from: "gpt-4o", to: "gpt-4o" },
      { from: "gpt-5", to: "gpt-5" },
    ]);
  });

  it("shows both mapping tabs for Claude Code accounts on the OpenAI protocol and defaults to generic mappings", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai");

    await userEvent.type(screen.getByLabelText("API 账号名称"), "OpenAI Claude API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-openai-claude");

    expect(screen.getByLabelText("接口格式")).toHaveValue("openai");
    expect(screen.getByRole("tab", { name: "通用映射" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "ClaudeCode 专用映射" })).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    expect(screen.getByLabelText("请求模型 1").tagName).toBe("INPUT");
    await userEvent.type(screen.getByLabelText("请求模型 1"), "local-model");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-model");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const input = vi.mocked(createApiRouteCredential).mock.calls[0][0];
    expect(input.model_mappings_json).toBe("[{\"from\":\"local-model\",\"to\":\"provider-model\"}]");
  });

  it("shows both mapping tabs for every protocol and keeps generic rows in the original editor", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

    await userEvent.type(screen.getByLabelText("API 账号名称"), "Generic Claude API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-generic");

    expect(screen.getByLabelText("接口格式")).toHaveValue("anthropic");
    expect(screen.getByRole("tab", { name: "通用映射" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "ClaudeCode 专用映射" })).toBeInTheDocument();
    expect(screen.queryByLabelText("显示名称 1")).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    expect(screen.getByLabelText("请求模型 1").tagName).toBe("INPUT");
    await userEvent.type(screen.getByLabelText("请求模型 1"), "generic-model");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-generic");

    for (const protocol of ["openai", "openai-responses", "gemini", "anthropic"]) {
      await userEvent.selectOptions(screen.getByLabelText("接口格式"), protocol);
      expect(screen.getByRole("tab", { name: "通用映射" })).toHaveAttribute("aria-selected", "true");
      expect(screen.getByRole("tab", { name: "ClaudeCode 专用映射" })).toBeInTheDocument();
      expect(screen.getByLabelText("请求模型 1")).toHaveValue("generic-model");
    }

    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    expect(screen.getByLabelText("显示名称 1")).toHaveValue("Sonnet");
    await userEvent.click(screen.getByRole("tab", { name: "通用映射" }));
    expect(screen.getByLabelText("请求模型 1").tagName).toBe("INPUT");
    expect(screen.getByLabelText("请求模型 1")).toHaveValue("generic-model");
    expect(screen.queryByLabelText("显示名称 1")).not.toBeInTheDocument();
  });
  it("shows Claude role templates without saving empty mappings", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Claude API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-claude");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.anthropic.test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    expect(screen.getByLabelText("显示名称 1")).toHaveValue("Sonnet");
    expect(screen.getByLabelText("显示名称 2")).toHaveValue("Opus");
    expect(screen.getByLabelText("显示名称 3")).toHaveValue("Fable");
    expect(screen.getByLabelText("显示名称 4")).toHaveValue("Haiku");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-sonnet");
    expect(screen.getByLabelText("声明支持 1M 1")).not.toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith({
        platform: "claude",
        display_name: "Claude API",
        api_key: "sk-claude",
        base_url: "https://api.anthropic.test",
        interface_format: "anthropic",
        api_key_field: "ANTHROPIC_AUTH_TOKEN",
        model_mappings_json: "[{\"from\":\"claude-sonnet-alias\",\"to\":\"provider-sonnet\",\"label\":\"Sonnet\"}]",
        fetched_models_json: "[]",
        preview_json: null,
        batch_id: null,
        responses_custom_tool_compat: false,
        user_agent: null,
        relay_balance_provider: null,
      }),
    );
  });

  it("shows the Claude subagent and fallback rows after the menu roles", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));

    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    // The four /model-menu roles keep positions 1-4.
    expect(screen.getByLabelText("显示名称 1")).toHaveValue("Sonnet");
    expect(screen.getByLabelText("显示名称 4")).toHaveValue("Haiku");

    // The two new roles have no editable display name.
    expect(screen.getByLabelText("显示名称 5")).toBeDisabled();
    expect(screen.getByLabelText("显示名称 6")).toBeDisabled();
    expect(screen.getByLabelText("显示名称 5")).toHaveAttribute(
      "placeholder",
      "设置子代理默认模型",
    );
    expect(screen.getByLabelText("请求模型 5")).toHaveValue("claude-subagent");
    expect(screen.getByLabelText("请求模型 6")).toHaveValue("claude-model");

    // Every menu role now carries the 1M flag — Haiku included. The proxy
    // strips the [1m] suffix before resolving a mapping, so the declaration
    // only controls whether the beta marker is merged into the upstream call.
    expect(screen.getByLabelText("声明支持 1M 1")).toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 2")).toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 3")).toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 4")).toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 5")).toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 6")).toBeInTheDocument();
  });

  it("saves the Claude subagent and fallback mappings", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Claude API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-claude");
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.anthropic.test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await userEvent.type(screen.getByLabelText("上游模型 5"), "provider-haiku");
    await userEvent.type(screen.getByLabelText("上游模型 6"), "provider-sonnet");
    // Both rows can declare 1M — the suffix is stripped before mapping lookup,
    // and the beta marker the proxy sends is what actually enables the window.
    await userEvent.click(screen.getByLabelText("声明支持 1M 5"));
    await userEvent.click(screen.getByLabelText("声明支持 1M 6"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          // Appended after Haiku, with no label key on either row.
          model_mappings_json:
            "[{\"from\":\"claude-subagent\",\"to\":\"provider-haiku\",\"supports_1m\":true},{\"from\":\"claude-model\",\"to\":\"provider-sonnet\",\"supports_1m\":true}]",
        }),
      ),
    );
  });

  it("counts only configured mappings in the editor hint", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-sonnet");

    // Touching one row pushes every synthesized row into state; the hint must
    // still report the one row that will actually be persisted.
    expect(await screen.findByText(/共 1 条/)).toBeInTheDocument();
  });

  it.each(["create", "edit"] as const)(
    "anchors hidden model-tag checkboxes in the %s form through repeated toggles",
    async (mode) => {
      if (mode === "edit") {
        vi.mocked(listRouteCredentials).mockResolvedValue([
          credentialsFixture[0],
          {
            ...credentialsFixture[1],
            config_json: JSON.stringify({
              ...JSON.parse(credentialsFixture[1].config_json),
              model_mappings: [{ from: "gpt-5.5", to: "provider-gpt" }],
            }),
          },
        ]);
      }
      renderScreen();
      await userEvent.click(await screen.findByRole("button", {
        name: mode === "create" ? "新增账号" : "编辑 API Account",
      }));
      if (mode === "create") {
        await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
        fireEvent.change(screen.getByLabelText("请求模型 1"), { target: { value: "gpt-5.5" } });
        fireEvent.change(screen.getByLabelText("上游模型 1"), { target: { value: "provider-gpt" } });
      }

      const tags = screen.getAllByRole("checkbox", { name: /^(推理程度|模型能力) / });
      const initial = tags.map((tag) => (tag as HTMLInputElement).checked);
      const assertAnchored = () => {
        // jsdom has no scrolling layout. Guard the containing block that keeps
        // sr-only focus targets inside their visible tags, not the outer page.
        for (const tag of tags) {
          expect(tag).toHaveClass("sr-only");
          expect(tag.closest("label")).toHaveClass("relative");
        }
      };
      assertAnchored();
      for (const name of ["推理程度 high 1", "模型能力 图片输入 1", "模型能力 图片生成 1", "模型能力 图片编辑 1"]) {
        const checkbox = screen.getByRole("checkbox", { name }) as HTMLInputElement;
        const checked = checkbox.checked;
        for (let count = 0; count < 4; count += 1) {
          await userEvent.click(checkbox.closest("label")!);
          expect(checkbox.checked).toBe(count % 2 === 0 ? !checked : checked);
          assertAnchored();
        }
        // Keep native focus/Space behavior instead of suppressing mouse focus
        // or replacing the inputs with non-keyboard-accessible tags.
        checkbox.focus();
        await userEvent.keyboard("[Space]");
        expect(checkbox.checked).toBe(!checked);
        await userEvent.keyboard("[Space]");
        expect(checkbox.checked).toBe(checked);
        expect(checkbox).toHaveFocus();
      }
      expect(tags.map((tag) => (tag as HTMLInputElement).checked)).toEqual(initial);
      expect(screen.getByRole("checkbox", { name: "模型能力 文本 1" })).toBeDisabled();
      expect(createApiRouteCredential).not.toHaveBeenCalled();
      expect(updateRouteCredential).not.toHaveBeenCalled();
    },
  );

  it("saves a Codex mapping's context window and custom reasoning levels", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Codex Catalog API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-codex");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5.5");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-gpt");

    // gpt-5.5's baseline is low/medium/high/xhigh, all preselected. Dropping two
    // of them turns the row into an explicit list.
    expect(screen.getByLabelText("推理程度 low 1")).toBeChecked();
    expect(screen.getByLabelText("推理程度 xhigh 1")).toBeChecked();
    expect(screen.getByLabelText("推理程度 ultra 1")).not.toBeChecked();
    await userEvent.click(screen.getByLabelText("推理程度 low 1"));
    await userEvent.click(screen.getByLabelText("推理程度 high 1"));
    await userEvent.selectOptions(screen.getByLabelText("上下文长度 1"), "400000");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Codex Catalog API",
          model_mappings_json:
            "[{\"from\":\"gpt-5.5\",\"to\":\"provider-gpt\",\"context_window\":400000,\"reasoning_levels\":[\"medium\",\"xhigh\"]}]",
        }),
      ),
    );
  });

  it("accepts a context window typed by hand instead of a preset", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Codex Custom Window API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-codex");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5.5");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-gpt");

    // "自定义" only reveals the number field; the row declares nothing until a
    // size is typed, so the field has to stay put across those keystrokes.
    expect(screen.queryByLabelText("自定义上下文长度 1")).not.toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("上下文长度 1"), "custom");
    await userEvent.type(screen.getByLabelText("自定义上下文长度 1"), "65536");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          model_mappings_json:
            '[{"from":"gpt-5.5","to":"provider-gpt","context_window":65536}]',
        }),
      ),
    );
  });

  it("omits Codex catalog fields while a mapping still follows its baseline", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Codex Baseline API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-codex");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5.6-sol");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-sol");

    const reasoningMode = screen.getByText("跟随基准模型");
    expect(reasoningMode).toHaveClass("min-w-[6em]", "shrink-0", "whitespace-nowrap");
    // Ticking an already-checked baseline effort back on is a no-op, so the row
    // must not freeze today's ladder into the config.
    await userEvent.click(screen.getByLabelText("推理程度 ultra 1"));
    await userEvent.click(screen.getByLabelText("推理程度 ultra 1"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Codex Baseline API",
          model_mappings_json: "[{\"from\":\"gpt-5.6-sol\",\"to\":\"provider-sol\"}]",
        }),
      ),
    );
  });

  it("follows the upstream model when naming the default context window", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "gpt-5.6-sol");

    // Nothing typed yet: the generic default.
    expect(screen.getByRole("option", { name: "默认 128K" })).toBeInTheDocument();

    await userEvent.type(screen.getByLabelText("上游模型 1"), "glm-5.3");
    // A 1M family upstream moves the default without the user picking anything,
    // so the label has to track the field rather than being fixed at render.
    expect(screen.getByRole("option", { name: "默认 1M" })).toBeInTheDocument();
    expect(screen.getByLabelText("上下文长度 1")).toHaveValue("");
  });

  it("auto-matches image input defaults and keeps text always enabled", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Image Input API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-image-input");
    await userEvent.click(screen.getByRole("button", { name: "新增映射" }));
    await userEvent.type(screen.getByLabelText("请求模型 1"), "custom-model");

    const text = screen.getByLabelText("模型能力 文本 1");
    expect(text).toBeChecked();
    expect(text).toBeDisabled();

    await userEvent.type(screen.getByLabelText("上游模型 1"), "deepseek-v4.1");
    expect(screen.getByLabelText("模型能力 图片输入 1")).toBeChecked();

    await userEvent.click(screen.getByLabelText("模型能力 图片输入 1"));
    expect(screen.getByLabelText("模型能力 图片输入 1")).not.toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          model_mappings_json:
            '[{"from":"custom-model","to":"deepseek-v4.1","supports_image_input":false}]',
        }),
      ),
    );
  });

  it("keeps the Claude editor free of the Codex catalog controls", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    // The Claude tab renders its six fixed role slots up front; no extra row is
    // needed to inspect which capability controls this editor exposes.

    expect(screen.getByLabelText("模型能力 图片输入 1")).toBeInTheDocument();
    expect(screen.queryByLabelText("模型能力 图片生成 1")).not.toBeInTheDocument();
    expect(screen.getByLabelText("声明支持 1M 1")).toBeInTheDocument();
    expect(screen.queryByLabelText("上下文长度 1")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("推理程度 high 1")).not.toBeInTheDocument();
  });

  it("keeps a ticked reasoning effort through the save round trip", async () => {
    // The whole complaint this guards: the box reads checked, the account saves,
    // and the catalog still advertises the baseline ladder. The tick has to reach
    // `config_json.model_mappings[].reasoning_levels`.
    const api = {
      ...credentialsFixture[1],
      status: "ok" as const,
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai-responses",
        model_mappings: [{ from: "glm-5.3-flash-free", to: "glm-5.3-flash-free" }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue({ ...api, id: api.id });
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));

    // The row follows the baseline three tiers until something is ticked.
    expect(await screen.findByText("跟随基准模型")).toBeInTheDocument();
    expect(screen.getByLabelText("推理程度 max 1")).not.toBeChecked();

    await userEvent.click(screen.getByLabelText("推理程度 max 1"));
    expect(screen.getByLabelText("推理程度 max 1")).toBeChecked();
    expect(screen.getByText("自定义")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls.at(-1)?.[1] as {
      config_json: string;
    };
    const mappings = JSON.parse(payload.config_json).model_mappings as Array<{
      reasoning_levels?: string[];
    }>;
    expect(mappings[0].reasoning_levels).toEqual(["low", "medium", "high", "max"]);
  });

  it("keeps hand-set efforts when one-click setup rebuilds the rows", async () => {
    // One-click 设置 used to rebuild every row from `{from, to}` alone, dropping
    // the reasoning ladder the user had ticked. The checkbox came back unticked
    // and the catalog silently reverted to the baseline — indistinguishable from
    // "the account editor did not save my max".
    const api = {
      ...credentialsFixture[1],
      status: "ok" as const,
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai-responses",
        model_mappings: [
          {
            from: "glm-5.3-flash-free",
            to: "glm-5.3-flash-free",
            context_window: 400_000,
            max_context_window: 1_000_000,
            reasoning_levels: ["low", "medium", "high", "max"],
          },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(fetchRouteModels).mockResolvedValue([
      { id: "glm-5.3-flash-free" } as FetchedRouteModel,
      { id: "brand-new-model" } as FetchedRouteModel,
    ]);
    vi.mocked(updateRouteCredential).mockResolvedValue({ ...api, id: api.id });
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.click(await screen.findByRole("button", { name: "获取模型列表" }));
    await userEvent.click(await screen.findByRole("button", { name: "一键设置" }));

    // The carried row keeps its declaration; the new row starts on the baseline.
    expect(await screen.findByLabelText("推理程度 max 1")).toBeChecked();
    expect(screen.getByLabelText("上下文长度 1")).toHaveValue("400000");
    expect(screen.getByLabelText("完整窗口 1")).toHaveValue(1_000_000);
    fireEvent.change(screen.getByLabelText("完整窗口 1"), { target: { value: "900000" } });
    expect(screen.getByLabelText("完整窗口 2")).toHaveValue(null);

    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls.at(-1)?.[1] as {
      config_json: string;
    };
    const mappings = JSON.parse(payload.config_json).model_mappings as Array<{
      from: string;
      reasoning_levels?: string[];
      context_window?: number;
    }>;
    expect(mappings[0]).toMatchObject({
      from: "glm-5.3-flash-free",
      reasoning_levels: ["low", "medium", "high", "max"],
      context_window: 400_000,
      max_context_window: 900_000,
    });
    expect(mappings[1].from).toBe("brand-new-model");
    expect(mappings[1].reasoning_levels).toBeUndefined();
  });

  it("shows an imported Codex row's own context window and efforts", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [
          {
            from: "gpt-5.5",
            to: "provider-gpt",
            // Neither value is on the option list this build offers.
            context_window: 272000,
            reasoning_levels: ["medium", "insane"],
          },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));

    // The stored size gets its own option rather than falling back to "default",
    // which would misreport what the account advertises.
    expect(await screen.findByLabelText("上下文长度 1")).toHaveValue("272000");
    // An effort the protocol bridges cannot express is dropped instead of being
    // offered: they answer `None` for a name they do not know, which strips
    // reasoning from the request rather than failing it, so a checked `insane`
    // box would quietly do nothing.
    expect(screen.queryByLabelText("推理程度 insane 1")).not.toBeInTheDocument();
    expect(screen.getByLabelText("推理程度 medium 1")).toBeChecked();
    expect(screen.getByLabelText("推理程度 low 1")).not.toBeChecked();
    expect(screen.getByText("自定义")).toBeInTheDocument();
  });

  it("saves the selected Claude API key field and uses it when fetching models", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Claude x-api-key API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-claude");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.anthropic.test");

    expect(screen.getByLabelText("Claude 鉴权字段")).toHaveValue("ANTHROPIC_AUTH_TOKEN");
    await userEvent.selectOptions(screen.getByLabelText("Claude 鉴权字段"), "ANTHROPIC_API_KEY");
    await userEvent.click(screen.getByRole("button", { name: "获取模型列表" }));

    await waitFor(() =>
      expect(fetchRouteModels).toHaveBeenCalledWith({
        base_url: "https://api.anthropic.test",
        api_key: "sk-claude",
        interface_format: "anthropic",
        api_key_field: "ANTHROPIC_API_KEY",
      }),
    );

    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Claude x-api-key API",
          api_key_field: "ANTHROPIC_API_KEY",
        }),
      ),
    );
  });

  it("saves Claude 1M support only when the role mapping is checked", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Claude 1M API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-claude");
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.anthropic.test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await userEvent.type(screen.getByLabelText("上游模型 1"), "provider-sonnet-1m");
    await userEvent.click(screen.getByLabelText("声明支持 1M 1"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Claude 1M API",
          model_mappings_json:
            "[{\"from\":\"claude-sonnet-alias\",\"to\":\"provider-sonnet-1m\",\"label\":\"Sonnet\",\"supports_1m\":true}]",
        }),
      ),
    );
  });

  it("keeps Claude template image capabilities when editing a mapping", async () => {
    const api = {
      ...credentialsFixture[1],
      platform: "claude" as const,
      display_name: "Claude Capability API",
      config_json: JSON.stringify({
        base_url: "https://api.anthropic.test",
        interface_format: "anthropic",
        model_mappings: [
          {
            from: "claude-sonnet-alias",
            to: "provider-sonnet",
            label: "Sonnet",
            supports_image_input: false,
            capabilities: ["image.generate"],
          },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen("claude");
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Claude Capability API" }));
    await userEvent.click(screen.getByRole("tab", { name: "ClaudeCode 专用映射" }));
    // Toggle a field that triggers the template-row rebuild.
    await userEvent.click(screen.getByLabelText("声明支持 1M 1"));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    const mapping = config.model_mappings[0];
    expect(mapping.from).toBe("claude-sonnet-alias");
    expect(mapping.to).toBe("provider-sonnet");
    expect(mapping.supports_image_input).toBe(false);
    expect(mapping.capabilities).toEqual(["image.generate"]);
  });

  it("does not persist Claude role templates when the upstream models are empty", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Claude Empty API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-claude");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.anthropic.test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Claude Empty API",
          api_key_field: "ANTHROPIC_AUTH_TOKEN",
          model_mappings_json: "[]",
        }),
      ),
    );
  });

  it.each([
    ["responses_plaintext_reasoning_compat", "plaintextReasoning", "推理历史格式兼容", "https://anyrouter.top/v1"],
    ["responses_cross_resource_strip", "crossResourceStrip", "跨服务历史状态清理", "https://ps.air-outer.com/v1"],
    ["request_brotli_compression", "compression", "请求体压缩", "https://ps.air-outer.com/v1"],
  ])("edits auto-matched %s via the request pipeline without a flat override", async (key, id, name, base_url) => {
    await editRequestPipeline({ base_url });
    await userEvent.click(await screen.findByRole("button", { name: `Configure ${name}` }));
    const mode = screen.getByLabelText(`${name} 模式`);
    expect(mode).toHaveValue("auto");
    await userEvent.selectOptions(mode, "off");
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin(id)?.config.mode).toBe("off");
    expect(saved).not.toHaveProperty(key);
  });

  it.each([
    ["responses_plaintext_reasoning_compat", "plaintextReasoning", "推理历史格式兼容", "https://anyrouter.top/v1"],
    ["request_brotli_compression", "compression", "请求体压缩", "https://ps.air-outer.com/v1"],
  ])("restores automatic %s via a new middleware instance", async (key, id, name, base_url) => {
    await editRequestPipeline({ base_url, [key]: "off" });
    expect(screen.queryByRole("button", { name: `Configure ${name}` })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "添加中间件" }));
    await userEvent.click(screen.getByRole("button", { name: `添加 ${name}` }));
    await userEvent.selectOptions(screen.getByLabelText(`${name} 模式`), "auto");
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin(id)?.config.mode).toBe("auto");
    expect(saved[key]).toBe("off");
  });

  it("明文推理兼容可为其他网站强制开启，创建后重置且 Chat 不展示", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button",{name:"新增账号"}));
    await userEvent.click(screen.getByRole("button",{name:"API 账号"}));
    await userEvent.type(screen.getByLabelText("API 账号名称"),"Plaintext API");
    await userEvent.type(screen.getByLabelText("API Key"),"sk-fixture");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"),"https://other.example/v1");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai-responses");
    await openFormTab("高级");
    expect(screen.getByText("自动：未开启，网站未在兼容名单中")).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText("Responses 明文推理兼容"),"on");
    await userEvent.click(screen.getByRole("button",{name:"保存账号"}));
    await waitFor(()=>expect(createApiRouteCredential).toHaveBeenCalledWith(expect.objectContaining({responses_plaintext_reasoning_compat:"on"})));
    await userEvent.click(await screen.findByRole("button",{name:"新增账号"}));
    await userEvent.click(screen.getByRole("button",{name:"API 账号"}));
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai-responses");
    await openFormTab("高级");
    expect(screen.getByLabelText("Responses 明文推理兼容")).toHaveValue("auto");
    await openFormTab("基础");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai");
    await openFormTab("高级");
    expect(screen.queryByLabelText("Responses 明文推理兼容")).not.toBeInTheDocument();
  });

  it("跨资源状态剥离可为其他网站强制开启，创建后重置且 Chat 不展示", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button",{name:"新增账号"}));
    await userEvent.click(screen.getByRole("button",{name:"API 账号"}));
    await userEvent.type(screen.getByLabelText("API 账号名称"),"Strip API");
    await userEvent.type(screen.getByLabelText("API Key"),"sk-fixture");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"),"https://other.example/v1");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai-responses");
    await openFormTab("高级");
    expect(screen.getByLabelText("跨资源状态剥离")).toHaveValue("auto");
    await userEvent.selectOptions(screen.getByLabelText("跨资源状态剥离"),"on");
    await userEvent.click(screen.getByRole("button",{name:"保存账号"}));
    await waitFor(()=>expect(createApiRouteCredential).toHaveBeenCalledWith(expect.objectContaining({responses_cross_resource_strip:"on"})));
    await userEvent.click(await screen.findByRole("button",{name:"新增账号"}));
    await userEvent.click(screen.getByRole("button",{name:"API 账号"}));
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai-responses");
    await openFormTab("高级");
    expect(screen.getByLabelText("跨资源状态剥离")).toHaveValue("auto");
    await openFormTab("基础");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"),"openai");
    await openFormTab("高级");
    expect(screen.queryByLabelText("跨资源状态剥离")).not.toBeInTheDocument();
  });


  it("creates API accounts with manual Brotli request compression and resets the mode", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Brotli API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-brotli-fixture");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://custom.example/v1");
    await openFormTab("高级");
    const compression = screen.getByRole("combobox", { name: /Brotli/ });
    expect(compression).toHaveValue("auto");
    await userEvent.selectOptions(compression, "on");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledWith(
      expect.objectContaining({ request_brotli_compression: "on" }),
    ));
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await openFormTab("高级");
    expect(screen.getByRole("combobox", { name: /Brotli/ })).toHaveValue("auto");
  });

  it("disables a migrated manual Brotli mode only in the processing chain", async () => {
    await editRequestPipeline({ request_brotli_compression: "on" });
    await userEvent.click(await screen.findByRole("button", { name: "Configure 请求体压缩" }));
    expect(screen.getByLabelText("请求体压缩 模式")).toHaveValue("on");
    await userEvent.selectOptions(screen.getByLabelText("请求体压缩 模式"), "off");
    const { saved, plugin } = await saveRequestPipeline();
    expect(saved.request_brotli_compression).toBe("on");
    expect(plugin("compression")?.config.mode).toBe("off");
  });

  it("creates API account with Responses encrypted content cleanup enabled and resets it", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Cleanup API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-cleanup-test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");
    const checkbox = screen.getByLabelText("Responses 推理兼容清理");
    expect(checkbox).not.toBeChecked();
    await userEvent.click(checkbox);
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledWith(
      expect.objectContaining({ responses_encrypted_content_cleanup: true }),
    ));
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");
    expect(screen.getByLabelText("Responses 推理兼容清理")).not.toBeChecked();
  });

  it("only offers the aggressive reasoning strip after cleanup is enabled", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Aggressive API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-aggressive-test");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");

    expect(screen.queryByLabelText("激进剥离推理密文")).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("Responses 推理兼容清理"));
    const aggressive = screen.getByLabelText("激进剥离推理密文");
    expect(aggressive).not.toBeChecked();

    await userEvent.click(aggressive);
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          responses_encrypted_content_cleanup: true,
          responses_encrypted_content_aggressive_strip: true,
        }),
      ),
    );
  });

  it("resets the aggressive reasoning strip after a successful save", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Aggressive Reset");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-aggressive-reset");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("Responses 推理兼容清理"));
    await userEvent.click(screen.getByLabelText("激进剥离推理密文"));
    expect(screen.getByLabelText("激进剥离推理密文")).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("Responses 推理兼容清理"));
    expect(screen.getByLabelText("激进剥离推理密文")).not.toBeChecked();
  });

  it.each([false, true])("migrates cleanup independently of aggressive strip (%s) and other plugins", async aggressive => {
    await editRequestPipeline({
      responses_encrypted_content_cleanup: true,
      responses_encrypted_content_aggressive_strip: aggressive,
      responses_custom_tool_compat: true,
    });
    await userEvent.click(await screen.findByRole("button", { name: "Configure 请求加密内容清理" }));
    expect(screen.getByLabelText("请求加密内容清理 移除全部加密内容")).toHaveProperty("checked", aggressive);
    await userEvent.click(screen.getByRole("button", { name: "Remove plugin 请求加密内容清理" }));
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin("encryptedContentCleanup")).toBeUndefined();
    expect(plugin("customToolCompat")?.enabled).toBe(true);
    expect(saved.responses_encrypted_content_aggressive_strip).toBe(aggressive);
    expect(saved.responses_encrypted_content_cleanup).toBe(true);
  });

  it("creates API account with responses custom tool compat enabled when checked", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Compat API");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-compat");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.upstream.test/v1");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai-responses");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("兼容 custom 工具（Responses 中转）"));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() =>
      expect(createApiRouteCredential).toHaveBeenCalledWith(
        expect.objectContaining({
          display_name: "Compat API",
          responses_custom_tool_compat: true,
        }),
      ),
    );
  });

  it.each(["close", "cancel", "backdrop"])("clears API secrets but retains the URL adjustment on %s", async (dismiss) => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "draft-key" } });
    fireEvent.change(screen.getByLabelText("Base URL"), { target: { value: "https://fixture.test/v1" } });
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "anthropic");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("创建 余额查询 new-api"));
    fireEvent.change(screen.getByLabelText("创建 余额查询面板访问令牌"), { target: { value: "draft-token" } });
    fireEvent.change(screen.getByLabelText("创建 余额查询面板用户 ID"), { target: { value: "7" } });
    fireEvent.change(screen.getByLabelText("预览 JSON"), { target: { value: '{"draft":"private"}' } });
    const dialog = screen.getByRole("dialog", { name: "新增账号" });
    if (dismiss === "backdrop") fireEvent.mouseDown(dialog.parentElement!);
    else await userEvent.click(within(dialog).getByRole("button", { name: dismiss === "close" ? "关闭新增账号" : "取消" }));
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://fixture.test");
    expect(screen.getByLabelText("API Key")).toHaveValue("");
    await userEvent.selectOptions(screen.getByLabelText("接口格式"), "openai");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://fixture.test/v1");
    await openFormTab("高级");
    expect(screen.getByLabelText("预览 JSON")).toHaveValue("");
    expect(screen.getByLabelText("创建 余额查询 new-api")).not.toBeChecked();
    await userEvent.click(screen.getByLabelText("创建 余额查询 new-api"));
    expect(screen.getByLabelText("创建 余额查询面板访问令牌")).toHaveValue("");
    expect(screen.getByLabelText("创建 余额查询面板用户 ID")).toHaveValue("");
  });

  it("ignores late OCR results belonging to a dismissed API draft", async () => {
    let finish!: (key: string) => void;
    vi.mocked(recognizeApiKeysFromImageBlob).mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.upload(screen.getByLabelText("选择图片识别 API Key"), new File(["fake"], "fixture.png", { type: "image/png" }));
    await waitFor(() => expect(recognizeApiKeysFromImageBlob).toHaveBeenCalled());
    await userEvent.click(screen.getByLabelText("关闭新增账号"));
    await userEvent.click(screen.getByRole("button", { name: "新增账号" }));
    await act(async () => { finish("sk-dismissed"); });
    expect(screen.getByLabelText("API Key")).toHaveValue("");
    expect(screen.getByRole("button", { name: "OCR识别 API Key" })).toBeEnabled();
  });

  it("clears the create form after a save when the reset box stays checked", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "First Account");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-first");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.first.test/v1");

    expect(screen.getByRole("checkbox", { name: "提交完重置表单" })).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledTimes(1));

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("");
    expect(screen.getByLabelText("API Key")).toHaveValue("");
    // Back to the platform default rather than blank: an empty Base URL would be
    // a worse starting point than the one a fresh install shows.
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.example.com/v1");
  });

  it("keeps the create form filled in after a save when the reset box is cleared", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Kept Account");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-kept");
    await userEvent.clear(screen.getByLabelText("Base URL"));
    await userEvent.type(screen.getByLabelText("Base URL"), "https://api.kept.test/v1");

    await userEvent.click(screen.getByRole("checkbox", { name: "提交完重置表单" }));
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));
    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalledTimes(1));

    // The point of unchecking it: a second account that differs only by key does
    // not have to be retyped from scratch.
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.click(screen.getByRole("button", { name: "API 账号" }));
    expect(screen.getByLabelText("API 账号名称")).toHaveValue("Kept Account");
    expect(screen.getByLabelText("API Key")).toHaveValue("sk-kept");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.kept.test/v1");
  });

  it.each(["Answer in Japanese.", ""])("edits the per-turn reminder only in the pipeline (%s)", async text => {
    await editRequestPipeline({ turn_reminder: true, turn_reminder_text: "Old reminder" });
    await userEvent.click(await screen.findByRole("button", { name: "Configure 每轮纠偏提醒" }));
    const reminder = screen.getByLabelText("每轮纠偏提醒 提醒内容");
    expect(reminder).toHaveValue("Old reminder");
    fireEvent.change(reminder, { target: { value: text } });
    const { saved, plugin } = await saveRequestPipeline();
    expect(plugin("turnReminder")?.config.text).toBe(text);
    expect(saved.turn_reminder_text).toBe("Old reminder");
    expect(saved).not.toHaveProperty("responses_custom_tool_compat");
  });

  it("hydrates and saves User-Agent when editing an API account", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[1],
        config_json: JSON.stringify({
          base_url: "https://api.example.com/v1",
          interface_format: "openai",
          model_mappings: [],
          headers: { "User-Agent": "OldBot/1.0", "X-Example": "keep" },
        }),
      },
    ]);
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    expect(screen.queryByLabelText("编辑 User-Agent")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "前往请求头设置" }));
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
    await userEvent.click(screen.getByRole("tab", { name: "Request" }));
    await userEvent.click(screen.getByRole("button", { name: "Configure 请求头设置" }));

    expect(screen.getByLabelText("请求头设置 User-Agent")).toHaveValue("OldBot/1.0");
    await userEvent.clear(screen.getByLabelText("请求头设置 User-Agent"));
    await userEvent.type(screen.getByLabelText("请求头设置 User-Agent"), "NewBot/2.0");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const config = JSON.parse(payload.config_json);
    expect(config.headers).toBeUndefined();
    expect(config.pipeline.request.chain).toContainEqual(expect.objectContaining({
      id: "builtin.request.requestHeaders", enabled: true,
      config: { user_agent: "NewBot/2.0", headers: [{ name: "X-Example", operation: "fill", value: "keep" }] },
    }));
  });

  it("hydrates and saves a per-account proxy", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[1],
        config_json: JSON.stringify({
          base_url: "https://api.example.com/v1",
          interface_format: "openai",
          model_mappings: [],
          proxy_url: "http://127.0.0.1:7890",
        }),
      },
    ]);
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("代理");

    expect(screen.getByLabelText("编辑代理地址")).toHaveValue("http://127.0.0.1:7890");
    await userEvent.clear(screen.getByLabelText("编辑代理地址"));
    await userEvent.type(
      screen.getByLabelText("编辑代理地址"),
      "socks5://user:pass@10.0.0.2:1080",
    );
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.proxy_url).toBe("socks5://user:pass@10.0.0.2:1080");
  });

  it("clears a per-account proxy when the address is emptied", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      {
        ...credentialsFixture[1],
        config_json: JSON.stringify({
          base_url: "https://api.example.com/v1",
          interface_format: "openai",
          model_mappings: [],
          proxy_url: "http://127.0.0.1:7890",
        }),
      },
    ]);
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("代理");
    await userEvent.clear(screen.getByLabelText("编辑代理地址"));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config).not.toHaveProperty("proxy_url");
  });

  it("rejects an invalid proxy address before saving", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("代理");
    await userEvent.type(screen.getByLabelText("编辑代理地址"), "ftp://127.0.0.1:21");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      screen.getAllByText("仅支持 http、https、socks5、socks5h 代理。").length,
    ).toBeGreaterThan(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("saves a per-account proxy on official accounts too", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[0]);
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openFormTab("代理");
    await userEvent.type(screen.getByLabelText("编辑代理地址"), "http://10.0.0.3:8080");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.proxy_url).toBe("http://10.0.0.3:8080");
  });

  it("hydrates and saves the fetched model list without refetching", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        fetched_models: [
          { id: "gpt-4o", owned_by: "openai" },
          { id: "gpt-5", owned_by: "openai" },
        ],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));

    expect(screen.getByText(/已获取 2 个模型/)).toBeInTheDocument();
    expect(fetchRouteModels).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.fetched_models).toEqual([
      { id: "gpt-4o", owned_by: "openai" },
      { id: "gpt-5", owned_by: "openai" },
    ]);
  });

  it("keeps cached models when a manual refresh fails", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        fetched_models: [{ id: "gpt-5", owned_by: "openai" }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(fetchRouteModels).mockRejectedValueOnce(new Error("获取模型列表失败。"));

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.click(screen.getByRole("button", { name: "获取模型列表" }));

    expect(await screen.findByText("获取模型列表失败。")).toBeInTheDocument();
    expect(screen.getByText(/已获取 1 个模型/)).toBeInTheDocument();
  });

  it("clears cached models when the upstream connection changes", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        fetched_models: [{ id: "gpt-5", owned_by: "openai" }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.clear(screen.getByLabelText("编辑 Base URL"));
    await userEvent.type(screen.getByLabelText("编辑 Base URL"), "https://new.example.com/v1");

    expect(screen.queryByText(/已获取 1 个模型/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const config = JSON.parse(vi.mocked(updateRouteCredential).mock.calls[0][1].config_json);
    expect(config.fetched_models).toEqual([]);
  });

  it("edits API credential model mappings through the visual editor", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    expect(
      screen.getByText(/当前账号仅按已配置的本地模型别名参与匹配/),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("上游模型 1"), {
      target: { value: "new-upstream" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const updateInput = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(JSON.parse(updateInput.config_json).model_mappings).toEqual([
      { from: "gpt-5", to: "new-upstream" },
    ]);
  });

  it("edits API credential base URL through structured fields without showing email", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));

    expect(screen.queryByLabelText("编辑邮箱")).not.toBeInTheDocument();
    expect(screen.getByLabelText("编辑 API Key")).toHaveValue("sk-test");
    expect(screen.getByLabelText("编辑 Base URL")).toHaveValue("https://api.example.com/v1");

    await userEvent.clear(screen.getByLabelText("编辑 Base URL"));
    await userEvent.type(screen.getByLabelText("编辑 Base URL"), "https://api.changed.test/v1");
    await userEvent.selectOptions(screen.getByLabelText("编辑接口格式"), "openai-responses");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const updateInput = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(updateInput.email).toBeNull();
    expect(JSON.parse(updateInput.secret_payload_json).api_key).toBe("sk-test");
    expect(JSON.parse(updateInput.config_json)).toMatchObject({
      base_url: "https://api.changed.test/v1",
      interface_format: "openai-responses",
      model_mappings: [{ from: "gpt-5", to: "old-upstream" }],
    });
    expect(JSON.parse(updateInput.preview_json).config_toml).toContain("https://api.changed.test/v1");
  });

  it.each(["anthropic", "openai", "openai-responses"] as const)(
    "automatically adjusts the Codex Base URL when editing with %s",
    async (interfaceFormat) => {
      renderScreen();

      await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
      expect(screen.getByLabelText("编辑 Base URL")).toHaveValue("https://api.example.com/v1");
      expect(screen.queryByRole("status", { name: "Base URL 自动调整提示" })).not.toBeInTheDocument();
      await userEvent.selectOptions(screen.getByLabelText("编辑接口格式"), "anthropic");

      expect(screen.getByLabelText("编辑 Base URL")).toHaveValue("https://api.example.com");
      expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("已自动移除 Base URL 末尾的 /v1");

      if (interfaceFormat !== "anthropic") {
        await userEvent.selectOptions(screen.getByLabelText("编辑接口格式"), interfaceFormat);
        expect(screen.getByLabelText("编辑 Base URL")).toHaveValue("https://api.example.com/v1");
        expect(screen.getByRole("status", { name: "Base URL 自动调整提示" })).toHaveTextContent("已自动恢复 Base URL 末尾的 /v1");
      }

      await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

      await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
      const updateInput = vi.mocked(updateRouteCredential).mock.calls[0][1];
      const expectedBaseUrl = interfaceFormat === "anthropic" ? "https://api.example.com" : "https://api.example.com/v1";
      expect(JSON.parse(updateInput.config_json)).toMatchObject({
        base_url: expectedBaseUrl,
        interface_format: interfaceFormat,
      });
      expect(JSON.parse(updateInput.preview_json).config_toml).toContain(`base_url = "${expectedBaseUrl}"`);
    },
  );

  it("edits the Claude API key field through structured API fields", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.selectOptions(screen.getByLabelText("编辑接口格式"), "anthropic");
    await userEvent.selectOptions(screen.getByLabelText("编辑 Claude 鉴权字段"), "ANTHROPIC_AUTH_TOKEN");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const updateInput = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(JSON.parse(updateInput.config_json)).toMatchObject({
      interface_format: "anthropic",
      api_key_field: "ANTHROPIC_AUTH_TOKEN",
    });
  });

  it("syncs the API edit JSON preview when decoding a Base64 API key", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.clear(screen.getByLabelText("编辑 API Key"));
    await userEvent.type(screen.getByLabelText("编辑 API Key"), "c2stZWRpdA==");
    await userEvent.click(screen.getByLabelText("编辑 Base64 解码 API Key"));

    expect(screen.getByLabelText("编辑 API Key")).toHaveValue("sk-edit");
    await openFormTab("其他");
    expect((screen.getByLabelText("编辑 Preview JSON") as HTMLTextAreaElement).value).toContain("sk-edit");

    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const updateInput = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(JSON.parse(updateInput.secret_payload_json).api_key).toBe("sk-edit");
    expect(JSON.parse(updateInput.preview_json).auth_json.api_key).toBe("sk-edit");
  });

  it("shows default failure policy values and explains handled failures", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    const tabs = within(screen.getByRole("tablist", { name: "编辑账号分组" }));
    expect(tabs.getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["基础", "高级", "代理", "请求处理", "其他"]);
    await openFormTab("请求处理");
    expect(screen.getByRole("button", { name: "Basic" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
    expect(screen.getByRole("tab", { name: "Responses & errors" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByLabelText("模型状态")).toBeInTheDocument();
    expect(screen.getByLabelText("自动恢复模式")).toBeInTheDocument();
    await openRecoveryPlugin("失败重试");
    expect(screen.getByLabelText("失败重试 额外重试次数")).toHaveValue(2);
    expect(screen.getByLabelText("失败重试 重试间隔（毫秒）")).toHaveValue(200);
    expect(screen.getAllByText(/遇到 HTTP 408/).length).toBeGreaterThan(0);
    await openRecoveryPlugin("账号故障处理");
    expect(screen.getByLabelText("账号故障处理 连续失败阈值")).toHaveValue(10);
    expect(screen.getByLabelText("账号故障处理 冷却秒数")).toHaveValue(10);
  });

  it("hydrates custom failure policy and preserves other account config when saving", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [{ from: "gpt-5", to: "existing-upstream" }],
        headers: { "User-Agent": "ExistingBot/1.0" },
        custom_option: "keep-me",
        failure_policy: {
          retry_count: 4,
          retry_interval_ms: 750,
          semantic_error_threshold: 18,
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openRecoveryPlugin("失败重试");
    expect(screen.getByLabelText("失败重试 额外重试次数")).toHaveValue(4);
    expect(screen.getByLabelText("失败重试 重试间隔（毫秒）")).toHaveValue(750);

    fireEvent.change(screen.getByLabelText("失败重试 额外重试次数"), { target: { value: "6" } });
    fireEvent.change(screen.getByLabelText("失败重试 重试间隔（毫秒）"), { target: { value: "900" } });
    await openRecoveryPlugin("账号故障处理");
    expect(screen.getByLabelText("账号故障处理 连续失败阈值")).toHaveValue(18);
    fireEvent.change(screen.getByLabelText("账号故障处理 连续失败阈值"), { target: { value: "25" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(JSON.parse(payload.config_json)).toMatchObject({
      base_url: "https://api.example.com/v1",
      interface_format: "openai",
      model_mappings: [{ from: "gpt-5", to: "existing-upstream" }],
      pipeline: {
        request: { chain: [expect.objectContaining({ id: "builtin.request.requestHeaders", config: expect.objectContaining({ user_agent: "ExistingBot/1.0" }) })] },
        recovery: { chain: expect.arrayContaining([
          expect.objectContaining({ id: "builtin.recovery.retry", config: expect.objectContaining({ retry_count: 6, retry_interval_ms: 900 }) }),
          expect.objectContaining({ id: "builtin.recovery.accountHealth", config: expect.objectContaining({ semantic_error_threshold: 25 }) }),
        ]) },
      },
      custom_option: "keep-me",
      // Like OT, retain the historical source without mirroring edits into it.
      failure_policy: { retry_count: 4, retry_interval_ms: 750, semantic_error_threshold: 18 },
    });
  });

  it("rejects an invalid retry count before saving the account", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    fireEvent.change(screen.getByLabelText("失败重试 额外重试次数"), { target: { value: "11" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      await screen.findAllByText("额外重试次数必须是 0-10 的整数"),
    ).not.toHaveLength(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("edits per-error-class retry budgets only through the recovery plugin", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");

    expect(screen.getByLabelText("失败重试 总时限（秒，0 为不限）")).toHaveValue(0);
    expect(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）")).toHaveValue(0);
    expect(screen.getByLabelText("失败重试 容量不足重试次数")).toHaveValue(null);
    expect(screen.getByLabelText("失败重试 连接错误重试次数")).toHaveValue(null);

    expect(screen.queryByRole("button", { name: /一键设为容量类/ })).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("失败重试 容量不足重试次数"), { target: { value: "100" } });
    fireEvent.change(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）"), {
      target: { value: "500" },
    });
    expect(screen.getByLabelText("失败重试 容量不足重试次数")).toHaveValue(100);
    expect(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）")).toHaveValue(500);

    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const saved = JSON.parse(payload.config_json);
    expect(saved.failure_policy).toBeUndefined();
    expect(saved.pipeline.recovery.chain.find((item: { id: string }) => item.id === "builtin.recovery.retry").config).toMatchObject({
      retry_class_limits: {
        transport: null,
        server_error: null,
        rate_limit: null,
        capacity: 100,
        semantic: null,
      },
      capacity_retry_interval_ms: 500,
      max_retry_elapsed_seconds: 0,
    });
  });

  it("hydrates stored per-class retry limits without inventing values for the others", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        failure_policy: {
          retry_count: 2,
          retry_class_limits: { capacity: 100, rate_limit: 0 },
          capacity_retry_interval_ms: 3000,
          max_retry_elapsed_seconds: 900,
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openRecoveryPlugin("失败重试");

    expect(screen.getByLabelText("失败重试 容量不足重试次数")).toHaveValue(100);
    expect(screen.getByLabelText("失败重试 限流重试次数")).toHaveValue(0);
    expect(screen.getByLabelText("失败重试 连接错误重试次数")).toHaveValue(null);
    expect(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）")).toHaveValue(3000);
    expect(screen.getByLabelText("失败重试 总时限（秒，0 为不限）")).toHaveValue(900);
  });

  it("rejects a per-class retry limit above the safe ceiling", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    fireEvent.change(screen.getByLabelText("失败重试 容量不足重试次数"), {
      target: { value: "1001" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      await screen.findAllByText(
        /「容量不足 \/ 高负载」的额外重试次数必须是 0-1000 的整数/,
      ),
    ).not.toHaveLength(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("validates the capacity retry interval and the total elapsed ceiling", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    fireEvent.change(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）"), {
      target: { value: "60001" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      await screen.findAllByText("容量类重试间隔必须是 0-60000 毫秒的整数"),
    ).not.toHaveLength(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("失败重试 容量不足间隔（毫秒，0 沿用普通间隔）"), {
      target: { value: "5000" },
    });
    fireEvent.change(screen.getByLabelText("失败重试 总时限（秒，0 为不限）"), {
      target: { value: "86401" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      await screen.findAllByText("重试总时长上限必须是 0-86400 秒的整数"),
    ).not.toHaveLength(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("defaults the stream prelude window to 60s and writes a tuned value on save", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    expect(screen.getByLabelText("失败重试 首段正文前等待（毫秒，0 不等待）")).toHaveValue(60_000);

    fireEvent.change(screen.getByLabelText("失败重试 首段正文前等待（毫秒，0 不等待）"), {
      target: { value: "120000" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const saved = JSON.parse(payload.config_json);
    expect(saved.failure_policy).toBeUndefined();
    expect(saved.pipeline.recovery.chain.find((item: { id: string }) => item.id === "builtin.recovery.retry").config).toMatchObject({
      stream_prelude_wait_ms: 120_000,
    });
  });

  it("hydrates a stored stream prelude window and rejects an oversized one", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        failure_policy: { retry_count: 2, stream_prelude_wait_ms: 0 },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);
    vi.mocked(updateRouteCredential).mockResolvedValue(api);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openRecoveryPlugin("失败重试");
    expect(screen.getByLabelText("失败重试 首段正文前等待（毫秒，0 不等待）")).toHaveValue(0);

    fireEvent.change(screen.getByLabelText("失败重试 首段正文前等待（毫秒，0 不等待）"), {
      target: { value: "600001" },
    });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    expect(
      await screen.findAllByText("建流等待窗口必须是 0-600000 毫秒的整数"),
    ).not.toHaveLength(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("keeps in-stream salvage off by default and writes the opt-in on save", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openFormTab("请求处理");
    expect(screen.queryByRole("button", { name: "Configure 流式恢复" })).not.toBeInTheDocument();
    await openRecoveryPlugin("流式恢复");
    expect(screen.getByLabelText("流式恢复 流内明确报错时续接")).toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const saved = JSON.parse(payload.config_json);
    expect(saved.failure_policy).toBeUndefined();
    expect(saved.pipeline.recovery.chain).toContainEqual(expect.objectContaining({
      id: "builtin.recovery.stream", enabled: true, config: expect.objectContaining({ stream_salvage_enabled: true }),
    }));
  });

  it("hydrates a stored in-stream salvage opt-in", async () => {
    const api = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://api.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        failure_policy: { retry_count: 2, stream_salvage_enabled: true },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([api]);

    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openRecoveryPlugin("流式恢复");
    expect((screen.getByLabelText("流式恢复 流内明确报错时续接") as HTMLInputElement).checked).toBe(true);
  });


  it("recognizes an API key from a clipboard image while editing an API credential", async () => {
    const imageBlob = new Blob(["fake"], { type: "image/png" });
    const clipboardItem = {
      getType: vi.fn().mockResolvedValue(imageBlob),
      types: ["image/png"],
    };
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        read: vi.fn().mockResolvedValue([clipboardItem]),
      },
    });
    vi.mocked(recognizeApiKeysFromImageBlob).mockResolvedValue("sk-edit-ocr-123456");
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await userEvent.click(screen.getByRole("button", { name: "编辑 OCR识别 API Key" }));

    await waitFor(() => expect(recognizeApiKeysFromImageBlob).toHaveBeenCalledWith(imageBlob));
    expect(screen.getByLabelText("编辑 API Key")).toHaveValue("sk-edit-ocr-123456");
    await openFormTab("其他");
    expect((screen.getByLabelText("编辑 Preview JSON") as HTMLTextAreaElement).value).toContain("sk-edit-ocr-123456");
  });

  it("edits route credential details from the right-side drawer", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await userEvent.clear(screen.getByLabelText("编辑账号名称"));
    await userEvent.type(screen.getByLabelText("编辑账号名称"), "Updated Team Account");
    await userEvent.selectOptions(screen.getByLabelText("编辑状态"), "warning");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(updateRouteCredential).toHaveBeenCalledWith("cred-official-1", {
        display_name: "Updated Team Account",
        email: "team@example.com",
        status: "warning",
        route_priority: 3,
        max_concurrency: 1,
        secret_payload_json: "{\n  \"access_token\": \"at\",\n  \"refresh_token\": \"rt\"\n}",
        config_json: expect.stringContaining('"pipeline"'),
        preview_json: "{\n  \"auth_json\": {}\n}",
      }),
    );
  });

  it("edits model mappings for an official account", async () => {
    const official = {
      ...credentialsFixture[0],
      config_json: JSON.stringify({
        type: "codex",
        model_mappings: [{ from: "gpt-5", to: "old-upstream" }],
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([official]);
    vi.mocked(updateRouteCredential).mockResolvedValue(official);

    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    expect(screen.getByLabelText("请求模型 1")).toHaveValue("gpt-5");
    await userEvent.clear(screen.getByLabelText("上游模型 1"));
    await userEvent.type(screen.getByLabelText("上游模型 1"), "official-upstream");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    expect(JSON.parse(payload.config_json)).toMatchObject({
      type: "codex",
      model_mappings: [{ from: "gpt-5", to: "official-upstream" }],
    });
  });

  it("saves the relay balance provider chosen in the advanced tab", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("编辑 余额查询 new-api"));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(updateRouteCredential).mock.calls.at(-1);
    const config = JSON.parse(lastCall![1].config_json);
    expect(config.relay_balance).toEqual({ provider: "new_api" });
  });

  // A new-api panel usually hands out keys it marked "unlimited", and the
  // token-scoped endpoint then reports a spend and no balance. Reading the account
  // behind the key needs the panel's own access token, which belongs with the
  // api_key in the secret rather than in the config block.
  it("stores the relay panel access token beside the api key", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("编辑 余额查询 new-api"));
    await userEvent.type(
      screen.getByLabelText("编辑 余额查询面板访问令牌"),
      "pat-panel-token",
    );
    // The panel refuses an access-token request without a matching New-Api-User
    // header on every current stable release, so the id travels with the token.
    await userEvent.type(screen.getByLabelText("编辑 余额查询面板用户 ID"), "abc7x");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(updateRouteCredential).mock.calls.at(-1);
    expect(JSON.parse(lastCall![1].secret_payload_json)).toEqual({
      api_key: "sk-test",
      relay_balance_access_token: "pat-panel-token",
      relay_balance_access_token_user_id: "7",
    });
  });

  // The box is the only way back out: leaving the key in place on an empty field
  // would make a pasted-by-mistake token impossible to remove from the drawer.
  it("drops the stored access token when the box is emptied", async () => {
    const withToken = {
      ...credentialsFixture[1],
      secret_payload_json: JSON.stringify({
        api_key: "sk-test",
        relay_balance_access_token: "pat-stale",
        relay_balance_access_token_user_id: "7",
      }),
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], withToken]);
    vi.mocked(updateRouteCredential).mockResolvedValue(withToken);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    const tokenField = screen.getByLabelText("编辑 余额查询面板访问令牌");
    expect(tokenField).toHaveValue("pat-stale");
    expect(screen.getByLabelText("编辑 余额查询面板用户 ID")).toHaveValue("7");
    await userEvent.clear(tokenField);
    await userEvent.clear(screen.getByLabelText("编辑 余额查询面板用户 ID"));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(updateRouteCredential).mock.calls.at(-1);
    expect(JSON.parse(lastCall![1].secret_payload_json)).toEqual({ api_key: "sk-test" });
  });

  // 立即查询 asks the backend to read the account as stored, so a token typed but
  // not saved comes back as "余额 不限" — the reading it was pasted to replace.
  it("warns that an unsaved balance setting will not be used by 立即查询", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    expect(screen.queryByText(/刚改的这些要先保存/)).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("编辑 余额查询 new-api"));
    expect(await screen.findByText(/刚改的这些要先保存/)).toBeInTheDocument();
  });

  it("clears a panel credential when the account Base URL changes before saving", async () => {
    renderScreen();
    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("创建 余额查询 new-api"));
    fireEvent.change(screen.getByLabelText("创建 余额查询面板访问令牌"), { target: { value: "fixture-panel" } });
    await openFormTab("基础");
    fireEvent.change(screen.getByLabelText("Base URL"), { target: { value: "https://second.example.test/v1" } });
    await openFormTab("高级");
    expect(screen.getByLabelText("创建 余额查询面板访问令牌")).toHaveValue("");
  });

  it("sends the panel access token when creating a new-api relay account", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "Relay");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-relay");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("创建 余额查询 new-api"));
    await userEvent.type(
      screen.getByLabelText("创建 余额查询面板访问令牌"),
      "pat-panel-token",
    );
    await userEvent.type(screen.getByLabelText("创建 余额查询面板用户 ID"), "7");
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(createApiRouteCredential).mock.calls.at(-1);
    expect(lastCall![0]).toMatchObject({
      relay_balance_provider: "new_api",
      relay_balance_access_token: "pat-panel-token",
      relay_balance_access_token_user_id: "7",
    });
  });

  // The token box only exists for new-api: sub2api reads the account's own key and
  // a custom endpoint is whatever URL the user named.
  it("offers the access token box only for the new-api dialect", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("编辑 余额查询 sub2api"));
    expect(screen.queryByLabelText("编辑 余额查询面板访问令牌")).not.toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("编辑 余额查询 new-api"));
    expect(screen.getByLabelText("编辑 余额查询面板访问令牌")).toBeInTheDocument();
  });

  it("sends the SaaS account security key when creating an ai-switch-saas relay account", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "新增账号" }));
    await userEvent.type(screen.getByLabelText("API 账号名称"), "AI Switch SaaS");
    await userEvent.type(screen.getByLabelText("API Key"), "sk-relay");
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("创建 余额查询 AI Switch SaaS"));
    await userEvent.type(
      screen.getByLabelText("创建 余额查询 SaaS 账户安全密钥"),
      "sk-saas-account-test",
    );
    await userEvent.click(screen.getByRole("button", { name: "保存账号" }));

    await waitFor(() => expect(createApiRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(createApiRouteCredential).mock.calls.at(-1);
    expect(lastCall![0]).toMatchObject({
      relay_balance_provider: "ai-switch-saas",
      relay_balance_access_token: "sk-saas-account-test",
    });
    expect(lastCall![0].relay_balance_access_token_user_id).toBeUndefined();
  });

  it("refuses a custom balance query with no request URL", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("编辑 余额查询 自定义"));
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      (await screen.findAllByText(/自定义余额查询需要填写请求 URL/)).length,
    ).toBeGreaterThan(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("saves the declared paths of a custom balance query", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[1]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    await userEvent.click(screen.getByLabelText("编辑 余额查询 自定义"));
    await userEvent.type(
      screen.getByLabelText("编辑 余额查询请求 URL"),
      "https://panel.example.com/api/billing",
    );
    await userEvent.type(
      screen.getByLabelText("编辑 余额查询剩余额度路径"),
      "data.left",
    );
    await userEvent.type(screen.getByLabelText("编辑 余额查询换算除数"), "1000");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const lastCall = vi.mocked(updateRouteCredential).mock.calls.at(-1);
    expect(JSON.parse(lastCall![1].config_json).relay_balance).toEqual({
      provider: "custom",
      endpoint: "https://panel.example.com/api/billing",
      remaining_path: "data.left",
      divisor: 1000,
    });
  });

  it("shows the stored balance on the account row and re-queries it from the badge", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          remaining: 37.7,
          used: 12.3,
          limit: 50,
          unit: "USD",
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockImplementation(async () => [
      credentialsFixture[0],
      relayAccount,
    ]);
    vi.mocked(refreshRouteCredentialRelayBalance).mockResolvedValue({
      credential: relayAccount,
      updated: true,
      source: "new_api",
      message: null,
    });
    renderScreen();

    expect(
      await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`),
    ).toHaveTextContent(/^\$37\.70$/);
    // 有读数时刷新图标只在悬停/聚焦时追加，静止的 tag 保持干净。
    expect(screen.getByTestId(`credential-relay-balance-refresh-${relayAccount.id}`)).toHaveClass(
      "hidden",
    );

    // The accessible name carries the amount the badge visibly shows: an
    // aria-label of just "查询 X 余额" would override it and leave a screen
    // reader with no balance at all.
    await userEvent.click(
      screen.getByRole("button", { name: "查询 API Account 余额（当前 $37.70）" }),
    );
    await waitFor(() =>
      expect(refreshRouteCredentialRelayBalance).toHaveBeenCalledWith(relayAccount.id),
    );
  });

  it("hides the sub2api wallet placeholder from a stored balance snapshot", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "sub2api" },
        relay_balance_snapshot: {
          provider: "sub2api",
          remaining: 4.25,
          unit: "USD",
          plan_name: "钱包余额",
          source_url: "https://panel.example.com/v1/usage",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    renderScreen();

    const badge = await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^\$4\.25$/);
    expect(badge).not.toHaveTextContent("钱包余额");
    expect(badge).not.toHaveAttribute("title", expect.stringContaining("套餐 钱包余额"));
  });

  it("shows the relay plan in the balance badge and its details on hover", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "sub2api" },
        relay_balance_snapshot: {
          provider: "sub2api",
          remaining: 37.7,
          used: 12.3,
          limit: 50,
          unit: "USD",
          plan_name: "Claude Max",
          group_name: "vip",
          expires_at: "2026-10-01T00:00:00Z",
          source_url: "https://panel.example.com/v1/usage",
          checked_at: "2026-09-02T12:00:00Z",
          notes: ["订阅 5 小时窗口剩余 80%"],
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    renderScreen();

    const badge = await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^\$37\.70 · Claude Max$/);
    expect(badge).not.toHaveTextContent("vip");
    expect(badge).toHaveAttribute("title", expect.stringContaining("套餐 Claude Max"));
    expect(badge).not.toHaveAttribute("title", expect.stringContaining("API Key 用户组 vip"));
    expect(badge).toHaveAttribute("title", expect.stringContaining("到期 2026-10-01T00:00:00Z"));
    expect(badge).toHaveAttribute("title", expect.stringContaining("订阅 5 小时窗口剩余 80%"));
    expect(
      screen.getByRole("button", {
        name: "查询 API Account 余额（当前 $37.70 · Claude Max）",
      }),
    ).toBe(badge);

    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    await userEvent.click(screen.getByLabelText("显示API Key 用户组名"));
    expect(badge).toHaveTextContent(/^\$37\.70 · Claude Max · vip$/);
    expect(badge).toHaveAttribute("title", expect.stringContaining("API Key 用户组 vip"));
    expect(
      screen.getByRole("button", {
        name: "查询 API Account 余额（当前 $37.70 · Claude Max · vip）",
      }),
    ).toBe(badge);
  });

  it("keeps an unlimited balance on the row badge that replaced the wallet", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          unlimited: true,
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    renderScreen();

    const badge = await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^不限$/);
    expect(badge).toHaveAttribute(
      "title",
      expect.stringContaining("来源 https://panel.example.com/api/usage/token/"),
    );
    // 右侧的钱包图标没了，余额只剩这一个入口，不再出现两个都叫「查询…余额」的按钮。
    expect(screen.getAllByRole("button", { name: /查询 API Account 余额/ })).toEqual([badge]);
  });

  it("keeps an unlimited balance badge on account cards", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          unlimited: true,
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    renderScreen();

    await selectAccountLayout("卡片模式");

    const card = await screen.findByTestId(`account-card-${relayAccount.id}`);
    const badge = within(card).getByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^不限$/);
    expect(badge).toHaveAttribute(
      "title",
      expect.stringContaining("来源 https://panel.example.com/api/usage/token/"),
    );
  });

  it("shows an account-level balance without a prefix and keeps its details on hover", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          remaining: 12.3,
          used: 7.7,
          unit: "USD",
          account_level: true,
          source_url: "https://panel.example.com/api/user/self",
          checked_at: "2026-09-02T12:00:00Z",
          notes: ["令牌不限额度，显示的是面板账户余额"],
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    renderScreen();

    const badge = await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^\$12\.30$/);
    expect(badge).toHaveAttribute(
      "title",
      expect.stringContaining("令牌不限额度，显示的是面板账户余额"),
    );

    await userEvent.click(screen.getByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    expect(screen.getByText("账户余额 $12.30", { exact: true })).toBeInTheDocument();
  });

  it("keeps a stored balance visible when a batch refresh fails for that account", async () => {
    // A batch refresh writes an `error` for every account whose panel did not
    // answer. Hiding the badge on that signal turned one timed-out panel into
    // "balance gone" on the row while the stored reading was still good.
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          remaining: 37.7,
          unit: "USD",
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockImplementation(async () => [
      credentialsFixture[0],
      relayAccount,
    ]);
    vi.mocked(refreshRouteCredentialsRelayBalance).mockResolvedValue([
      {
        credential: relayAccount,
        updated: false,
        source: "error",
        message: "余额查询地址都没有应答 (panel.example.com: timed out)",
      },
    ]);
    renderScreen();

    const badge = await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`);
    expect(badge).toHaveTextContent(/^\$37\.70$/);

    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "查询中转站余额" }));
    await waitFor(() => expect(refreshRouteCredentialsRelayBalance).toHaveBeenCalled());

    const notice = await screen.findByText("中转站账号 1 个 · 失败 1");
    expect(screen.getByTestId("floating-operation-notices")).toContainElement(notice);
    expect(screen.getByTestId("account-workspace")).not.toContainElement(notice);
    await userEvent.click(screen.getByRole("button", { name: "关闭余额查询提示" }));
    expect(notice).not.toBeInTheDocument();

    // Still there, and the failure is reachable through the badge's title.
    expect(
      await screen.findByTestId(`credential-relay-balance-${relayAccount.id}`),
    ).toHaveTextContent(/^\$37\.70$/);
    expect(
      screen.getByRole("button", { name: /查询 API Account 余额（上次查询失败）/ }),
    ).toBeInTheDocument();
    // 读数还是好的，色调就不变——那个红是留给 remaining <= 0 的。失败只由常显的
    // 红色刷新图标和 tooltip 承担。
    expect(screen.getByTestId(`credential-relay-balance-${relayAccount.id}`)).toHaveClass(
      "text-teal-800",
    );
    const staleIcon = screen.getByTestId(`credential-relay-balance-refresh-${relayAccount.id}`);
    expect(staleIcon).not.toHaveClass("hidden");
    expect(staleIcon).toHaveClass("text-rose-600");
  });

  it("spins the balance icons while a batch query is still in flight", async () => {
    // 批量查询期间列表里一点动静都没有：行内图标只认单账号刷新，菜单里的钱包只是
    // 明暗闪烁。整列变灰和「正在查」是两件事。
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          remaining: 37.7,
          unit: "USD",
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockImplementation(async () => [
      credentialsFixture[0],
      relayAccount,
    ]);
    let finishBatch: (() => void) | undefined;
    vi.mocked(refreshRouteCredentialsRelayBalance).mockImplementation(
      () =>
        new Promise((resolve) => {
          finishBatch = () =>
            resolve([
              { credential: relayAccount, updated: true, source: "new_api", message: null },
            ]);
        }),
    );
    renderScreen();

    const icon = await screen.findByTestId(
      `credential-relay-balance-refresh-${relayAccount.id}`,
    );
    expect(icon).toHaveClass("hidden");

    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "查询中转站余额" }));
    await waitFor(() => expect(refreshRouteCredentialsRelayBalance).toHaveBeenCalled());

    // 这一行正在这批里，图标就得转，而且不能还藏在 hover 后面。
    expect(icon).toHaveClass("animate-spin");
    expect(icon).not.toHaveClass("hidden");
    // 菜单里那个入口自己也在转，钱包暂时让位给转圈的刷新图标。
    await userEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.getByTestId("relay-balance-platform-icon")).toHaveClass("animate-spin");

    await act(async () => {
      finishBatch?.();
    });
    await waitFor(() => expect(icon).not.toHaveClass("animate-spin"));
  });

  it("keeps B's drawer and save independent when A's balance invalidation finishes late", async () => {
    const account = (name: string, remaining: number) => ({
      ...credentialsFixture[1], id: name, display_name: `Relay ${name}`,
      config_json: JSON.stringify({
        base_url: "https://panel.example.test/v1", interface_format: "openai", model_mappings: [],
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: { provider: "new_api", remaining, unit: "USD",
          source_url: "https://panel.example.test/api/usage/token/", checked_at: "2026-09-02T12:00:00Z" },
      }),
    });
    const a = account("A", 5), b = account("B", 17);
    vi.mocked(listRouteCredentials).mockResolvedValue([a, b]);
    vi.mocked(refreshRouteCredentialRelayBalance).mockResolvedValue({
      credential: account("A", 93), updated: true, source: "new_api", message: null,
    });
    vi.mocked(updateRouteCredential).mockResolvedValue(b);
    const client = createQueryClient();
    renderScreen("codex", "out_of_pool", false, client);
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Relay A" }));
    await openFormTab("高级");
    let finish!: () => void;
    const pending = new Promise<void>(resolve => { finish = resolve; });
    const invalidate = vi.spyOn(client, "invalidateQueries").mockReturnValueOnce(pending);
    await userEvent.click(screen.getByRole("button", { name: "立即查询" }));
    await waitFor(() => expect(invalidate).toHaveBeenCalled());
    await userEvent.click(screen.getByLabelText("关闭编辑账号"));
    await userEvent.click(await screen.findByRole("button", { name: "编辑 Relay B" }));
    await openFormTab("高级");
    const drawer = within(screen.getByRole("dialog"));
    expect(drawer.getByText(/\$17\.00/)).toBeVisible();
    await act(async () => { finish(); await pending; });
    await waitFor(() => expect(client.isMutating()).toBe(0));
    expect(drawer.queryByText(/\$93\.00/)).toBeNull();
    expect(drawer.getByText(/\$17\.00/)).toBeVisible();
    await openFormTab("基础");
    fireEvent.change(screen.getByLabelText("编辑账号名称"), { target: { value: "Renamed B" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const [id, input] = vi.mocked(updateRouteCredential).mock.calls.at(-1)!;
    expect(id).toBe(b.id);
    expect(JSON.parse(input.config_json).relay_balance_snapshot.remaining).toBe(17);
  });

  it("spins the drawer's 立即查询 icon while that account's balance query runs", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        relay_balance: { provider: "new_api" },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    let finishQuery: (() => void) | undefined;
    vi.mocked(refreshRouteCredentialRelayBalance).mockImplementation(
      () =>
        new Promise((resolve) => {
          finishQuery = () =>
            resolve({
              credential: relayAccount,
              updated: false,
              source: "new_api",
              message: null,
            });
        }),
    );
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 API Account" }));
    await openFormTab("高级");
    // 抽屉盖住了行内那颗转着的徽标，按钮自己不动就等于查询没有反馈——它只是变灰。
    const icon = screen.getByTestId("relay-balance-instant-icon");
    expect(icon).not.toHaveClass("animate-spin");

    await userEvent.click(screen.getByRole("button", { name: "立即查询" }));
    await waitFor(() => expect(icon).toHaveClass("animate-spin"));

    await act(async () => {
      finishQuery?.();
    });
    await waitFor(() =>
      expect(screen.getByTestId("relay-balance-instant-icon")).not.toHaveClass("animate-spin"),
    );
  });

  it("fills the badge with the balance after a successful query", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        relay_balance: { provider: "new_api" },
      }),
    };
    const updatedRelayAccount = {
      ...relayAccount,
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        relay_balance: { provider: "new_api" },
        relay_balance_snapshot: {
          provider: "new_api",
          remaining: 90,
          unit: "CNY",
          source_url: "https://panel.example.com/api/usage/token/",
          checked_at: "2026-09-02T12:00:00Z",
        },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    vi.mocked(refreshRouteCredentialRelayBalance).mockResolvedValue({
      credential: updatedRelayAccount,
      updated: true,
      source: "new_api",
      message: null,
    });
    renderScreen();

    const queryButton = await screen.findByRole("button", { name: "查询 API Account 余额" });
    // 刚开启余额查询还没有读数，tag 只剩一个常显的刷新图标——第一次余额就靠它取。
    expect(queryButton.textContent).toBe("");
    expect(
      screen.getByTestId(`credential-relay-balance-refresh-${relayAccount.id}`),
    ).not.toHaveClass("hidden");

    await userEvent.click(queryButton);

    await waitFor(() => {
      expect(queryButton).toHaveTextContent(/^90\.00 CNY$/);
      expect(queryButton).toHaveClass("text-teal-800");
    });
  });

  it("turns the badge rose and puts the balance query error in its tooltip", async () => {
    const relayAccount = {
      ...credentialsFixture[1],
      config_json: JSON.stringify({
        base_url: "https://panel.example.com/v1",
        interface_format: "openai",
        relay_balance: { provider: "new_api" },
      }),
    };
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[0], relayAccount]);
    vi.mocked(refreshRouteCredentialRelayBalance).mockRejectedValue(
      new Error("余额接口没有返回 JSON"),
    );
    renderScreen();

    const queryButton = await screen.findByRole("button", { name: "查询 API Account 余额" });
    await userEvent.click(queryButton);

    await waitFor(() => {
      expect(queryButton).toHaveClass("text-rose-700");
      expect(queryButton).toHaveAttribute("title", "余额接口没有返回 JSON");
    });
    const icon = screen.getByTestId(`credential-relay-balance-refresh-${relayAccount.id}`);
    expect(icon).not.toHaveClass("hidden");
    expect(icon).toHaveClass("text-rose-600");
  });

  it("leaves the balance action off accounts that have not enabled querying", async () => {
    renderScreen();

    expect(await screen.findByRole("button", { name: "编辑 API Account" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "查询 API Account 余额" }),
    ).not.toBeInTheDocument();
  });

  it("saves per-account scheduled recovery settings", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openFormTab("请求处理");
    await userEvent.selectOptions(screen.getByLabelText("自动恢复模式"), "scheduled");
    fireEvent.change(screen.getByLabelText("恢复时间 1"), { target: { value: "03:30" } });
    await userEvent.click(screen.getByLabelText("添加恢复时间"));
    fireEvent.change(screen.getByLabelText("恢复时间 2"), { target: { value: "15:45" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(setRouteCredentialRecovery).toHaveBeenCalledWith("cred-official-1", {
        mode: "scheduled",
        times: ["03:30", "15:45"],
        probe_interval_minutes: null,
      }),
    );
  });

  it("saves the failure cooldown and error status toggles only in the health plugin", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[0]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("账号故障处理");

    const cooldownToggle = screen.getByLabelText("账号故障处理 启用短暂冷却");
    const errorStatusToggle = screen.getByLabelText("账号故障处理 标记账号异常");
    expect(cooldownToggle).not.toBeChecked();
    expect(errorStatusToggle).toBeChecked();

    await userEvent.click(cooldownToggle);
    await userEvent.click(errorStatusToggle);
    fireEvent.change(screen.getByLabelText("账号故障处理 冷却秒数"), { target: { value: "25" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const config = JSON.parse(payload.config_json);
    expect(config.failure_policy).toBeUndefined();
    expect(config.pipeline.recovery.chain).toContainEqual(expect.objectContaining({
      id: "builtin.recovery.accountHealth", enabled: true,
      config: expect.objectContaining({ cooldown_enabled: true, cooldown_seconds: 25, error_status_enabled: false }),
    }));
  });

  it("rejects a failure cooldown outside the supported range", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("账号故障处理");
    fireEvent.change(screen.getByLabelText("账号故障处理 冷却秒数"), { target: { value: "0" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      (await screen.findAllByText("失败冷却需在 1 到 86400 秒之间。")).length,
    ).toBeGreaterThan(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("saves the stream continuation and failover switches only in their plugins", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[0]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("失败重试");
    const failoverToggle = screen.getByLabelText("失败重试 失败后允许换账号");
    expect(failoverToggle).toBeChecked();
    await userEvent.click(failoverToggle);
    await openRecoveryPlugin("流式恢复");
    expect(screen.getByLabelText("流式恢复 连接提前断开时续接")).toBeChecked();
    fireEvent.change(screen.getByLabelText("流式恢复 断流续接最多轮数"), { target: { value: "3" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const config = JSON.parse(payload.config_json);
    expect(config.failure_policy).toBeUndefined();
    expect(config.pipeline.recovery.chain).toEqual(expect.arrayContaining([
      expect.objectContaining({ id: "builtin.recovery.stream", config: expect.objectContaining({ stream_continue_enabled: true, stream_continue_max: 3 }) }),
      expect.objectContaining({ id: "builtin.recovery.retry", config: expect.objectContaining({ failover_enabled: false }) }),
    ]));
  });

  it("leaves continuation off for an account without the new keys", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[0]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openFormTab("请求处理");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const config = JSON.parse(payload.config_json);
    expect(config.failure_policy).toBeUndefined();
    expect(config.pipeline.recovery.chain).not.toContainEqual(expect.objectContaining({ id: "builtin.recovery.stream" }));
    expect(config.pipeline.recovery.chain).toContainEqual(expect.objectContaining({
      id: "builtin.recovery.retry", config: expect.objectContaining({ failover_enabled: true }),
    }));
  });

  it("rejects a continuation budget above the per-account ceiling", async () => {
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openRecoveryPlugin("流式恢复");
    fireEvent.change(screen.getByLabelText("流式恢复 断流续接最多轮数"), { target: { value: "11" } });
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    expect(
      (await screen.findAllByText("最多续写轮次必须是 0-10 的整数")).length,
    ).toBeGreaterThan(0);
    expect(updateRouteCredential).not.toHaveBeenCalled();
  });

  it("shows the transient failure count as its own status tag until a request succeeds", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], transient_failure_count: 3 },
      { ...credentialsFixture[1], transient_failure_count: 0 },
    ]);

    renderScreen();

    const failingRow = await screen.findByLabelText("放置在 Team Account 前");
    const failureTag = within(failingRow).getByText("错误 3 次");
    expect(failureTag).toBeInTheDocument();
    expect(failureTag.className).not.toMatch(/\bring-/);
    expect(within(failingRow).queryByText("正常")).not.toBeInTheDocument();

    const healthyRow = screen.getByLabelText("放置在 API Account 前");
    expect(within(healthyRow).getByText("正常")).toBeInTheDocument();
    expect(within(healthyRow).queryByText(/错误 \d+ 次/)).not.toBeInTheDocument();
  });

  it("keeps a revoked account's status tag even while transient failures are counted", async () => {
    vi.mocked(listRouteCredentials).mockResolvedValue([
      { ...credentialsFixture[0], status: "revoked", transient_failure_count: 2 },
    ]);

    renderScreen();

    const row = await screen.findByLabelText("放置在 Team Account 前");
    expect(within(row).getByText("已失效")).toBeInTheDocument();
    expect(within(row).queryByText("错误 2 次")).not.toBeInTheDocument();
  });

  it("saves official account User-Agent through request header middleware", async () => {
    vi.mocked(updateRouteCredential).mockResolvedValue(credentialsFixture[0]);
    renderScreen();

    await userEvent.click(await screen.findByRole("button", { name: "编辑 Team Account" }));
    await openFormTab("请求处理");
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }));
    await userEvent.click(screen.getByRole("tab", { name: "Request" }));
    await userEvent.click(screen.getByRole("button", { name: "添加中间件" }));
    await userEvent.click(screen.getByRole("button", { name: "添加 请求头设置" }));
    await userEvent.selectOptions(screen.getByLabelText("请求头设置 User-Agent 预设"), "browser");
    await userEvent.click(screen.getByRole("button", { name: "保存修改" }));

    await waitFor(() => expect(updateRouteCredential).toHaveBeenCalled());
    const payload = vi.mocked(updateRouteCredential).mock.calls[0][1];
    const config = JSON.parse(payload.config_json);
    expect(config.headers).toBeUndefined();
    expect(config.pipeline.request.chain[0].config.user_agent).toContain("Mozilla/5.0");
  });

  it("tests tool calls for a specific account and keeps its request details", async () => {
    renderScreen();
    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await userEvent.click(screen.getByLabelText("测试模块工具调用能力"));
    await userEvent.click(screen.getByLabelText("开始真实生成测试"));
    await waitFor(() => expect(routePoolTestModel).toHaveBeenCalledWith({
      platform: "codex", account_id: "cred-api-1", model: null, interface_format: "openai-responses", test_tool_call: true,
    }));
    expect(await screen.findByText("真实生成测试：通过")).toBeInTheDocument();
    expect(screen.getByText("模型输出")).toBeInTheDocument();
    expect(screen.getByText("ai-switch-ok")).toBeInTheDocument();
    expect(screen.getByText("HTTP 200 · 321 ms")).toBeInTheDocument();
    expect(screen.getByText(/Reply with exactly: ai-switch-ok/)).toBeInTheDocument();
    expect(screen.getByText(/choices/)).toBeInTheDocument();
    expect(startRouteProxy).not.toHaveBeenCalled();
    expect(writeRouteProxyConfigs).not.toHaveBeenCalled();
  });

  it("tests a single credential from the account row action", async () => {
    renderScreen();

    expect(await screen.findByLabelText("测试 API Account")).toBeEnabled();
    await userEvent.click(screen.getByLabelText("测试 API Account"));
    expect(await screen.findByLabelText("真实生成测试弹窗")).toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("开始真实生成测试"));

    await waitFor(() =>
      expect(routePoolTestModel).toHaveBeenCalledWith({
        platform: "codex",
        account_id: "cred-api-1",
        model: null,
        interface_format: "openai-responses",
      }),
    );
    expect(await screen.findByText("真实生成测试：通过")).toBeInTheDocument();
  });

  it("defaults Codex model tests to responses", async () => {
    renderScreen();

    await userEvent.click(await screen.findByLabelText("测试 API Account"));

    expect(screen.getByLabelText("测试接口 /responses")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByLabelText("测试接口 /chat/completions")).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  it("persists Chat Completions globally for pool and account tests", async () => {
    const first = renderScreen();

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await userEvent.click(screen.getByLabelText("测试接口 /chat/completions"));
    expect(window.localStorage.getItem(CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY)).toBe(
      "/chat/completions",
    );
    await userEvent.click(screen.getByLabelText("开始真实生成测试"));
    await waitFor(() =>
      expect(routePoolTestModel).toHaveBeenLastCalledWith({
        platform: "codex",
        account_id: "cred-api-1",
        model: null,
        interface_format: "openai",
      }),
    );
    first.unmount();
    renderScreen();
    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    expect(screen.getByLabelText("测试接口 /chat/completions")).toHaveAttribute("aria-pressed", "true");
  });

  it("does not show the endpoint selector for Claude", async () => {
    renderScreen("claude");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));

    expect(screen.queryByLabelText("测试接口 /responses")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("测试接口 /chat/completions")).not.toBeInTheDocument();
  });

  it("hydrates the test model from localStorage for that account", async () => {
    window.localStorage.setItem(
      MODEL_TEST_MODELS_STORAGE_KEY,
      JSON.stringify({
        "cred-api-1": { model: "gpt-5.6-sol", platform: "codex" },
      }),
    );

    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    expect(await screen.findByLabelText("弹窗测试模型")).toHaveValue("gpt-5.6-sol");
  });

  it("persists the test model only after the test starts", async () => {
    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await userEvent.type(await screen.findByLabelText("弹窗测试模型"), "  gpt-4o  ");
    // Typing must not reach storage; only submitting does.
    expect(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY)).toBeNull();

    await userEvent.click(screen.getByLabelText("开始真实生成测试"));

    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY) ?? "null"),
      ).toEqual({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
      }),
    );
    // What got stored must equal what was actually sent upstream.
    expect(routePoolTestModel).toHaveBeenCalledWith(
      expect.objectContaining({ account_id: "cred-api-1", model: "gpt-4o" }),
    );
  });

  it("keeps the optional test model separately for each account", async () => {
    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await userEvent.type(await screen.findByLabelText("弹窗测试模型"), "gpt-4o");
    await userEvent.click(screen.getByLabelText("关闭真实生成测试弹窗"));

    // A different account on the same platform starts empty.
    const officialTest = screen.getByLabelText("测试 Team Account");
    await waitFor(() => expect(officialTest).toBeEnabled());
    await userEvent.click(officialTest);
    const officialInput = await screen.findByLabelText("弹窗测试模型");
    expect(officialInput).toHaveValue("");
    await userEvent.type(officialInput, "gpt-5.5");
    await userEvent.click(screen.getByLabelText("关闭真实生成测试弹窗"));

    // Each account still remembers its own value.
    await userEvent.click(screen.getByLabelText("测试 API Account"));
    expect(await screen.findByLabelText("弹窗测试模型")).toHaveValue("gpt-4o");
    await userEvent.click(screen.getByLabelText("关闭真实生成测试弹窗"));

    await userEvent.click(screen.getByLabelText("测试 Team Account"));
    expect(await screen.findByLabelText("弹窗测试模型")).toHaveValue("gpt-5.5");
  });

  it("keeps the pool test model separate from any account cache", async () => {
    window.localStorage.setItem(
      MODEL_TEST_MODELS_STORAGE_KEY,
      JSON.stringify({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
        "pool:codex": { model: "gpt-5", platform: "codex" },
      }),
    );
    renderScreen("codex", "out_of_pool");
    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    expect(await screen.findByLabelText("弹窗测试模型")).toHaveValue("gpt-4o");
    expect(screen.queryByLabelText("真实生成测试算力池路由")).not.toBeInTheDocument();
  });

  it("drops the cached model when the field is cleared and the test starts", async () => {
    window.localStorage.setItem(
      MODEL_TEST_MODELS_STORAGE_KEY,
      JSON.stringify({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
        "pool:codex": { model: "gpt-5", platform: "codex" },
      }),
    );

    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await userEvent.clear(await screen.findByLabelText("弹窗测试模型"));
    await userEvent.click(screen.getByLabelText("开始真实生成测试"));

    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY) ?? "null"),
      ).toEqual({
        "pool:codex": { model: "gpt-5", platform: "codex" },
      }),
    );
  });

  it("prunes cached models for accounts that no longer exist", async () => {
    window.localStorage.setItem(
      MODEL_TEST_MODELS_STORAGE_KEY,
      JSON.stringify({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
        "cred-deleted": { model: "gpt-4.1", platform: "codex" },
        "cred-claude": { model: "claude-opus-4-8", platform: "claude" },
        "pool:codex": { model: "gpt-5", platform: "codex" },
      }),
    );

    renderScreen("codex", "out_of_pool");
    await screen.findByLabelText("测试 API Account");

    // Only this platform's orphan is dropped; other platforms and pool keys stay.
    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY) ?? "null"),
      ).toEqual({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
        "cred-claude": { model: "claude-opus-4-8", platform: "claude" },
        "pool:codex": { model: "gpt-5", platform: "codex" },
      }),
    );
  });

  it("keeps a half-typed test model when the account list refetches", async () => {
    window.localStorage.setItem(
      MODEL_TEST_MODELS_STORAGE_KEY,
      JSON.stringify({
        "cred-api-1": { model: "gpt-4o", platform: "codex" },
        "cred-official-1": { model: "gpt-5", platform: "codex" },
      }),
    );

    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    const input = await screen.findByLabelText("弹窗测试模型");
    await userEvent.clear(input);
    await userEvent.type(input, "gpt-5.6-sol");
    await waitFor(() => expect(transportTestState.statusHandler).not.toBeNull());

    // Drop the other account so the refetch both changes the query reference and
    // gives the prune a real orphan to remove. The resulting storage write is the
    // only reliable proof that the effect re-ran against the new list.
    vi.mocked(listRouteCredentials).mockResolvedValue([credentialsFixture[1]]);
    act(() => {
      transportTestState.statusHandler?.({
        platform: "codex",
        credential_id: "cred-official-1",
      });
    });
    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY) ?? "null"),
      ).toEqual({ "cred-api-1": { model: "gpt-4o", platform: "codex" } }),
    );

    // Pruning must not reload the whole map from storage: doing so would revert
    // the box to the last-submitted "gpt-4o" and eat what the user is typing.
    expect(screen.getByLabelText("弹窗测试模型")).toHaveValue("gpt-5.6-sol");
  });

  it("offers this account's mapped aliases plus baseline models in the single-account test dropdown", async () => {
    renderScreen("codex", "out_of_pool");

    await userEvent.click(await screen.findByLabelText("测试 API Account"));
    await screen.findByLabelText("弹窗测试模型");

    const datalist = document.getElementById("model-test-model-options");
    expect(datalist).not.toBeNull();
    const options = Array.from(datalist!.querySelectorAll("option")).map((option) => option.value);
    // 本账号映射别名 gpt-5 + codex 基线模型，不含其它平台。
    expect(options).toEqual([
      "gpt-5",
      "gpt-6-astra",
      "gpt-6.2-astra",
      "gpt-6.2-sol",
      "gpt-6.3-astra",
      "gpt-6.3-sol",
      "gpt-6.4-astra",
      "gpt-5.6-sol",
      "gpt-5.6-terra",
      "gpt-5.6-luna",
      "gpt-5.5",
    ]);
  });

  it("collapses row actions into an overflow menu when the account list is narrow", async () => {
    const globalRef = globalThis as unknown as { ResizeObserver?: unknown };
    const original = globalRef.ResizeObserver;
    // jsdom 下没有 ResizeObserver，注入桩即可让回调把 clientWidth(0) 判定为窄宽度并折叠。
    class StubResizeObserver {
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    globalRef.ResizeObserver = StubResizeObserver;
    try {
      renderScreen("codex", "out_of_pool");

      const overflow = await screen.findByLabelText("更多操作 API Account");
      expect(screen.queryByLabelText("测试 API Account")).not.toBeInTheDocument();
      expect(screen.queryByLabelText("编辑 API Account")).not.toBeInTheDocument();

      await userEvent.click(overflow);

      expect(await screen.findByRole("menu", { name: "API Account 操作菜单" })).toBeInTheDocument();
      expect(screen.getByLabelText("测试 API Account")).toBeInTheDocument();
      expect(screen.getByLabelText("编辑 API Account")).toBeInTheDocument();
    } finally {
      if (original === undefined) {
        delete globalRef.ResizeObserver;
      } else {
        globalRef.ResizeObserver = original;
      }
    }
  });

  it("closes the model connectivity result panel", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("测试 Team Account"));
    await userEvent.click(await screen.findByLabelText("开始真实生成测试"));
    expect(await screen.findByLabelText("真实生成测试结果")).toBeInTheDocument();

    await userEvent.click(screen.getByLabelText("关闭真实生成测试结果"));

    await waitFor(() =>
      expect(screen.queryByLabelText("真实生成测试结果")).not.toBeInTheDocument(),
    );
  });

  it("counts the model connectivity result down and closes it at zero", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("测试 Team Account"));

    // Swap in fake timers before the request resolves, so the countdown interval
    // the result arms is a fake one this test can drive.
    vi.useFakeTimers();
    fireEvent.click(screen.getByLabelText("开始真实生成测试"));
    await flushModelTest();

    expect(screen.getByLabelText("真实生成测试结果")).toBeInTheDocument();
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "30 秒后自动关闭",
    );

    act(() => {
      vi.advanceTimersByTime(29_000);
    });
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "1 秒后自动关闭",
    );

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(screen.queryByLabelText("真实生成测试结果")).not.toBeInTheDocument();
  });

  it("pauses the model connectivity result countdown while hovered", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("测试 Team Account"));

    vi.useFakeTimers();
    fireEvent.click(screen.getByLabelText("开始真实生成测试"));
    await flushModelTest();

    const result = screen.getByLabelText("真实生成测试结果");
    act(() => {
      vi.advanceTimersByTime(5_000);
    });
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "25 秒后自动关闭",
    );

    fireEvent.mouseEnter(result);
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "25 秒后自动关闭",
    );

    fireEvent.mouseLeave(result);
    act(() => {
      vi.advanceTimersByTime(24_000);
    });
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "1 秒后自动关闭",
    );

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(screen.queryByLabelText("真实生成测试结果")).not.toBeInTheDocument();
  });

  it("drops the countdown while the next model test runs and restarts it on the result", async () => {
    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("测试 Team Account"));

    vi.useFakeTimers();
    fireEvent.click(screen.getByLabelText("开始真实生成测试"));
    await flushModelTest();
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "30 秒后自动关闭",
    );

    act(() => {
      vi.advanceTimersByTime(20_000);
    });
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "10 秒后自动关闭",
    );

    // Hold the second test open: the countdown has to be gone while a request is
    // in flight, not run down what is left of the previous one.
    let releaseSecondTest: (outcome: RoutePoolModelTestOutcome) => void = () => undefined;
    vi.mocked(routePoolTestModel).mockReturnValue(
      new Promise<RoutePoolModelTestOutcome>((resolve) => {
        releaseSecondTest = resolve;
      }),
    );

    fireEvent.click(screen.getByLabelText("测试 Team Account"));
    fireEvent.click(screen.getByLabelText("开始真实生成测试"));
    await flushModelTest();

    expect(screen.getByLabelText("真实生成测试进行中")).toBeInTheDocument();
    expect(screen.queryByTestId("model-test-auto-close-countdown")).not.toBeInTheDocument();

    // A whole countdown's worth of time passing mid-request must not dismiss the
    // result that lands afterwards.
    act(() => {
      vi.advanceTimersByTime(45_000);
    });

    releaseSecondTest(modelTestOutcomeFixture({ duration_ms: 456 }));
    await flushModelTest();

    expect(screen.getByLabelText("真实生成测试结果")).toBeInTheDocument();
    expect(screen.getByTestId("model-test-auto-close-countdown")).toHaveTextContent(
      "30 秒后自动关闭",
    );
  });

  it("shows model connectivity failure details from the route test", async () => {
    vi.mocked(routePoolTestModel).mockResolvedValue(
      modelTestOutcomeFixture({
        response_status: 401,
        response_body: "{\"error\":{\"message\":\"bad key\"}}",
        response_text: null,
        success: false,
        duration_ms: 88,
      }),
    );

    poolStateByPlatform.set("codex", ["cred-official-1"]);
    renderScreen("codex", "in_pool");

    await userEvent.click(await screen.findByLabelText("测试 Team Account"));
    await userEvent.click(await screen.findByLabelText("开始真实生成测试"));

    expect(await screen.findByText("真实生成测试：失败")).toBeInTheDocument();
    expect(screen.getByText("HTTP 401 · 88 ms")).toBeInTheDocument();
    expect(screen.getByText(/bad key/)).toBeInTheDocument();
    expect(screen.getByText("Team Account")).toBeInTheDocument();
  });

  // Per-model cooldown: the row badge, its hover detail and the drawer section.
  // Built per call rather than once: the cooling deadline is relative to now, and
  // this suite is long enough that a shared constant could expire mid-run.
  function modelStatesFixture(): RouteCredentialModelState[] {
    return [
      {
        route_credential_id: "cred-api-1",
        model_key: "upstream-sol",
        aliases: ["gpt-5.6-sol"],
        status: "ok",
        transient_failure_count: 2,
        cooldown_until: new Date(Date.now() + 45_000).toISOString(),
        semantic_failure_streak_count: 0,
        last_failure_kind: "upstream_status",
        last_failure_message: "upstream returned 429",
        last_failure_response_json: null,
        created_at: "2026-09-02T00:00:00Z",
        updated_at: "2026-09-02T00:00:00Z",
      },
      {
        route_credential_id: "cred-api-1",
        model_key: "upstream-glm",
        aliases: ["glm-5.3"],
        status: "ok",
        transient_failure_count: 0,
        cooldown_until: null,
        semantic_failure_streak_count: 0,
        last_failure_kind: null,
        last_failure_message: null,
        last_failure_response_json: null,
        created_at: "2026-09-02T00:00:00Z",
        updated_at: "2026-09-02T00:00:00Z",
      },
      {
        route_credential_id: "cred-api-1",
        model_key: "upstream-held",
        aliases: ["held-model"],
        status: "paused",
        transient_failure_count: 0,
        cooldown_until: null,
        semantic_failure_streak_count: 0,
        last_failure_kind: null,
        last_failure_message: null,
        last_failure_response_json: null,
        created_at: "2026-09-02T00:00:00Z",
        updated_at: "2026-09-02T00:00:00Z",
      },
    ];
  }

  function credentialsWithModelStates(
    states: RouteCredentialModelState[] = modelStatesFixture(),
  ): RouteCredential[] {
    return credentialsFixture.map((credential) =>
      credential.id === "cred-api-1" ? { ...credential, model_states: states } : credential,
    );
  }

  // The pool segment is empty by default, so seed membership before asserting on
  // a row rendered under 算力池.
  function renderPoolWithModelStates(credentials = credentialsWithModelStates()) {
    vi.mocked(listRouteCredentials).mockResolvedValue(credentials);
    poolStateByPlatform.set("codex", ["cred-api-1"]);
    return renderScreen("codex", "in_pool");
  }

  it("在账号行显示不可用模型的汇总徽章", async () => {
    renderPoolWithModelStates();

    const badge = await screen.findByTestId("credential-model-issues-cred-api-1");
    // One cooling model plus one paused model; the healthy one is not counted.
    expect(badge).toHaveTextContent("模型 2 不可用");
  });

  it("不为全部模型健康的账号显示模型徽章", async () => {
    renderPoolWithModelStates(credentialsWithModelStates([modelStatesFixture()[1]]));

    expect(await screen.findByText("API Account")).toBeInTheDocument();
    expect(screen.queryByTestId("credential-model-issues-cred-api-1")).toBeNull();
  });

  it("悬停徽章时展示逐模型明细", async () => {
    renderPoolWithModelStates();

    const detail = await screen.findByTestId("credential-model-detail-cred-api-1");
    expect(detail).toHaveTextContent("upstream-sol");
    // Aliases matter: the user configured "gpt-5.6-sol", not the upstream name.
    expect(detail).toHaveTextContent("gpt-5.6-sol");
    expect(detail).toHaveTextContent("upstream-held");
    expect(detail).toHaveTextContent("已暂停");
    expect(detail).not.toHaveTextContent("upstream-glm");
  });

  it("在编辑抽屉里列出全部已知模型并可暂停", async () => {
    vi.mocked(setRouteCredentialModelStatus).mockResolvedValue(credentialsWithModelStates()[1]);
    renderPoolWithModelStates();
    await userEvent.click(await screen.findByLabelText("编辑 API Account"));
    await openFormTab("请求处理");

    const section = await screen.findByLabelText("模型状态");
    // Healthy models are listed too, so a model can be paused before it fails.
    expect(section).toHaveTextContent("upstream-glm");

    await userEvent.click(screen.getByLabelText("暂停模型 upstream-glm"));
    expect(setRouteCredentialModelStatus).toHaveBeenCalledWith(
      "cred-api-1",
      "upstream-glm",
      "paused",
    );
  });

  it("可恢复已暂停的模型", async () => {
    vi.mocked(setRouteCredentialModelStatus).mockResolvedValue(credentialsWithModelStates()[1]);
    renderPoolWithModelStates();
    await userEvent.click(await screen.findByLabelText("编辑 API Account"));
    await openFormTab("请求处理");

    await userEvent.click(await screen.findByLabelText("恢复模型 upstream-held"));
    expect(setRouteCredentialModelStatus).toHaveBeenCalledWith(
      "cred-api-1",
      "upstream-held",
      "ok",
    );
  });

  it("暂停模型不会丢弃抽屉里未保存的修改", async () => {
    // The mutation hands back a fresh account row so the model list can update.
    // Re-hydrating the whole form from it would silently throw away whatever the
    // user has typed but not saved.
    vi.mocked(setRouteCredentialModelStatus).mockResolvedValue(credentialsWithModelStates()[1]);
    renderPoolWithModelStates();
    await userEvent.click(await screen.findByLabelText("编辑 API Account"));

    await userEvent.clear(screen.getByLabelText("编辑账号名称"));
    await userEvent.type(screen.getByLabelText("编辑账号名称"), "Renamed But Unsaved");

    await openFormTab("请求处理");
    await userEvent.click(await screen.findByLabelText("暂停模型 upstream-glm"));
    await waitFor(() => expect(setRouteCredentialModelStatus).toHaveBeenCalled());

    await openFormTab("基础");
    expect(screen.getByLabelText("编辑账号名称")).toHaveValue("Renamed But Unsaved");
  });

  it("可解除单个模型的冷却", async () => {
    vi.mocked(clearRouteCredentialModelState).mockResolvedValue(credentialsWithModelStates()[1]);
    renderPoolWithModelStates();
    await userEvent.click(await screen.findByLabelText("编辑 API Account"));
    await openFormTab("请求处理");

    await userEvent.click(await screen.findByLabelText("解除模型 upstream-sol"));
    expect(clearRouteCredentialModelState).toHaveBeenCalledWith("cred-api-1", "upstream-sol");
  });

  it("一次解除全部非暂停模型", async () => {
    vi.mocked(clearRouteCredentialModelState).mockResolvedValue(credentialsWithModelStates()[1]);
    renderPoolWithModelStates();
    await userEvent.click(await screen.findByLabelText("编辑 API Account"));
    await openFormTab("请求处理");

    await userEvent.click(await screen.findByLabelText("解除全部模型冷却"));
    // Only the cooling model: a paused one is the user's own decision, and a
    // healthy model has no state to clear.
    expect(clearRouteCredentialModelState).toHaveBeenCalledTimes(1);
    expect(clearRouteCredentialModelState).toHaveBeenCalledWith("cred-api-1", "upstream-sol");
  });

  it("已失效账号不显示模型徽章", async () => {
    renderPoolWithModelStates(
      credentialsFixture.map((credential) =>
        credential.id === "cred-api-1"
          ? { ...credential, status: "revoked" as const, model_states: modelStatesFixture() }
          : credential,
      ),
    );

    // The account itself is dead; per-model detail would only add noise.
    expect(await screen.findByText("API Account")).toBeInTheDocument();
    expect(screen.queryByTestId("credential-model-issues-cred-api-1")).toBeNull();
  });

  // Account-level cooldown had no manual exit at all: it could only be waited
  // out, while every model under it already had 解除.
  function coolingCredentials(secondsFromNow = 45) {
    return credentialsFixture.map((credential) =>
      credential.id === "cred-api-1"
        ? {
            ...credential,
            cooldown_until: new Date(Date.now() + secondsFromNow * 1000).toISOString(),
            next_retry_at: new Date(Date.now() + secondsFromNow * 1000).toISOString(),
            transient_failure_count: 3,
          }
        : credential,
    );
  }

  async function openCooldownDialog(secondsFromNow = 45) {
    renderPoolWithModelStates(coolingCredentials(secondsFromNow));
    await userEvent.click(await screen.findByTestId("credential-cooldown-cred-api-1"));
    return screen.findByLabelText("剩余冷却秒数");
  }

  it("点击账号冷却徽章会打开冷却弹窗", async () => {
    const field = await openCooldownDialog();

    expect(screen.getByRole("dialog")).toHaveTextContent("账号冷却");
    // Seeded from what is actually left, so 保存 without touching anything cannot
    // silently extend the wait.
    expect(Number((field as HTMLInputElement).value)).toBeGreaterThan(0);
    expect(screen.getByRole("dialog")).toHaveTextContent("已累计错误 3 次");
  });

  it("可在弹窗里延长账号的剩余冷却", async () => {
    vi.mocked(setRouteCredentialCooldown).mockResolvedValue(coolingCredentials()[1]);
    const field = await openCooldownDialog();

    await userEvent.clear(field);
    await userEvent.type(field, "120");
    await userEvent.click(screen.getByLabelText("延长冷却 1 分"));
    expect(field).toHaveValue(180);

    await userEvent.click(screen.getByRole("button", { name: "保存" }));
    expect(setRouteCredentialCooldown).toHaveBeenCalledWith("cred-api-1", 180);
  });

  it("缩短到 0 以下时停在 1 秒而不是发出非法值", async () => {
    vi.mocked(setRouteCredentialCooldown).mockResolvedValue(coolingCredentials()[1]);
    const field = await openCooldownDialog();

    await userEvent.clear(field);
    await userEvent.type(field, "30");
    await userEvent.click(screen.getByLabelText("缩短冷却 1 分"));
    // 1 秒是「几乎立刻」的合法写法；真正的归零走「立即解除冷却」。
    expect(field).toHaveValue(1);
  });

  it("可一键解除账号冷却", async () => {
    vi.mocked(clearRouteCredentialFailureState).mockResolvedValue(coolingCredentials()[1]);
    await openCooldownDialog();

    await userEvent.click(screen.getByLabelText("解除账号冷却"));
    expect(clearRouteCredentialFailureState).toHaveBeenCalledWith("cred-api-1");
  });

  it("超出上限的冷却秒数不会发出请求", async () => {
    const field = await openCooldownDialog();

    await userEvent.clear(field);
    await userEvent.type(field, "86401");
    await userEvent.click(screen.getByRole("button", { name: "保存" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("剩余冷却需在 1 到 86400 秒之间");
    expect(setRouteCredentialCooldown).not.toHaveBeenCalled();
  });
});

describe("route proxy status polling", () => {
  it("stops once the proxy is running", () => {
    expect(routeProxyPollInterval({ running: true }, 0)).toBe(false);
  });

  it("backs off instead of hammering a stopped proxy forever", () => {
    // One request per second per open tab, indefinitely, is a standing load on a
    // shared server — and the standalone server used to leave the proxy stopped.
    expect(routeProxyPollInterval(undefined, 0)).toBe(1000);
    expect(routeProxyPollInterval({ running: false }, 3)).toBe(8000);
    expect(routeProxyPollInterval({ running: false }, 50)).toBe(15000);
  });

  it("starts over at 1s when the proxy has only just stopped", () => {
    // The caller counts *consecutive* stopped polls. Feeding it a cumulative
    // update count meant the first poll after the user stopped the proxy already
    // waited 8 or 15 seconds, and a state change made in another tab took that
    // long to appear even though it had just happened.
    expect(routeProxyPollInterval({ running: false }, 0)).toBe(1000);
    expect(routeProxyPollInterval({ running: false }, 1)).toBe(2000);
  });
});
