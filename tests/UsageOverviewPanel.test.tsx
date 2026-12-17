import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { detectSubscriptionLogin, exportUsageCsv, getQuotaOverview, importSubscriptionLogin, getModelPriceConfigs, getRouteProxyKey, getRouteProxyStatus, getUsageOverview, saveModelPriceConfigs } from "../src/lib/api/client";
import { createQueryClient } from "../src/lib/query/queryClient";
import { UsageOverviewPanel } from "../src/components/accounts/UsageOverviewPanel";
import { fetchRouteProxyModels } from "../src/lib/routeProxyModels";
import type { UsageOverview, UsageOverviewRow, UsageTrendSeries } from "../src/lib/api/types";

vi.mock("../src/lib/routeProxyModels", () => ({ fetchRouteProxyModels: vi.fn() }));

vi.mock("../src/lib/api/client", () => ({
  detectSubscriptionLogin: vi.fn(),
  exportUsageCsv: vi.fn(),
  getQuotaOverview: vi.fn(),
  importSubscriptionLogin: vi.fn(),
  getModelPriceConfigs: vi.fn(),
  getRouteProxyKey: vi.fn(),
  getRouteProxyStatus: vi.fn(),
  getUsageOverview: vi.fn(),
  saveModelPriceConfigs: vi.fn(),
}));

function rowFixture(overrides: Partial<UsageOverviewRow> = {}): UsageOverviewRow {
  return {
    id: "row-1",
    source: "matched",
    occurred_at: "2026-08-19T14:04:50Z",
    provider: "claude",
    model: "claude-opus-5",
    account_id: "cred-1",
    account_name: "Team Account",
    source_label: "route_proxy",
    path: "/v1/messages",
    status: "200",
    success: true,
    input_tokens: 120,
    output_tokens: 30,
    cache_write_tokens: 10,
    cache_read_tokens: 40,
    cost_micros: 4_200,
    price_source: "upstream",
    upstream_response_id: "msg_a",
    metadata_json: null,
    ...overrides,
  };
}

function groupRow(key: string, cost: number) {
  return {
    key,
    request_count: 152,
    input_tokens: 1_000_000,
    output_tokens: 2_000,
    cache_write_tokens: 0,
    cache_read_tokens: 0,
    cost_micros: cost,
  };
}

function trendBucket(label: string, tokens: number, requests: number) {
  return {
    start: `2026-08-${label.slice(3)}T00:00:00+08:00`,
    label,
    title: `2026-${label}`,
    request_count: requests,
    input_tokens: tokens,
    output_tokens: 0,
    cache_write_tokens: 0,
    cache_read_tokens: 0,
    cost_micros: tokens * 10,
  };
}

function seriesFixture(): UsageTrendSeries {
  return {
    unit: "day",
    buckets: [trendBucket("08-18", 500, 2), trendBucket("08-19", 1_000, 1)],
    by_model: [{ key: "claude-haiku-4-5", tokens: [500, 1_000] }],
    by_platform: [{ key: "claude", tokens: [500, 1_000] }],
    by_account: [{ key: "未经代理", tokens: [500, 1_000] }],
    by_source: [{ key: "匹配", tokens: [500, 1_000] }],
    undated_request_count: 0,
  };
}

function overviewFixture(overrides: Partial<UsageOverview> = {}): UsageOverview {
  return {
    totals: {
      request_count: 11_254,
      input_tokens: 5_584_802_591,
      output_tokens: 129_897_022,
      cache_write_tokens: 318_626_507,
      cache_read_tokens: 19_115_772_272,
      cost_micros: 16_248_905_925,
    },
    rows: [rowFixture()],
    groups: {
      // Deliberately a different model id from rowFixture's `claude-opus-5`:
      // the collapse test asserts this text is absent before the user clicks,
      // which only means something if the row list cannot supply it.
      by_model: [groupRow("claude-haiku-4-5", 3_357_030_000)],
      by_platform: [groupRow("claude", 3_357_030_000)],
      by_account: [groupRow("未经代理", 1_000_000)],
      by_source: [groupRow("匹配", 3_357_030_000)],
    },
    series: seriesFixture(),
    row_count: 1,
    page: 1,
    page_size: 20,
    integrity: {
      scanned_file_count: 1_186,
      truncated: false,
      unpriced_request_count: 3,
      estimated_price_request_count: 12,
      unmatchable_proxy_row_count: 5,
    },
    ...overrides,
  };
}

function renderPanel() {
  return render(
    <QueryClientProvider client={createQueryClient()}>
      <UsageOverviewPanel />
    </QueryClientProvider>,
  );
}

describe("UsageOverviewPanel", () => {
  beforeEach(() => {
    vi.mocked(getUsageOverview).mockReset();
    vi.mocked(getUsageOverview).mockResolvedValue(overviewFixture());
    vi.mocked(fetchRouteProxyModels).mockReset().mockResolvedValue([]);
    vi.mocked(getModelPriceConfigs).mockResolvedValue({});
    vi.mocked(saveModelPriceConfigs).mockReset();
    vi.mocked(saveModelPriceConfigs).mockResolvedValue(1);
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: false, bind_host: "127.0.0.1" });
  });

  it("queries and exports the selected custom time range", async () => {
    const createObjectURL = vi.fn(() => "blob:custom-usage-test");
    const revokeObjectURL = vi.fn();
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    vi.stubGlobal("URL", class extends URL {
      static createObjectURL = createObjectURL;
      static revokeObjectURL = revokeObjectURL;
    });
    vi.mocked(exportUsageCsv).mockResolvedValue({ content: "header\n", row_count: 1, truncated: false });
    try {
      renderPanel();
      await screen.findByText("1.1万");
      vi.mocked(getUsageOverview).mockClear();
      await userEvent.click(screen.getByRole("button", { name: "自定义" }));
      const sinceInput = screen.getByLabelText("自定义开始时间");
      const untilInput = screen.getByLabelText("自定义结束时间");
      fireEvent.change(sinceInput, { target: { value: "2026-11-20T12:00" } });
      expect(getUsageOverview).not.toHaveBeenCalled();
      fireEvent.change(untilInput, { target: { value: "2026-11-20T13:00" } });
      const since = new Date("2026-11-20T12:00").toISOString();
      const until = new Date("2026-11-20T13:00").toISOString();
      await waitFor(() => expect(getUsageOverview).toHaveBeenCalledWith(since, 1, 20, until));
      await userEvent.click(screen.getByRole("button", { name: "导出现用量为 CSV" }));
      await waitFor(() => expect(exportUsageCsv).toHaveBeenCalledWith(since, until));
    } finally {
      click.mockRestore();
      vi.unstubAllGlobals();
    }
  });

  it("renders one set of totals with 万/百万/亿 units and the exact figure in a tooltip", async () => {
    renderPanel();

    // 11,254 requests: over the 万 threshold, so 1.1万 with the exact count on
    // hover. The point of the test is that there is ONE set of numbers now.
    expect(await screen.findByText("1.1万")).toBeInTheDocument();
    expect(screen.getByTitle("11,254")).toBeInTheDocument();
    // 5,584,802,591 input tokens.
    expect(screen.getByText("55.85亿")).toBeInTheDocument();
    expect(screen.getByTitle("5,584,802,591")).toBeInTheDocument();
    // Cost keeps a currency format rather than a 万/亿 unit.
    expect(screen.getByText("$16,248.91")).toBeInTheDocument();
  });

  it("totals every token bucket and rates the cache against prompt tokens only", async () => {
    renderPanel();

    // 5,584,802,591 + 129,897,022 + 318,626,507 + 19,115,772,272.
    expect(await screen.findByText("251.49亿")).toBeInTheDocument();
    expect(
      screen.getByTitle("25,149,098,392（输入 + 输出 + 缓存写入 + 缓存读取）"),
    ).toBeInTheDocument();

    // 19,115,772,272 cache reads over the 25,019,201,370 prompt tokens — input plus
    // both cache buckets. Output is excluded, so generation cannot dilute the rate.
    expect(screen.getByText("76.4%")).toBeInTheDocument();
    expect(
      screen.getByTitle(
        "缓存读取 19,115,772,272 ÷ 提示 25,019,201,370（输入 + 缓存写入 + 缓存读取，不含输出）",
      ),
    ).toBeInTheDocument();
  });

  it("shows no cache hit rate for a window without prompt tokens", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        totals: {
          request_count: 0,
          input_tokens: 0,
          output_tokens: 0,
          cache_write_tokens: 0,
          cache_read_tokens: 0,
          cost_micros: 0,
        },
      }),
    );
    renderPanel();

    // A 0/0 rate must not read as "0% hit", which is a real and much worse result.
    expect(await screen.findByText("—")).toBeInTheDocument();
    expect(screen.getByTitle("窗口内没有提示 Token，无从计算命中率")).toBeInTheDocument();
  });

  it("opens the model price configuration from the settings icon", async () => {
    renderPanel();
    await screen.findByText("1.1万");
    await userEvent.click(screen.getByRole("button", { name: "配置模型价格" }));
    expect(await screen.findByRole("dialog", { name: "模型价格配置" })).toBeInTheDocument();
    expect(screen.getByText("配置各模型 Token 成本")).toBeInTheDocument();
  });

  it("keeps the grouping table collapsed until a dimension is clicked", async () => {
    renderPanel();

    await screen.findByText("1.1万");
    // The group row's model id differs from the list row's, so its absence here
    // proves the group table is genuinely not rendered rather than merely
    // duplicating text the list already shows.
    expect(screen.queryByText("claude-haiku-4-5")).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "模型" }));

    expect(await screen.findByText("claude-haiku-4-5")).toBeInTheDocument();
  });

  it("shows cache totals and read/write details in every grouping dimension", async () => {
    const overview = overviewFixture();
    for (const rows of Object.values(overview.groups)) {
      rows[0].cache_write_tokens = 12_345;
      rows[0].cache_read_tokens = 1_000_000;
    }
    vi.mocked(getUsageOverview).mockResolvedValue(overview);
    renderPanel();
    await screen.findByText("1.1万");

    for (const name of ["模型", "平台", "账号", "来源"]) {
      await userEvent.click(screen.getByRole("button", { name }));
      const heading = await screen.findByText("缓存", { exact: true });
      expect(heading.parentElement?.textContent).toContain("请求输入输出缓存费用");
      expect(screen.getByTitle("缓存读取 1,000,000；缓存写入 12,345"))
        .toHaveTextContent("1.01百万");
    }
  });

  it("shows zero cache explicitly in grouped rows", async () => {
    renderPanel();
    await screen.findByText("1.1万");
    await userEvent.click(screen.getByRole("button", { name: "模型" }));
    expect(await screen.findByTitle("缓存读取 0；缓存写入 0")).toHaveTextContent("0");
  });

  it("collapses again when the active dimension is clicked a second time", async () => {
    renderPanel();
    await screen.findByText("1.1万");

    await userEvent.click(screen.getByRole("button", { name: "模型" }));
    expect(await screen.findByText("claude-haiku-4-5")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "模型" }));

    expect(screen.queryByText("claude-haiku-4-5")).not.toBeInTheDocument();
  });

  it("switches the grouping dimension without refetching", async () => {
    renderPanel();
    await screen.findByText("1.1万");
    const callsBefore = vi.mocked(getUsageOverview).mock.calls.length;

    await userEvent.click(screen.getByRole("button", { name: "模型" }));
    await userEvent.click(screen.getByRole("button", { name: "账号" }));

    expect(await screen.findByText("未经代理")).toBeInTheDocument();
    // All four dimensions arrive in one response, so flipping the control is
    // free — a refetch here would make the segmented control feel laggy.
    expect(vi.mocked(getUsageOverview).mock.calls.length).toBe(callsBefore);
  });

  it("offers the list/chart switch only once a dimension is open", async () => {
    renderPanel();
    await screen.findByText("1.1万");

    // With nothing grouped there is nothing to draw, so the switch would toggle
    // between two empty frames.
    expect(screen.queryByRole("button", { name: "图表" })).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "模型" }));

    expect(screen.getByRole("button", { name: "图表" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "列表" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("draws the grouped numbers as a stacked trend chart and switches back", async () => {
    renderPanel();
    await screen.findByText("1.1万");
    await userEvent.click(screen.getByRole("button", { name: "模型" }));

    await userEvent.click(screen.getByRole("button", { name: "图表" }));

    // The unit is the backend's call, so the heading has to follow it rather
    // than hardcode "按天".
    expect(await screen.findByText("按天 Token 趋势")).toBeInTheDocument();
    expect(screen.getByText("输入+输出 Token，按模型堆叠")).toBeInTheDocument();
    // One hit target per bucket, carrying the value without a hover.
    expect(screen.getByLabelText("2026-08-19，1,000 Token")).toBeInTheDocument();
    expect(screen.getByLabelText("2026-08-18，500 Token")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "列表" }));

    expect(screen.queryByText("按天 Token 趋势")).not.toBeInTheDocument();
  });

  it("keeps the chart on the same window as the summary cards", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        series: {
          ...seriesFixture(),
          unit: "hour",
          undated_request_count: 4,
        },
      }),
    );

    renderPanel();
    await screen.findByText("1.1万");
    await userEvent.click(screen.getByRole("button", { name: "账号" }));
    await userEvent.click(screen.getByRole("button", { name: "图表" }));

    expect(await screen.findByText("按小时 Token 趋势")).toBeInTheDocument();
    expect(screen.getByText("输入+输出 Token，按账号堆叠")).toBeInTheDocument();
    // Undated rows count in the cards but sit in no bucket, so the chart says so
    // rather than letting its bars read as the whole story.
    expect(screen.getByText(/4 个请求没有时间戳/)).toBeInTheDocument();
  });

  it("requests a rolling window for the 7d preset", async () => {
    renderPanel();
    await screen.findByText("1.1万");

    await userEvent.click(screen.getByRole("button", { name: "7d" }));

    await waitFor(() => {
      const call = vi.mocked(getUsageOverview).mock.calls.at(-1);
      const since = call?.[0];
      expect(typeof since).toBe("string");
      const days = (Date.now() - new Date(since as string).getTime()) / 86_400_000;
      expect(days).toBeGreaterThan(6.9);
      expect(days).toBeLessThan(7.1);
    });
  });

  it("stops refetching once a rolling window has loaded", async () => {
    renderPanel();
    await screen.findByText("1.1万");

    // The chart reads `query.isFetching`, so every fetch flips a tracked field
    // and re-renders. That is only safe if the query key is stable across
    // renders: a `since` derived from `now.getTime()` mints a new key each time,
    // so the settling fetch renders into the next one — 180+ requests in two
    // seconds, each a full session-corpus scan on a blocking thread.
    await userEvent.click(screen.getByRole("button", { name: "模型" }));
    await userEvent.click(screen.getByRole("button", { name: "图表" }));
    await userEvent.click(screen.getByRole("button", { name: "7d" }));

    await waitFor(() => {
      expect(vi.mocked(getUsageOverview).mock.calls.length).toBeGreaterThan(1);
    });
    const settled = vi.mocked(getUsageOverview).mock.calls.length;
    await new Promise((resolve) => setTimeout(resolve, 300));

    // `refreshMs` is 30s, so nothing legitimate can fire inside this window.
    expect(vi.mocked(getUsageOverview).mock.calls.length).toBe(settled);
  });

  it("states how complete the totals are", async () => {
    renderPanel();

    // The semantics are "my total spend", so anything that makes the figure a
    // floor rather than an exact number has to be said out loud.
    expect(await screen.findByText(/已扫描 1,186 个会话文件/)).toBeInTheDocument();
    expect(screen.getByText(/3 个请求的模型没有价格数据/)).toBeInTheDocument();
    expect(screen.getByText(/5 条代理记录无法与会话记录匹配/)).toBeInTheDocument();
  });

  it("requests the selected period", async () => {
    renderPanel();
    await screen.findByText("1.1万");

    await userEvent.click(screen.getByRole("button", { name: "累计" }));

    await waitFor(() => expect(getUsageOverview).toHaveBeenLastCalledWith(null, 1, 20, null));
  });

  it("reports a failure instead of rendering zeros", async () => {
    // Zeros would read as "you spent nothing", which is a different and wrong
    // statement from "the figure could not be loaded".
    vi.mocked(getUsageOverview).mockRejectedValue(new Error("scan failed"));

    renderPanel();

    // The shared query client retries once before surfacing an error, so this
    // waits past that backoff rather than the default 1s.
    expect(await screen.findByRole("alert", {}, { timeout: 5_000 })).toHaveTextContent(
      /scan failed|读取用量失败/,
    );
  });

  it("loads and refreshes model prices with the gateway stopped, preserving edits", async () => {
    const user = userEvent.setup();
    vi.mocked(getRouteProxyKey).mockClear();
    vi.mocked(fetchRouteProxyModels).mockResolvedValueOnce([{ id: "unified-model" }])
      .mockResolvedValueOnce([{ id: "unified-model" }, { id: "new-model" }]);
    const { ModelPricingDialog } = await import("../src/components/accounts/ModelPricingDialog");
    render(<QueryClientProvider client={createQueryClient()}><ModelPricingDialog open onClose={vi.fn()} /></QueryClientProvider>);
    const price = await screen.findByRole("spinbutton", { name: "unified-model input_per_mtok" });
    await user.type(price, "2");
    await user.click(screen.getByRole("button", { name: "刷新模型" }));
    expect(await screen.findByRole("spinbutton", { name: "new-model input_per_mtok" })).toBeInTheDocument();
    expect(price).toHaveValue(2);
    expect(fetchRouteProxyModels).toHaveBeenCalledWith("codex");
    expect(getRouteProxyKey).not.toHaveBeenCalled();
  });

  it("preserves a saved price when the same model is entered before prices finish loading", async () => {
    const user = userEvent.setup();
    const savedPrice = { display_name: "Stored", input_per_mtok: 3, output_per_mtok: 8, cache_read_per_mtok: 0.2, cache_write_per_mtok: 0.3 };
    let resolvePrices!: (prices: Awaited<ReturnType<typeof getModelPriceConfigs>>) => void;
    vi.mocked(getModelPriceConfigs).mockImplementationOnce(() => new Promise((resolve) => { resolvePrices = resolve; }));
    const { ModelPricingDialog } = await import("../src/components/accounts/ModelPricingDialog");
    render(<QueryClientProvider client={createQueryClient()}><ModelPricingDialog open onClose={vi.fn()} /></QueryClientProvider>);

    await screen.findByText("正在读取价格配置…");
    await user.type(screen.getByRole("textbox", { name: "手动添加模型" }), "stored-model{Enter}");
    await user.click(screen.getByRole("button", { name: "添加" }));
    resolvePrices({ "stored-model": savedPrice });

    expect(await screen.findByRole("spinbutton", { name: "stored-model input_per_mtok" })).toHaveValue(3);
    await user.click(screen.getByRole("button", { name: "保存配置" }));
    await waitFor(() => expect(saveModelPriceConfigs).toHaveBeenCalledWith({ "stored-model": savedPrice }));
  });

  it("does not let a failed price read turn catalog rows into editable overrides", async () => {
    const user = userEvent.setup();
    const client = createQueryClient();
    client.setQueryDefaults(["model-price-configs"], { retry: false });
    vi.mocked(getModelPriceConfigs).mockRejectedValueOnce(new Error("price storage unavailable"));
    vi.mocked(fetchRouteProxyModels).mockResolvedValue([{ id: "stored-model" }]);
    const { ModelPricingDialog } = await import("../src/components/accounts/ModelPricingDialog");
    render(<QueryClientProvider client={client}><ModelPricingDialog open onClose={vi.fn()} /></QueryClientProvider>);

    expect(await screen.findByRole("alert")).toHaveTextContent("读取价格配置失败");
    expect(screen.queryByRole("spinbutton", { name: "stored-model input_per_mtok" })).not.toBeInTheDocument();
    vi.mocked(getModelPriceConfigs).mockResolvedValueOnce({
      "stored-model": { display_name: "Stored", input_per_mtok: 3, output_per_mtok: 8 },
    });
    await user.click(screen.getByRole("button", { name: "重试" }));
    expect(await screen.findByRole("spinbutton", { name: "stored-model input_per_mtok" })).toHaveValue(3);
  });

  it("saves one price for a qualified model and derives omitted cache prices", async () => {
    const user = userEvent.setup();
    const { ModelPricingDialog } = await import("../src/components/accounts/ModelPricingDialog");
    render(
      <QueryClientProvider client={createQueryClient()}>
        <ModelPricingDialog open onClose={vi.fn()} />
      </QueryClientProvider>,
    );

    await screen.findByText("暂无模型，可手动添加。");
    await user.type(screen.getByRole("textbox", { name: "手动添加模型" }), "Provider/custom-model");
    await user.click(screen.getByRole("button", { name: "添加" }));
    await user.type(screen.getByRole("spinbutton", { name: /custom-model input_per_mtok$/ }), "2");
    await user.type(screen.getByRole("spinbutton", { name: /custom-model output_per_mtok$/ }), "8");
    await user.click(screen.getByRole("button", { name: "保存配置" }));

    await waitFor(() => expect(saveModelPriceConfigs).toHaveBeenCalledWith({
      "custom-model": {
        display_name: "",
        input_per_mtok: 2,
        output_per_mtok: 8,
        cache_read_per_mtok: 0.2,
        cache_write_per_mtok: 2.5,
      },
    }));
    await screen.findByText("价格配置已保存");
    expect(screen.getAllByRole("spinbutton", { name: /custom-model input_per_mtok$/ })).toHaveLength(1);
  });

  it("keeps edits made while a previous price draft is saving", async () => {
    const user = userEvent.setup();
    let resolveSave!: (result: number) => void;
    vi.mocked(saveModelPriceConfigs).mockImplementationOnce(() => new Promise((resolve) => { resolveSave = resolve; }));
    vi.mocked(fetchRouteProxyModels).mockResolvedValue([{ id: "first-model" }, { id: "second-model" }]);
    const { ModelPricingDialog } = await import("../src/components/accounts/ModelPricingDialog");
    render(<QueryClientProvider client={createQueryClient()}><ModelPricingDialog open onClose={vi.fn()} /></QueryClientProvider>);

    await user.type(await screen.findByRole("spinbutton", { name: "first-model input_per_mtok" }), "2");
    await user.type(screen.getByRole("spinbutton", { name: "first-model output_per_mtok" }), "8");
    await user.click(screen.getByRole("button", { name: "保存配置" }));
    await waitFor(() => expect(saveModelPriceConfigs).toHaveBeenCalledOnce());
    await user.type(screen.getByRole("spinbutton", { name: "second-model input_per_mtok" }), "3");
    resolveSave(1);

    await screen.findByText("价格配置已保存");
    expect(screen.getByRole("spinbutton", { name: "first-model cache_read_per_mtok" })).toHaveValue(0.2);
    expect(screen.getByRole("spinbutton", { name: "second-model input_per_mtok" })).toHaveValue(3);
  });
  it("keeps only aggregates and links request inspection to the separate log", async () => {
    const onOpenLog = vi.fn();
    render(
      <QueryClientProvider client={createQueryClient()}>
        <UsageOverviewPanel onOpenLog={onOpenLog} standalone />
      </QueryClientProvider>,
    );
    await screen.findByText("1.1万");
    expect(screen.queryByText("请求列表")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /查看请求 row-1 详情/ })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /请求日志.*前往/ }));
    expect(onOpenLog).toHaveBeenCalledOnce();
  });

  it("preserves independent quota and explicit local subscription import", async () => {
    vi.mocked(getQuotaOverview).mockResolvedValue({
      official_account_count: 1,
      with_quota_count: 1,
      reminders: [],
      rows: [{ id: "cred-1", display_name: "Quota retained", provider: "claude", primary_remain: 30 }],
    });
    vi.mocked(detectSubscriptionLogin).mockResolvedValue("C:/fixture/credentials.json");
    vi.mocked(importSubscriptionLogin).mockResolvedValue([]);
    renderPanel();
    await screen.findByText("1.1万");
    await userEvent.click(screen.getByRole("button", { name: "查看账号额度概览" }));
    expect(await screen.findByText("Quota retained")).toBeInTheDocument();
    expect(getQuotaOverview).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "从本机 CLI 导入订阅" }));
    const dialog = screen.getByRole("dialog", { name: "订阅登录导入" });
    await within(dialog).findByText(/C:\/fixture\/credentials.json/);
    expect(importSubscriptionLogin).not.toHaveBeenCalled();
    await userEvent.type(within(dialog).getByRole("textbox", { name: "订阅导入批次名称" }), "retained batch");
    await userEvent.click(within(dialog).getByRole("button", { name: "显式导入" }));
    await waitFor(() => expect(importSubscriptionLogin).toHaveBeenCalledWith("claude", "retained batch", "C:/fixture/credentials.json"));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "订阅登录导入" })).not.toBeInTheDocument());
  });

  it("preserves whole-window CSV export and the truncation warning", async () => {
    const createObjectURL = vi.fn(() => "blob:usage-test");
    const revokeObjectURL = vi.fn();
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    vi.stubGlobal("URL", class extends URL {
      static createObjectURL = createObjectURL;
      static revokeObjectURL = revokeObjectURL;
    });
    vi.mocked(exportUsageCsv).mockResolvedValue({ content: "\uFEFFheader\n", row_count: 42, truncated: true });
    try {
      renderPanel();
      await screen.findByText("1.1万");
      await userEvent.click(screen.getByRole("button", { name: "累计" }));
      await waitFor(() => expect(getUsageOverview).toHaveBeenLastCalledWith(null, 1, 20, null));
      const since = vi.mocked(getUsageOverview).mock.calls.at(-1)?.[0];
      await userEvent.click(screen.getByRole("button", { name: "导出现用量为 CSV" }));
      expect(await screen.findByText("已导出 42 条；结果已截断，请缩小时间范围。")).toBeInTheDocument();
      expect(exportUsageCsv).toHaveBeenLastCalledWith(since, null);
      expect(createObjectURL).toHaveBeenCalledWith(expect.any(Blob));
      expect(revokeObjectURL).toHaveBeenCalledWith("blob:usage-test");
      expect(click).toHaveBeenCalledOnce();
    } finally {
      click.mockRestore();
      vi.unstubAllGlobals();
    }
  });

});
