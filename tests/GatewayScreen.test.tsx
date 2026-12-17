import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  getRouteProxyStatus,
  saveRouteProxyDiagnosticsExport,
  getRouteProxyKey,
  routePoolTestModel,
  startRouteProxy,
  stopRouteProxy,
  subscribeRouteProxyLiveLog,
  unsubscribeRouteProxyLiveLog,
  watchRouteProxyLiveLog,
} from "../src/lib/api/client";
import { I18nProvider } from "../src/lib/i18n";
import { createQueryClient } from "../src/lib/query/queryClient";
import { fetchRouteProxyModels } from "../src/lib/routeProxyModels";
import { isDesktop } from "../src/lib/transport";
import { CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY } from "../src/lib/codexModelTestEndpoint";
import { MODEL_TEST_MODELS_STORAGE_KEY } from "../src/lib/modelTestModels";
import { GatewayScreen } from "../src/screens/GatewayScreen";

vi.mock("../src/lib/api/client", () => ({
  getRouteProxyStatus: vi.fn(),
  saveRouteProxyDiagnosticsExport: vi.fn(),
  getRouteProxyKey: vi.fn(),
  startRouteProxy: vi.fn(),
  stopRouteProxy: vi.fn(),
  routePoolTestModel: vi.fn(),
  subscribeRouteProxyLiveLog: vi.fn(),
  unsubscribeRouteProxyLiveLog: vi.fn(),
  watchRouteProxyLiveLog: vi.fn(),
}));

vi.mock("../src/lib/transport", () => ({ isDesktop: vi.fn(() => true) }));

vi.mock("../src/lib/routeProxyModels", () => ({
  fetchRouteProxyModels: vi.fn(),
}));

const runningStatus = {
  running: true,
  route_access_enabled: true,
  bind_host: "127.0.0.1",
  port: 43111,
  base_url: "http://127.0.0.1:43111/v1",
  https_base_url: "https://127.0.0.1:43111/v1/",
};

function renderGateway(client = createQueryClient()) {
  client.setDefaultOptions({ queries: { retry: false } });
  return render(
    <QueryClientProvider client={client}>
      <I18nProvider initialLanguage="zh-CN">
        <GatewayScreen />
      </I18nProvider>
    </QueryClientProvider>,
  );
}

describe("GatewayScreen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(isDesktop).mockReturnValue(true);
    window.localStorage.removeItem(CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY);
    window.localStorage.removeItem(MODEL_TEST_MODELS_STORAGE_KEY);
    vi.mocked(getRouteProxyStatus).mockResolvedValue(runningStatus);
    vi.mocked(getRouteProxyKey).mockResolvedValue("sk-ai-switch-test");
    vi.mocked(fetchRouteProxyModels).mockResolvedValue([{ id: "gpt-5" }, { id: "gpt-5-mini" }]);
    vi.mocked(subscribeRouteProxyLiveLog).mockResolvedValue([]);
    vi.mocked(unsubscribeRouteProxyLiveLog).mockResolvedValue(undefined);
    vi.mocked(watchRouteProxyLiveLog).mockImplementation(async (platform, update) => {
      update(await subscribeRouteProxyLiveLog(platform));
      return () => unsubscribeRouteProxyLiveLog();
    });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn().mockResolvedValue(undefined) },
    });
  });

  it("releases a subscription that finishes opening after unmount", async () => {
    let finish!: (release: () => Promise<void>) => void;
    const release = vi.fn().mockResolvedValue(undefined);
    vi.mocked(watchRouteProxyLiveLog).mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    const view = renderGateway();
    await waitFor(() => expect(watchRouteProxyLiveLog).toHaveBeenCalledTimes(1));
    view.unmount();
    finish(release);
    await waitFor(() => expect(release).toHaveBeenCalledTimes(1));
  });

  it("shows gateway status, endpoints, model list and live log section", async () => {
    renderGateway();
    expect(await screen.findByText("http://127.0.0.1:43111/v1")).toBeInTheDocument();
    expect(screen.getByText("https://127.0.0.1:43111/v1/")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "停止 AI 服务" })).toBeInTheDocument();
    expect(await screen.findByText("gpt-5")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "实时日志" })).toBeInTheDocument();
    expect(screen.getByText("暂无请求记录。")).toBeInTheDocument();
  });

  it("copies the HTTP endpoint", async () => {
    renderGateway();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    await userEvent.click(await screen.findByRole("button", { name: "复制 Base URL" }));
    expect(writeText).toHaveBeenCalledWith("http://127.0.0.1:43111/v1");
    expect(screen.getByRole("button", { name: "复制 Base URL" })).toBeInTheDocument();
  });

  it("starts and stops the gateway through the API", async () => {
    vi.mocked(getRouteProxyStatus)
      .mockResolvedValueOnce(runningStatus)
      .mockResolvedValue({ ...runningStatus, running: false });
    vi.mocked(stopRouteProxy).mockResolvedValue({ ...runningStatus, running: false });
    vi.mocked(startRouteProxy).mockResolvedValue(runningStatus);
    renderGateway();
    await userEvent.click(await screen.findByRole("button", { name: "停止 AI 服务" }));
    await waitFor(() => expect(stopRouteProxy).toHaveBeenCalledTimes(1));
    expect(await screen.findByRole("button", { name: "启动 AI 服务" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "启动 AI 服务" }));
    await waitFor(() => expect(startRouteProxy).toHaveBeenCalledTimes(1));
  });

  it("enables route access on a running Web listener and refreshes related service state", async () => {
    vi.mocked(isDesktop).mockReturnValue(false);
    vi.mocked(getRouteProxyStatus).mockResolvedValueOnce({ ...runningStatus, shared_listener: true, route_access_enabled: false });
    vi.mocked(startRouteProxy).mockResolvedValue(runningStatus);
    const client = createQueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    renderGateway(client);
    await screen.findByText("http://127.0.0.1:43111/v1");
    expect(screen.queryByRole("button", { name: "导出排错数据" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "模型测试" })).toBeDisabled();
    expect(getRouteProxyKey).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "启用算力池路由接入" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "模型测试" })).toBeEnabled());
    for (const key of ["web-server-status", "tailscale-funnel-status", "route-proxy-https-status", "route-proxy-status"]) {
      expect(invalidate).toHaveBeenCalledWith({ queryKey: [key] });
    }
  });

  it("keeps the shared listener available when Web routing is disabled", async () => {
    const shared = { ...runningStatus, shared_listener: true };
    const disabled = { ...shared, route_access_enabled: false };
    vi.mocked(getRouteProxyStatus).mockResolvedValueOnce(shared).mockResolvedValue(disabled);
    vi.mocked(stopRouteProxy).mockResolvedValue(disabled);
    renderGateway();
    await userEvent.click(await screen.findByRole("button", { name: "关闭算力池路由接入" }));
    expect(await screen.findByRole("button", { name: "启用算力池路由接入" })).toBeEnabled();
    expect(screen.getByText(/运行中.*算力池路由未启用/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "模型测试" })).toBeDisabled();
  });

  it("keeps the pool model separate from account drafts and shares the last test protocol", async () => {
    window.localStorage.setItem(MODEL_TEST_MODELS_STORAGE_KEY, JSON.stringify({
      "cred-api-1": { model: "account-model", platform: "codex" },
      "pool:codex": { model: "pooled", platform: "codex" },
    }));
    window.localStorage.setItem(CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY, "/chat/completions");
    renderGateway();
    const model = screen.getByLabelText("网关测试模型");
    expect(model).toHaveValue("pooled");
    expect(screen.getByLabelText("测试接口 /chat/completions")).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByLabelText("测试接口 /responses"));
    await userEvent.type(model, "-new");
    expect(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY)).not.toContain("pooled-new");
    await userEvent.click(screen.getByRole("button", { name: "模型测试" }));
    await waitFor(() => expect(routePoolTestModel).toHaveBeenCalledWith({
      platform: "codex", model: "pooled-new", interface_format: "openai-responses", test_tool_call: false,
    }));
    expect(window.localStorage.getItem(CODEX_MODEL_TEST_ENDPOINT_STORAGE_KEY)).toBe("/responses");
    expect(JSON.parse(window.localStorage.getItem(MODEL_TEST_MODELS_STORAGE_KEY)!)).toMatchObject({
      "cred-api-1": { model: "account-model" }, "pool:codex": { model: "pooled-new" },
    });
  });

  it("copies a gateway probe only on demand with the selected model and shell", async () => {
    renderGateway();
    await userEvent.type(await screen.findByLabelText("网关测试模型"), "test-model");
    await userEvent.click(screen.getByText(/复制连通性测试命令/));
    expect(navigator.clipboard.writeText).not.toHaveBeenCalled();
    await userEvent.click(screen.getByLabelText("复制 curl 执行语句"));
    const copied = () => vi.mocked(navigator.clipboard.writeText).mock.lastCall?.[0] ?? "";
    expect(copied()).toContain("curl 'http://127.0.0.1:43111/v1/responses'");
    expect(copied()).toContain('"model":"test-model"');
    expect(copied()).toContain("x-ai-switch-platform: codex");
    expect(copied()).toContain("Authorization: Bearer sk-ai-switch-test");
    await userEvent.click(screen.getByLabelText("测试接口 /chat/completions"));
    await userEvent.click(screen.getByLabelText("复制 CMD curl 执行语句"));
    expect(copied()).toContain('--data-raw "{""model""');
    expect(copied()).toContain("/v1/chat/completions");
    await userEvent.click(screen.getByLabelText("复制 PowerShell curl 执行语句"));
    expect(copied()).toContain("$body | curl.exe");
    expect(copied()).toContain("--data-binary '@-'");
    expect(copied()).toContain("$OutputEncoding = [System.Text.UTF8Encoding]::new($false);");
    expect(routePoolTestModel).not.toHaveBeenCalled();
  });

  it("shows the actual upstream aliases and reasoning levels from the management catalog", async () => {
    vi.mocked(fetchRouteProxyModels).mockResolvedValue([{ id: "alias", upstream_models: ["up-a", "up-b"],
      supported_reasoning_levels: [{ effort: "low" }, { effort: "high" }], default_reasoning_level: "high" }]);
    renderGateway();
    await screen.findByText("alias");
    expect(screen.getByText("映射的上游模型：up-a、up-b")).toBeInTheDocument();
    expect(screen.getByText("推理等级：low、high · 默认 high")).toBeInTheDocument();
  });

  it("exports diagnostics through the desktop dialog and distinguishes cancellation from success", async () => {
    vi.mocked(saveRouteProxyDiagnosticsExport)
      .mockResolvedValueOnce({ cancelled: true, entries: 0, byte_size: 0 })
      .mockResolvedValueOnce({ cancelled: false, entries: 1000, byte_size: 1_572_864, file_name: "logs.jsonl.br" });
    renderGateway();
    const button = screen.getByRole("button", { name: "导出排错数据" });
    await userEvent.click(button);
    expect(await screen.findByText("已取消导出。")).toBeInTheDocument();
    await userEvent.click(button);
    expect(await screen.findByText("已导出 1000 条日志（1.5 MB）：logs.jsonl.br")).toBeInTheDocument();
    expect(saveRouteProxyDiagnosticsExport).toHaveBeenCalledWith();
  });

  it.each([0, 3, null])("shows recorded stream reasoning (%s), stage truncation and notes without guessing from previews", async (deltas) => {
    vi.mocked(subscribeRouteProxyLiveLog).mockResolvedValue([{
      id: "item", platform: "codex", credential_id: "a1", credential_name: "account", attempt: 1,
      path: "/v1/responses", success: true, created_at: "2026-12-04T00:00:00Z", duration_ms: 5,
      upstream_reasoning_deltas: deltas, upstream_response: "thinking", final_response: "final", upstream_headers: "headers",
      client_request: "client", upstream_request: "upstream", notes: ["retry notice"], truncated: true,
      truncated_stages: ["upstream_request", "final_response"],
    }]);
    renderGateway();
    await userEvent.click(await screen.findByRole("button", { name: "查看日志详情 /v1/responses" }));
    const detail = screen.getByRole("dialog");
    for (const value of ["retry notice", "client", "upstream", "thinking", "final", "headers", "发往上游、最终返回"]) {
      expect(within(detail).getByText(value)).toBeInTheDocument();
    }
    if (deltas === null) expect(within(detail).queryByText(/思考/)).not.toBeInTheDocument();
    else expect(within(detail).getByText(deltas ? "上游返回了 3 个思考增量" : /没有任何思考内容/)).toBeInTheDocument();
  });

  it("runs a model test with the chosen model and tool-call flag", async () => {
    vi.mocked(routePoolTestModel).mockResolvedValue({
      platform: "codex",
      selected_account_id: "a1",
      selected_account_name: "acct-1",
      interface_format: "openai",
      request_path: "/v1/chat/completions",
      request_body_json: '{"input":"probe"}',
      response_body: '{"text":"ok"}',
      response_text: "ai-switch-ok",
      via_route_proxy: true,
      route_proxy_entry_url: "http://127.0.0.1:43111/v1/responses",
      route_proxy_trace_id: "trace-1234",
      success: true,
      duration_ms: 12,
      stats: {
        member_count: 1,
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
      },
    });
    renderGateway();
    await userEvent.type(await screen.findByLabelText("网关测试模型"), "gpt-5");
    await userEvent.click(screen.getByLabelText("测试工具调用能力"));
    await userEvent.click(screen.getByRole("button", { name: "模型测试" }));
    await waitFor(() =>
      expect(routePoolTestModel).toHaveBeenCalledWith({
        platform: "codex",
        model: "gpt-5",
        interface_format: "openai-responses",
        test_tool_call: true,
      }),
    );
    expect(await screen.findByText("acct-1 · openai")).toBeInTheDocument();
    expect(screen.getByText("ai-switch-ok")).toBeInTheDocument();
    const chain = screen.getByLabelText("算力池请求链路");
    expect(chain).toHaveTextContent("acct-1 · a1");
    expect(chain).toHaveTextContent("trace-1234");
    expect(chain).toHaveTextContent("http://127.0.0.1:43111/v1/responses");
    await userEvent.click(screen.getByText("请求和响应详情"));
    expect(screen.getByText('{"input":"probe"}')).toBeInTheDocument();
    expect(screen.getByText('{"text":"ok"}')).toBeInTheDocument();
  });

  it("lists models without enabling the connectivity test while the gateway is stopped", async () => {
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running: false, bind_host: "127.0.0.1" });
    renderGateway();
    expect(await screen.findByText("gpt-5")).toBeInTheDocument();
    expect(fetchRouteProxyModels).toHaveBeenCalledWith("codex");
    expect(getRouteProxyKey).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "模型测试" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "启动 AI 服务" })).toBeInTheDocument();
  });

  it("shows live log entries returned by the host", async () => {
    vi.mocked(subscribeRouteProxyLiveLog).mockResolvedValue([
      {
        id: "log-1",
        platform: "codex",
        credential_id: "a1",
        credential_name: "acct-1",
        attempt: 1,
        path: "/v1/chat/completions",
        requested_model: "gpt-5-live",
        success: true,
        truncated: false,
        created_at: "2026-11-27T00:00:00Z",
        duration_ms: 42,
      },
    ]);
    renderGateway();
    expect(await screen.findByText("gpt-5-live")).toBeInTheDocument();
    expect(screen.getByText("42 ms")).toBeInTheDocument();
  });

  it("keeps the key masked and copies it only through the explicit copy action", async () => {
    renderGateway();
    const key = await screen.findByLabelText("API Key");
    await waitFor(() => expect(key).toHaveValue("sk-ai-switch-test"));
    expect(key).toHaveAttribute("type", "password");
    await userEvent.click(screen.getByRole("button", { name: "复制 API Key" }));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith("sk-ai-switch-test");
    expect(key).toHaveAttribute("type", "password");
  });

  it("keeps start disabled while status is loading or failed and allows retry", async () => {
    let reject!: (reason: Error) => void;
    vi.mocked(getRouteProxyStatus).mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }));
    renderGateway();
    expect(screen.getByRole("button", { name: "启动 AI 服务" })).toBeDisabled();
    reject(new Error("private host diagnostic"));
    expect(await screen.findByRole("alert")).toHaveTextContent("读取网关状态失败");
    expect(screen.getByRole("button", { name: "启动 AI 服务" })).toBeDisabled();
    expect(screen.queryByText("private host diagnostic")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "刷新网关状态" }));
    expect(await screen.findByRole("button", { name: "停止 AI 服务" })).toBeEnabled();
  });

  it("reports a failed gateway action without leaking the host exception", async () => {
    vi.mocked(stopRouteProxy).mockRejectedValueOnce(new Error("private host diagnostic"));
    renderGateway();
    await userEvent.click(await screen.findByRole("button", { name: "停止 AI 服务" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("网关操作失败");
    expect(screen.queryByText("private host diagnostic")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "停止 AI 服务" })).toBeEnabled();
  });

  it("reports model-test and live-log failures without losing the controls", async () => {
    vi.mocked(routePoolTestModel).mockRejectedValueOnce(new Error("model test failed"));
    vi.mocked(watchRouteProxyLiveLog).mockRejectedValueOnce(new Error("private subscription diagnostic"));
    renderGateway();
    expect(await screen.findByText("读取实时日志失败，请重试。")).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: "模型测试" }));
    expect(await screen.findByText("model test failed")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "刷新实时日志" }));
    await waitFor(() => expect(screen.queryByText("读取实时日志失败，请重试。")).not.toBeInTheDocument());
    expect(watchRouteProxyLiveLog).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("private subscription diagnostic")).not.toBeInTheDocument();
  });

  it("supports keyboard log details with missing fields and a long payload", async () => {
    const payload = "long-payload-".repeat(2000);
    vi.mocked(subscribeRouteProxyLiveLog).mockResolvedValueOnce([{
      id: "detail", platform: "codex", credential_id: "a1", credential_name: "account",
      attempt: 1, path: "/v1/responses", success: false, truncated: true,
      created_at: "2026-12-04T00:00:00Z", duration_ms: 25, client_request: payload,
    }]);
    renderGateway();
    const opener = await screen.findByRole("button", { name: "查看日志详情 /v1/responses" });
    await userEvent.click(opener);
    const dialog = screen.getByRole("dialog", { name: "实时日志详情" });
    expect(within(dialog).getByText(payload)).toHaveClass("break-all", "whitespace-pre-wrap");
    expect(within(dialog).getAllByText("—").length).toBeGreaterThan(0);
    const close = within(dialog).getByRole("button", { name: "关闭日志详情" });
    expect(close).toHaveFocus();
    await userEvent.tab();
    expect(close).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(opener).toHaveFocus();
    await userEvent.click(opener);
    await userEvent.click(screen.getByRole("button", { name: "关闭日志详情" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

});
