import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { exportUsageCsv, getQuotaOverview, getModelPriceConfigs, getRouteProxyKey, getRouteProxyStatus, getUsageOverview, refreshRouteCredentialsQuota, saveModelPriceConfigs } from "../src/lib/api/client";
import { createQueryClient } from "../src/lib/query/queryClient";
import { RequestLogPanel } from "../src/components/accounts/RequestLogPanel";
import type { UsageOverview, UsageOverviewRow, UsageTrendSeries } from "../src/lib/api/types";

vi.mock("../src/lib/api/client", () => ({
  getModelPriceConfigs: vi.fn(),
  getRouteProxyKey: vi.fn(),
  getRouteProxyStatus: vi.fn(),
  exportUsageCsv: vi.fn(),
  getQuotaOverview: vi.fn(),
  refreshRouteCredentialsQuota: vi.fn(),
  getUsageOverview: vi.fn(),
  saveModelPriceConfigs: vi.fn(),
}));

function rowFixture(overrides: Partial<UsageOverviewRow> = {}): UsageOverviewRow {
  return {
    id: "row-1",
    source: "matched",
    occurred_at: "2026-08-19T14:04:50Z",
    provider: "gemini",
    model: "gemini-4-carbon",
    account_id: "cred-1",
    account_name: "Team Account",
    source_label: "route_proxy",
    path: "/v1/chat/completions",
    status: "200",
    success: true,
    input_tokens: 3700,
    output_tokens: 1900,
    cache_write_tokens: 10,
    cache_read_tokens: 40,
    cost_micros: 88_000,
    price_source: "upstream",
    upstream_response_id: "msg_a",
    metadata_json: null,
    ...overrides,
  };
}

function seriesFixture(): UsageTrendSeries {
  return {
    unit: "day",
    buckets: [],
    by_model: [],
    by_platform: [],
    by_account: [],
    by_source: [],
    undated_request_count: 0,
  };
}

function overviewFixture(overrides: Partial<UsageOverview> = {}): UsageOverview {
  return {
    totals: {
      request_count: 1,
      input_tokens: 3700,
      output_tokens: 1900,
      cache_write_tokens: 0,
      cache_read_tokens: 0,
      cost_micros: 88_000,
    },
    speed: {
      ttft_sample_count: 0,
      ttft_p50_ms: null,
      ttft_p95_ms: null,
      tps_sample_count: 0,
      tps_p50_milli: null,
      tps_p95_milli: null,
    },
    rows: [rowFixture()],
    groups: { by_model: [], by_platform: [], by_account: [], by_source: [] },
    account_options: [
      { key: "cred-1", label: "Team Account", request_count: 1 },
      { key: "cred-2", label: "Second Account", request_count: 1 },
    ],
    series: seriesFixture(),
    row_count: 1,
    page: 1,
    page_size: 20,
    integrity: {
      scanned_file_count: 10,
      truncated: false,
      unpriced_request_count: 0,
      estimated_price_request_count: 0,
      unmatchable_proxy_row_count: 0,
    },
    ...overrides,
  };
}

function renderPanel() {
  return render(
    <QueryClientProvider client={createQueryClient()}>
      <RequestLogPanel />
    </QueryClientProvider>,
  );
}

describe("RequestLogPanel", () => {
  beforeEach(() => {
    vi.mocked(getUsageOverview).mockReset();
    vi.mocked(getUsageOverview).mockResolvedValue(overviewFixture());
    vi.mocked(getQuotaOverview).mockReset();
    vi.mocked(getQuotaOverview).mockResolvedValue({
      rows: [],
      reminders: [],
      official_account_count: 0,
      with_quota_count: 0,
    });
    vi.mocked(refreshRouteCredentialsQuota).mockReset();
    vi.mocked(refreshRouteCredentialsQuota).mockResolvedValue([]);
    vi.mocked(exportUsageCsv).mockReset();
    vi.mocked(exportUsageCsv).mockResolvedValue({ content: "", row_count: 0, truncated: false });
    vi.mocked(getModelPriceConfigs).mockResolvedValue({});
    vi.mocked(saveModelPriceConfigs).mockReset();
    vi.mocked(saveModelPriceConfigs).mockResolvedValue(1);
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: false, bind_host: "127.0.0.1" });
  });

  it("queries a validated custom time range and sends its exclusive end to the backend", async () => {
    renderPanel();
    await screen.findByTestId("request-log-row");
    vi.mocked(getUsageOverview).mockClear();

    await userEvent.click(screen.getByRole("button", { name: "自定义" }));
    const sinceInput = screen.getByLabelText("日志开始时间");
    const untilInput = screen.getByLabelText("日志结束时间");
    fireEvent.change(sinceInput, { target: { value: "2026-11-20T12:00" } });
    expect(getUsageOverview).not.toHaveBeenCalled();
    fireEvent.change(untilInput, { target: { value: "2026-11-20T13:00" } });

    await waitFor(() => expect(getUsageOverview).toHaveBeenCalledWith(
      new Date("2026-11-20T12:00").toISOString(),
      1,
      20,
      new Date("2026-11-20T13:00").toISOString(),
      false,
      null,
      null,
    ));

    vi.mocked(getUsageOverview).mockClear();
    fireEvent.change(untilInput, { target: { value: "2026-11-20T11:00" } });
    expect(screen.getByRole("status")).toHaveTextContent("有效的开始与结束时间");
    expect(getUsageOverview).not.toHaveBeenCalled();
  });

  it("lays out one request like a trace row with duration, first-token time and output speed", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({
            duration_ms: 49_000,
            ttft_ms: 19_000,
            output_tokens: 1000,
          }),
        ],
      }),
    );
    renderPanel();

    const row = await screen.findByTestId("request-log-row");
    expect(within(row).getByText("gemini · route_proxy")).toBeInTheDocument();
    // "API" badge plus the model id are the left half of the row.
    expect(within(row).getByText("API")).toBeInTheDocument();
    expect(within(row).getByText("gemini-4-carbon")).toBeInTheDocument();
    expect(within(row).getByText("49 秒")).toBeInTheDocument();
    // The first-token time is the missing piece the reference design calls out.
    expect(within(row).getByText("首字 19 秒")).toBeInTheDocument();
    expect(within(row).getByText("≥33 token/秒")).toBeInTheDocument();
    expect(within(row).getByText("200")).toBeInTheDocument();
  });

  it("keeps the table header on the same grid tracks as the request rows", async () => {
    renderPanel();
    const row = await screen.findByTestId("request-log-row");
    const rowGrid = row.querySelector('[class*="lg:grid-cols-"]') as HTMLElement;
    const header = screen.getByTestId("request-log-header");
    const grid = /lg:grid-cols-\[([^\]]+)\]/;
    expect(header.className.match(grid)?.[1]).toBe(rowGrid.className.match(grid)?.[1]);
    // A fixed detail column keeps both grids from fighting over the `auto`
    // width when the row has a button and the header cell is empty.
    expect(header.className).toContain("66px_56px]");
  });

  it("keeps detail actions reachable in a narrow desktop container without scrolling the pager", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(overviewFixture({ row_count: 42 }));
    renderPanel();
    await screen.findByTestId("request-log-row");
    const header = screen.getByTestId("request-log-header");
    const row = screen.getByTestId("request-log-row");
    expect(screen.queryByRole("region", { name: "请求日志表格" })).not.toBeInTheDocument();
    expect(header.parentElement).toBe(row.parentElement?.parentElement);
    const detail = screen.getByRole("button", { name: "查看请求 row-1 详情" });
    expect(screen.getByRole("button", { name: "下一页" })).toBeEnabled();
    await userEvent.click(detail);
    expect(screen.getByLabelText("请求 row-1 详情")).toBeInTheDocument();
  });

  it("omits speed when there is no first-token sample", async () => {
    renderPanel();
    const row = await screen.findByTestId("request-log-row");
    // Duration, first-token time and speed all degrade to a dash, not a fake zero.
    expect(within(row).getAllByText("—").length).toBeGreaterThanOrEqual(2);
    expect(within(row).queryByText(/token\/秒/)).not.toBeInTheDocument();
  });

  it("shows the client-to-upstream protocol conversion, not a source tag", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({
            id: "a",
            path: "/v1/responses",
            metadata_json: JSON.stringify({
              upstream_path: "/v1beta/models/gemini-4-carbon:generateContent",
            }),
          }),
          rowFixture({ id: "b", source: "session_only", path: null, account_name: null }),
        ],
        row_count: 2,
      }),
    );
    renderPanel();
    expect(await screen.findByText("Responses → Gemini")).toBeInTheDocument();
    expect(screen.getByText("CLI → Gemini")).toBeInTheDocument();
    // "匹配" is a data-provenance tag, not something a reader asked for.
    expect(screen.queryByText("匹配")).not.toBeInTheDocument();
    expect(screen.queryByText("仅会话")).not.toBeInTheDocument();
  });

  it("labels each row as AI Switch or direct, and hides direct rows until asked", async () => {
    vi.mocked(getUsageOverview).mockImplementation(async (_since, _page, _size, _until, include) => {
      if (include) {
        return overviewFixture({
          rows: [
            rowFixture({ id: "gateway" }),
            rowFixture({
              id: "direct",
              source: "session_only",
              path: null,
              account_name: null,
              status: null,
              metadata_json: null,
            }),
          ],
          row_count: 2,
        });
      }
      return overviewFixture();
    });
    renderPanel();

    // The first request asks the backend to leave direct calls out entirely.
    expect(await screen.findByText("AI Switch")).toBeInTheDocument();
    expect(screen.queryByText("直连")).not.toBeInTheDocument();
    expect(getUsageOverview).toHaveBeenLastCalledWith(expect.any(String), 1, 20, null, false, null, null);

    const toggle = screen.getByRole("checkbox", { name: "显示直连会话请求" });
    expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);

    expect(toggle).toBeChecked();
    expect(await screen.findByText("直连")).toBeInTheDocument();
    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(expect.any(String), 1, 20, null, true, null, null),
    );
  });

  it("filters by agent from a default-all dropdown in the toolbar", async () => {
    renderPanel();
    const select = screen.getByRole("combobox", { name: "智能体筛选" });
    expect(select).toHaveValue("");
    for (const label of [
      "全部",
      "Codex CLI",
      "Claude Code",
      "Gemini CLI",
      "DeepSeek Harness",
      "WorkBuddy",
    ]) {
      expect(within(select).getByRole("option", { name: label })).toBeInTheDocument();
    }

    await userEvent.selectOptions(select, within(select).getByRole("option", { name: "Cursor IDE" }));

    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(
        expect.any(String),
        1,
        20,
        null,
        false,
        "cursor",
        null,
      ),
    );

    expect(select).toHaveValue("cursor");
  });

  it("filters by account from a default-all dropdown and keeps the other accounts listed", async () => {
    renderPanel();
    const select = screen.getByRole("combobox", { name: "账号筛选" });
    expect(select).toHaveValue("");
    await waitFor(() =>
      expect(
        within(select).getByRole("option", { name: "Team Account · 1" }),
      ).toBeInTheDocument(),
    );
    expect(within(select).getByRole("option", { name: "全部" })).toBeInTheDocument();
    expect(
      within(select).getByRole("option", { name: "Second Account · 1" }),
    ).toBeInTheDocument();

    await userEvent.selectOptions(select, "cred-2");

    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(
        expect.any(String),
        1,
        20,
        null,
        false,
        null,
        "cred-2",
      ),
    );
    expect(select).toHaveValue("cred-2");
    // Options come from the pre-filter window, so selecting one account does
    // not erase the others from the dropdown.
    expect(
      within(select).getByRole("option", { name: "Team Account · 1" }),
    ).toBeInTheDocument();
  });

  it("resets paging when the account filter changes", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({ row_count: 42, page: 1, page_size: 20 }),
    );
    renderPanel();
    expect(await screen.findByText("1/3")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "下一页" }));
    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(
        expect.any(String),
        2,
        20,
        null,
        false,
        null,
        null,
      ),
    );

    await userEvent.selectOptions(screen.getByRole("combobox", { name: "账号筛选" }), "cred-1");

    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(
        expect.any(String),
        1,
        20,
        null,
        false,
        null,
        "cred-1",
      ),
    );
    expect(screen.getByText("1/3")).toBeInTheDocument();
  });

  it("resets paging and the open detail when the agent filter changes", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({ row_count: 42, page: 1, page_size: 20 }),
    );
    renderPanel();
    expect(await screen.findByText("1/3")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "下一页" }));
    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(expect.any(String), 2, 20, null, false, null, null),
    );
    await userEvent.click(await screen.findByRole("button", { name: "查看请求 row-1 详情" }));
    expect(await screen.findByLabelText("请求 row-1 详情")).toBeInTheDocument();

    await userEvent.selectOptions(screen.getByRole("combobox", { name: "智能体筛选" }), "workbuddy");

    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(
        expect.any(String),
        1,
        20,
        null,
        false,
        "workbuddy",
        null,
      ),
    );
    expect(screen.getByText("1/3")).toBeInTheDocument();
    expect(screen.queryByLabelText("请求 row-1 详情")).not.toBeInTheDocument();
  });

  it("shows the cache hit rate beside the token counts", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({
            input_tokens: 3_700,
            cache_read_tokens: 2_500,
            cache_write_tokens: 0,
          }),
        ],
      }),
    );
    renderPanel();
    // 2500 ÷ (3700 + 0 + 2500) = 40.3%.
    expect(await screen.findByText("缓存 40%")).toBeInTheDocument();
  });

  it("shows the HTTP status on proxied rows and words on transcript rows", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({ id: "ok", status: "200", success: true }),
          rowFixture({ id: "bad", status: "401", success: false }),
          rowFixture({ id: "local", source: "session_only", status: null, success: true }),
        ],
        row_count: 3,
      }),
    );
    renderPanel();
    expect(await screen.findByText("200")).toBeInTheDocument();
    expect(screen.getByText("401")).toBeInTheDocument();
    expect(screen.getByText("成功")).toBeInTheDocument();
  });

  it("pages through the log", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({ row_count: 42, page: 1, page_size: 20 }),
    );
    renderPanel();
    expect(await screen.findByText("1/3")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "下一页" }));

    await waitFor(() =>
      expect(getUsageOverview).toHaveBeenLastCalledWith(expect.any(String), 2, 20, null, false, null, null),
    );
  });

  it("expands one request into a detail panel with first-token fields and collapses it", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({
            duration_ms: 49_000,
            ttft_ms: 19_000,
            output_tokens: 1000,
            metadata_json: JSON.stringify({
              path: "/v1/chat/completions",
              upstream_path: "/v1beta/models/gemini-4-carbon:generateContent",
              target_url: "https://ps.air-outer.com/v1beta",
              status: 200,
              success: true,
              duration_ms: 49_000,
              ttft_ms: 19_000,
              trace_id: "trace-1",
              requested_model: "gpt-6.1-sol",
              upstream_model: "gemini-4-carbon",
              response_body: '{"id":"msg_a"}',
            }),
          }),
        ],
      }),
    );
    renderPanel();
    const toggle = await screen.findByRole("button", { name: "查看请求 row-1 详情" });
    expect(screen.queryByLabelText("请求 row-1 详情")).not.toBeInTheDocument();

    await userEvent.click(toggle);

    const detail = await screen.findByLabelText("请求 row-1 详情");
    expect(within(detail).getByText("请求详情")).toBeInTheDocument();
    expect(within(detail).getByText("Team Account")).toBeInTheDocument();
    expect(within(detail).getByText("3,700")).toBeInTheDocument();
    expect(within(detail).getByText("$0.0880（上游价格）")).toBeInTheDocument();
    expect(within(detail).getByText("49000 ms")).toBeInTheDocument();
    expect(within(detail).getByText("19000 ms")).toBeInTheDocument();
    expect(within(detail).getByText("33.3 tok/s")).toBeInTheDocument();
    expect(within(detail).getByText("gpt-6.1-sol → gemini-4-carbon")).toBeInTheDocument();
    expect(within(detail).getByText("Chat → Gemini")).toBeInTheDocument();
    expect(
      within(detail).getByText("/v1beta/models/gemini-4-carbon:generateContent"),
    ).toBeInTheDocument();
    // 40 cache reads ÷ (3700 input + 10 write + 40 read) ≈ 1.1%.
    expect(within(detail).getByText("1.1%")).toBeInTheDocument();
    expect(within(detail).getByText(/"trace_id": "trace-1"/)).toBeInTheDocument();
    expect(within(detail).getByText(/"id": "msg_a"/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "隐藏请求 row-1 详情" }));
    expect(screen.queryByLabelText("请求 row-1 详情")).not.toBeInTheDocument();
  });

  it("shows the raw metadata when it cannot be parsed", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({ rows: [rowFixture({ metadata_json: "{bad json" })] }),
    );
    renderPanel();
    await userEvent.click(await screen.findByRole("button", { name: "查看请求 row-1 详情" }));
    const detail = await screen.findByLabelText("请求 row-1 详情");
    expect(
      within(detail).getByText("metadata_json 无法解析，显示原始内容。"),
    ).toBeInTheDocument();
    expect(within(detail).getByText("{bad json")).toBeInTheDocument();
  });

  it("says why a transcript-only request has no proxy metadata", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [
          rowFixture({
            source: "session_only",
            account_id: null,
            account_name: null,
            source_label: null,
            path: null,
            status: null,
            metadata_json: null,
          }),
        ],
      }),
    );
    renderPanel();
    await userEvent.click(await screen.findByRole("button", { name: "查看请求 row-1 详情" }));
    const detail = await screen.findByLabelText("请求 row-1 详情");
    expect(within(detail).getByText(/没有经过本代理/)).toBeInTheDocument();
    expect(within(detail).getByText("成功")).toBeInTheDocument();
  });

  it("keeps only one detail panel open at a time", async () => {
    vi.mocked(getUsageOverview).mockResolvedValue(
      overviewFixture({
        rows: [rowFixture({ id: "a" }), rowFixture({ id: "b" })],
        row_count: 2,
      }),
    );
    renderPanel();
    await userEvent.click(await screen.findByRole("button", { name: "查看请求 a 详情" }));
    await userEvent.click(screen.getByRole("button", { name: "查看请求 b 详情" }));
    expect(await screen.findByLabelText("请求 b 详情")).toBeInTheDocument();
    expect(screen.queryByLabelText("请求 a 详情")).not.toBeInTheDocument();
  });

  it("reports a failure instead of rendering an empty log", async () => {
    vi.mocked(getUsageOverview).mockRejectedValue(new Error("scan failed"));
    renderPanel();
    expect(await screen.findByRole("alert", {}, { timeout: 5_000 })).toHaveTextContent(
      /scan failed|读取用量失败/,
    );
  });
});
