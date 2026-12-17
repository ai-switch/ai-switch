import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  createMobilePairing,
  disableRouteProxyHttps,
  disableTailscaleFunnel,
  deleteRouteProxyHttpsCertificates,
  enableRouteProxyHttps,
  enableTailscaleFunnel,
  getRouteProxyHttpsStatus,
  getRouteProxyStatus,
  getCodexLoginState,
  getSettings,
  getPrivacyMaskInsights,
  getTailscaleFunnelStatus,
  getWebServerStatus,
  getWebServiceConfig,
  getUsageHistoryStorage,
  openRouteProxyHttpsCertificateDirectory,
  regenerateRouteProxyHttpsCertificates,
  reimportRouteProxyRootCa,
  saveSettings,
  saveWebServiceConfig,
  startTailscaleLogin,
  startTailscaleWithAuthKey,
  cancelTailscaleFunnelOperation,
  startWebServer,
  stopWebServer,
  uninstallRouteProxyRootCa,
} from "../src/lib/api/client";
import { I18nProvider } from "../src/lib/i18n";
import { createQueryClient } from "../src/lib/query/queryClient";
import { HostSettingsScreen as SettingsScreen } from "./helpers/HostSettingsScreen";
import { SaasSettingsExtension } from "../src/saas/SaasSettingsExtension";
import { adminCall } from "../src/saas/api";
import { createDefaultModalityVisibility } from "../src/lib/accountModalities";
import { settingsFixture } from "../src/test/fixtures";

vi.mock("../src/lib/api/client", () => ({
  createMobilePairing: vi.fn(),
  getSettings: vi.fn(),
  getRoutePool: vi.fn(async () => ({ baseline_models: [], default_baseline_models: [] })),
  setRoutePoolBaselineModels: vi.fn(),
  getCodexLoginState: vi.fn(),
  saveSettings: vi.fn(),
  getWebServiceConfig: vi.fn(),
  saveWebServiceConfig: vi.fn(),
  getWebServerStatus: vi.fn(),
  startWebServer: vi.fn(),
  stopWebServer: vi.fn(),
  getTailscaleFunnelStatus: vi.fn(),
  startTailscaleLogin: vi.fn(),
  startTailscaleWithAuthKey: vi.fn(),
  enableTailscaleFunnel: vi.fn(),
  disableTailscaleFunnel: vi.fn(),
  cancelTailscaleFunnelOperation: vi.fn(),
  getRouteProxyStatus: vi.fn(),
  getRouteProxyHttpsStatus: vi.fn(),
  enableRouteProxyHttps: vi.fn(),
  disableRouteProxyHttps: vi.fn(),
  reimportRouteProxyRootCa: vi.fn(),
  regenerateRouteProxyHttpsCertificates: vi.fn(),
  uninstallRouteProxyRootCa: vi.fn(),
  deleteRouteProxyHttpsCertificates: vi.fn(),
  openRouteProxyHttpsCertificateDirectory: vi.fn(),
  getUsageHistoryStorage: vi.fn(),
  compactUsageHistory: vi.fn(),
  getPrivacyMaskInsights: vi.fn(async () => []),
  listBuiltinPlugins: vi.fn(async () => []),
  listPluginPacks: vi.fn(async () => []),
  pluginPackList: vi.fn(async () => []),
  getPluginPackDetail: vi.fn(async () => ({ summary: {}, manifest: { contributes: { presets: [], provider_presets: [] } }, advisory_hash_mismatch: false })),
  pluginPackGetDetail: vi.fn(async () => ({ summary: {}, manifest: { contributes: { presets: [], provider_presets: [] } }, advisory_hash_mismatch: false })),
  installPluginPackUrl: vi.fn(async () => ({})),
  pluginPackInstallUrl: vi.fn(async () => ({})),
  pluginPackInstallFolder: vi.fn(async () => ({})),
  setPluginPackEnabled: vi.fn(async () => {}),
  pluginPackSetEnabled: vi.fn(async () => {}),
  uninstallPluginPack: vi.fn(async () => {}),
  pluginPackUninstall: vi.fn(async () => {}),
  getPiiModelStatus: vi.fn(async () => ({
    supported: true,
    file_state: "missing",
    runtime_state: "stopped",
    installed: false,
    runtime_available: false,
    download: "idle",
    message: "PII 模型未安装",
  })),
  startPiiModelDownload: vi.fn(async () => {}),
  cancelPiiModelDownload: vi.fn(async () => {}),
  deletePiiModel: vi.fn(async () => {}),
  warmPiiModel: vi.fn(async () => ({
    supported: true,
    file_state: "missing",
    runtime_state: "stopped",
    installed: false,
    runtime_available: false,
    download: "idle",
    message: "PII 模型未安装",
  })),
}));
vi.mock("../src/lib/transport", () => ({
  isDesktop: vi.fn(() => true),
}));
vi.mock("../src/saas/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../src/saas/api")>();
  return { ...actual, adminCall: vi.fn() };
});

const httpsStatusFixture = {
  enabled: false,
  certReady: false,
  trustStatus: "untrusted" as const,
  trustAdapter: null,
  rootFingerprint: null,
  expiresAt: null,
  certificateDir: "C:/Users/example/.ai-switch/certs/route-proxy",
  rootCertificatePath: null,
  proxyBaseUrl: null,
  message: null,
  manualInstructions: [],
};

const httpsOutcomeFixture = {
  https: {
    ...httpsStatusFixture,
    enabled: true,
    certReady: true,
    trustStatus: "systemTrusted" as const,
    rootFingerprint: "a".repeat(64),
    expiresAt: "2027-07-25T00:00:00Z",
    proxyBaseUrl: "https://127.0.0.1:19528",
  },
  // HTTPS takes its own port; HTTP keeps serving on the one clients were told to
  // use, so both endpoints are reported at once.
  routeProxy: {
    running: true,
    bind_host: "127.0.0.1",
    port: 19527,
    base_url: "http://127.0.0.1:19527",
    https_port: 19528,
    https_base_url: "https://127.0.0.1:19528",
    https_error: null,
  },
  configWrites: [],
};

describe("SettingsScreen", () => {
  it("exposes the standalone Updates tab and mounts the existing updater", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen updatesContent={<div>Updates tab content</div>} /></I18nProvider></QueryClientProvider>);

    const updatesTab = await screen.findByRole("tab", { name: "Updates" });
    expect(updatesTab).toBeInTheDocument();
    await userEvent.click(updatesTab);
    expect(screen.getByText("Updates tab content")).toBeInTheDocument();
  });

  beforeEach(() => {
    window.localStorage.clear();
    vi.mocked(createMobilePairing).mockReset();
    vi.mocked(getSettings).mockReset();
    vi.mocked(getCodexLoginState).mockReset();
    // The migrated entry must not probe Codex login from the settings page.
    vi.mocked(getCodexLoginState).mockResolvedValue({
      usable: true,
      state: "chatgpt",
      auth_mode: "chatgpt",
    });
    vi.mocked(saveSettings).mockReset();
    vi.mocked(adminCall).mockReset();
    vi.mocked(adminCall).mockImplementation(async (operation) => {
      if (operation === "config.get") return { enabled: true } as never;
      if (operation === "activation.status") return { unlocked: true } as never;
      return { enabled: false } as never;
    });
    vi.mocked(getWebServiceConfig).mockReset();
    vi.mocked(saveWebServiceConfig).mockReset();
    vi.mocked(getWebServerStatus).mockReset();
    vi.mocked(startWebServer).mockReset();
    vi.mocked(stopWebServer).mockReset();
    vi.mocked(getTailscaleFunnelStatus).mockReset();
    vi.mocked(startTailscaleLogin).mockReset();
    vi.mocked(startTailscaleWithAuthKey).mockReset();
    vi.mocked(enableTailscaleFunnel).mockReset();
    vi.mocked(disableTailscaleFunnel).mockReset();
    vi.mocked(cancelTailscaleFunnelOperation).mockReset();
    vi.mocked(getRouteProxyStatus).mockReset();
    vi.mocked(getRouteProxyHttpsStatus).mockReset();
    vi.mocked(enableRouteProxyHttps).mockReset();
    vi.mocked(disableRouteProxyHttps).mockReset();
    vi.mocked(reimportRouteProxyRootCa).mockReset();
    vi.mocked(regenerateRouteProxyHttpsCertificates).mockReset();
    vi.mocked(uninstallRouteProxyRootCa).mockReset();
    vi.mocked(deleteRouteProxyHttpsCertificates).mockReset();
    vi.mocked(openRouteProxyHttpsCertificateDirectory).mockReset();
    vi.mocked(getUsageHistoryStorage).mockReset();
    vi.mocked(getUsageHistoryStorage).mockResolvedValue({ reclaimable_bytes: 0 });
    vi.mocked(createMobilePairing).mockResolvedValue({
      v: 1,
      publicUrl: "https://public.example",
      privateUrl: null,
      pairingCode: "pair_test",
      expiresAt: Date.now() + 300000,
    });
    vi.mocked(getWebServiceConfig).mockResolvedValue({
      host: "127.0.0.1",
      port: 3090,
      token: "secret-token-123456",
      routeAccessEnabled: false,
      tlsEnabled: false,
      tlsCertPath: null,
      tlsKeyPath: null,
    });
    vi.mocked(getWebServerStatus).mockResolvedValue({
      running: false,
      host: "127.0.0.1",
      port: null,
      baseUrl: null,
    });
    vi.mocked(saveWebServiceConfig).mockImplementation(async (config) => config);
    vi.mocked(startWebServer).mockResolvedValue({
      running: true,
      host: "127.0.0.1",
      port: 3090,
      baseUrl: "http://127.0.0.1:3090",
    });
    vi.mocked(stopWebServer).mockResolvedValue({
      running: false,
      host: "127.0.0.1",
      port: null,
      baseUrl: null,
    });
    vi.mocked(getTailscaleFunnelStatus).mockResolvedValue({
      state: "ready",
      installed: true,
      enabled: false,
      desiredEnabled: false,
      owned: false,
      url: null,
      authUrl: null,
      error: null,
    });
    vi.mocked(startTailscaleLogin).mockResolvedValue({
      state: "ready",
      installed: true,
      enabled: false,
      desiredEnabled: false,
      owned: false,
      url: null,
      authUrl: null,
      error: null,
    });
    vi.mocked(startTailscaleWithAuthKey).mockResolvedValue({
      state: "ready",
      installed: true,
      enabled: false,
      desiredEnabled: false,
      owned: false,
      url: null,
      authUrl: null,
      error: null,
    });
    vi.mocked(enableTailscaleFunnel).mockResolvedValue({
      state: "enabled",
      installed: true,
      enabled: true,
      desiredEnabled: true,
      owned: true,
      url: "https://ai-switch.tailnet.ts.net",
      authUrl: null,
      error: null,
    });
    vi.mocked(disableTailscaleFunnel).mockResolvedValue({
      state: "ready",
      installed: true,
      enabled: false,
      desiredEnabled: false,
      owned: false,
      url: null,
      authUrl: null,
      error: null,
    });
    vi.mocked(getRouteProxyStatus).mockResolvedValue({
      running: false,
      bind_host: "127.0.0.1",
      port: null,
      base_url: null,
    });
    vi.mocked(getRouteProxyHttpsStatus).mockResolvedValue(httpsStatusFixture);
    vi.mocked(enableRouteProxyHttps).mockResolvedValue(httpsOutcomeFixture);
    vi.mocked(disableRouteProxyHttps).mockResolvedValue(httpsOutcomeFixture);
    vi.mocked(reimportRouteProxyRootCa).mockResolvedValue(httpsOutcomeFixture);
    vi.mocked(regenerateRouteProxyHttpsCertificates).mockResolvedValue(httpsOutcomeFixture);
    vi.mocked(uninstallRouteProxyRootCa).mockResolvedValue(httpsOutcomeFixture);
    vi.mocked(deleteRouteProxyHttpsCertificates).mockResolvedValue(httpsStatusFixture);
    vi.mocked(openRouteProxyHttpsCertificateDirectory).mockResolvedValue();
  });

  it("provides all OT tabs and keeps independent settings accessible", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    expect(await screen.findByRole("tablist", { name: "设置" })).toBeInTheDocument();
    for (const name of ["通用", "智能体", "隐私脱敏", "网络", "通知", "代理", "数据", "日志", "插件"]) {
      expect(screen.getByRole("tab", { name })).toBeInTheDocument();
    }
    await userEvent.click(screen.getByRole("tab", { name: "智能体" }));
    expect(await screen.findByRole("button", { name: "配置 Codex 基线模型" })).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "拆分自动压缩阈值与完整窗口" })).not.toBeChecked();
    await userEvent.click(screen.getByRole("tab", { name: "隐私脱敏" }));
    expect(await screen.findByLabelText("隐私脱敏规则 JSON")).toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "脱敏审计" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "插件" }));
    expect(await screen.findByLabelText("启用生图插件")).toBeInTheDocument();
  });

  it("lets users change which account modalities appear in navigation", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    const onModalityVisibilityChange = vi.fn();

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen
            modalityVisibility={createDefaultModalityVisibility()}
            onModalityVisibilityChange={onModalityVisibilityChange}
          />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "智能体" }));


    const videoToggle = await screen.findByRole("checkbox", { name: "显示 视频" });
    expect(videoToggle).toBeChecked();
    expect(screen.queryByRole("checkbox", { name: "显示 Claude" })).not.toBeInTheDocument();
    await userEvent.click(videoToggle);
    expect(onModalityVisibilityChange).toHaveBeenCalledWith("video", false);
  });

  it("loads settings and saves a selected theme value", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    expect(await screen.findByText(`数据目录：${settingsFixture.data_dir}`)).toBeInTheDocument();
    expect(screen.getByText("功能入口")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /会话/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /更新/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /日志/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Web 服务/ })).toBeInTheDocument();
    const pluginsCard = screen.getByRole("button", { name: /插件管理/ });
    expect(pluginsCard).toBeInTheDocument();
    expect(pluginsCard).toHaveClass(
      "rounded-xl",
      "border",
      "border-stone-200",
      "bg-stone-50/70",
      "px-3",
      "py-2.5",
    );
    expect(screen.queryByRole("button", { name: /MCP/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /批量/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /实例/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /唤醒任务/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /AI 模型/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /导入/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /目标/ })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "网络" }));
    expect(await screen.findByRole("heading", { name: "共享服务端口" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: /Tailscale 公网访问/ })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "通用" }));

    const themeSelect = screen.getByRole("combobox", { name: "主题外观" });
    expect(themeSelect).toHaveValue(settingsFixture.theme === "dark" || settingsFixture.theme === "light" ? settingsFixture.theme : "system");
    await userEvent.selectOptions(themeSelect, "dark");

    await waitFor(() => expect(saveSettings).toHaveBeenCalled());
    expect(vi.mocked(saveSettings).mock.calls[0][0]).toEqual({
      ...settingsFixture,
      theme: "dark",
    });
    expect(await screen.findByText("设置已保存。")).toBeInTheDocument();
  });

  it("defaults the request body limit to 128 MiB and saves custom or unlimited values", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);
    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN"><SettingsScreen /></I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "数据" }));

    const input = await screen.findByRole("spinbutton", { name: "模型代理请求体上限（MiB）" });
    expect(input).toHaveValue(128);
    for (const limit of [256, 0]) {
      await userEvent.clear(input);
      await userEvent.type(input, String(limit));
      await userEvent.tab();
      await waitFor(() => expect(vi.mocked(saveSettings).mock.calls.at(-1)?.[0]).toEqual({
        ...settingsFixture, route_proxy_request_body_limit_mib: limit,
      }));
      expect(input).toHaveValue(limit);
    }
  });

  it.each(["", "-1", "1.5", "4294967296"])("rejects invalid request body limit %s without saving", async (value) => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN"><SettingsScreen /></I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "数据" }));

    const input = await screen.findByRole("spinbutton", { name: "模型代理请求体上限（MiB）" });
    await userEvent.clear(input);
    if (value) await userEvent.type(input, value);
    await userEvent.tab();
    expect(await screen.findByText("请输入有效的非负整数，0 表示不限。" )).toBeInTheDocument();
    expect(saveSettings).not.toHaveBeenCalled();
  });

  it("validates and saves proxy settings", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "代理" }));


    const enableToggle = await screen.findByRole("checkbox", { name: "启用代理" });
    const addressInput = screen.getByRole("textbox", { name: "代理地址" });

    // Enabling without an address is rejected client-side and nothing saves.
    await userEvent.click(enableToggle);
    expect(await screen.findByText("启用代理时必须填写代理地址。")).toBeInTheDocument();
    expect(saveSettings).not.toHaveBeenCalled();

    // A filled address enables the proxy and persists the trimmed URL.
    await userEvent.type(addressInput, "http://127.0.0.1:7890 ");
    await userEvent.click(enableToggle);
    await userEvent.tab();

    await waitFor(() => expect(vi.mocked(saveSettings).mock.calls.at(-1)![0]).toEqual({
      ...settingsFixture,
      proxy_enabled: true,
      proxy_url: "http://127.0.0.1:7890",
    }));
    expect(await screen.findByText("设置已保存。")).toBeInTheDocument();
  });

  it.each([false, true])("removes the Codex login entry without changing the stored preference %s", async (keepLogin) => {
    const settings = { ...settingsFixture, codex_keep_login_state: keepLogin };
    vi.mocked(getSettings).mockResolvedValue(settings);
    vi.mocked(saveSettings).mockImplementation(async (updated) => updated);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    const themeSelect = await screen.findByRole("combobox", { name: "主题外观" });
    expect(screen.queryByRole("checkbox", { name: "保持 Codex 登录态" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Codex 登录态" })).not.toBeInTheDocument();
    expect(getCodexLoginState).not.toHaveBeenCalled();

    await userEvent.selectOptions(themeSelect, "dark");
    await waitFor(() => expect(vi.mocked(saveSettings).mock.calls.at(-1)?.[0]).toEqual({
      ...settings,
      theme: "dark",
    }));
  });

  it("saves language changes and updates the selector", async () => {
    const englishSettings = { ...settingsFixture, language: "en" };
    vi.mocked(getSettings).mockResolvedValue(englishSettings);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="en">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    const selector = await screen.findByRole("combobox", { name: "Language" });
    await userEvent.selectOptions(selector, "zh-CN");

    await waitFor(() =>
      expect(vi.mocked(saveSettings).mock.calls[0][0]).toEqual({
        ...englishSettings,
        language: "zh-CN",
      }),
    );
    expect(selector).toHaveValue("zh-CN");
  });

  it("saves the close-to-tray choice without disturbing the other settings", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    const toggle = await screen.findByRole("checkbox", { name: "关闭时最小化到托盘" });
    expect(toggle).toBeChecked();

    await userEvent.click(toggle);

    await waitFor(() => expect(saveSettings).toHaveBeenCalledTimes(1));
    expect(vi.mocked(saveSettings).mock.calls[0][0]).toEqual({
      ...settingsFixture,
      close_to_tray: false,
    });
    // The reply is written straight back into the cache, so the box has to follow
    // the saved value rather than snapping back to the fixture.
    await waitFor(() => expect(toggle).not.toBeChecked());
  });

  it("opens feature entries through the settings hub", async () => {
    const onOpenFeature = vi.fn();
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen onOpenFeature={onOpenFeature} />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /会话/ }));
    expect(onOpenFeature).toHaveBeenCalledWith("Sessions");
  });

  it("hosts the SaaS extension and refreshes SaaS state while image settings remain independent", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);
    const onConfigChanged = vi.fn();
    const onImageGenerationEnabledChange = vi.fn();

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen
            pluginSettings={<SaasSettingsExtension onConfigChanged={onConfigChanged} />}
            onImageGenerationEnabledChange={onImageGenerationEnabledChange}
          />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /插件管理/ }));
    const saasSwitch = screen.getByRole("checkbox", { name: /启用 SaaS 插件/ });
    expect(saasSwitch).toBeChecked();
    await userEvent.click(saasSwitch);
    await waitFor(() => expect(onConfigChanged).toHaveBeenCalledTimes(1));
    expect(adminCall).toHaveBeenCalledWith("config.save", { enabled: false });

    const imageGeneration = screen.getByRole("checkbox", { name: "启用生图插件" });
    expect(imageGeneration).not.toBeChecked();
    await userEvent.click(imageGeneration);
    await waitFor(() =>
      expect(saveSettings).toHaveBeenCalledWith({
        ...settingsFixture,
        image_generation_enabled: true,
      }),
    );
    expect(onImageGenerationEnabledChange).toHaveBeenCalledWith(true);
  });

  it("keeps image-generation settings available when the SaaS extension query fails", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (settings) => settings);
    vi.mocked(adminCall).mockRejectedValue(new Error("SaaS unavailable"));
    vi.mocked(getPrivacyMaskInsights).mockResolvedValueOnce([{
      occurred_at: "2026-12-04T08:00:00Z", platform: "codex", rule_kind: "email",
      placeholder: "⟦PM_0000000000000042⟧", direction: "outbound", char_length: 19, prefix: "",
    }]);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen pluginSettings={<SaasSettingsExtension />} />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /插件管理/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent("SaaS unavailable");
    await userEvent.click(screen.getByRole("tab", { name: "隐私脱敏" }));
    expect(await screen.findByText("⟦PM_0000000000000042⟧")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "脱敏审计" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "插件" }));
    const imageGeneration = screen.getByRole("checkbox", { name: "启用生图插件" });
    await userEvent.click(imageGeneration);
    await waitFor(() =>
      expect(saveSettings).toHaveBeenCalledWith({
        ...settingsFixture,
        image_generation_enabled: true,
      }),
    );
  });

  it("opens the HTTPS settings section and enables the local route proxy", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /HTTPS/ }));
    expect(await screen.findByRole("heading", { name: "HTTPS" })).toBeInTheDocument();
    expect(screen.getByText("本地算力池 HTTPS")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("checkbox", { name: "为本地算力池启用 HTTPS" }));

    await waitFor(() => expect(enableRouteProxyHttps).toHaveBeenCalledTimes(1));
    // Both endpoints are listed: only the HTTP one goes into client configs, so
    // the user has to be able to tell which is which.
    expect(await screen.findByText("https://127.0.0.1:19528")).toBeInTheDocument();
    expect(screen.getByText("http://127.0.0.1:19527")).toBeInTheDocument();
  });

  it("shows untrusted guidance without blocking HTTPS controls", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getRouteProxyHttpsStatus).mockResolvedValue({
      ...httpsStatusFixture,
      enabled: true,
      certReady: true,
      manualInstructions: ["certutil.exe -user -addstore Root C:/tmp/root-ca.pem"],
    });

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /HTTPS/ }));
    expect(await screen.findByText("根证书尚未受信任")).toBeInTheDocument();
    expect(screen.getByText("certutil.exe -user -addstore Root C:/tmp/root-ca.pem")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重新导入根证书" })).toBeEnabled();
  });

  it("still surfaces recovery commands when trust could not be verified", async () => {
    // macOS lands here whenever the authorization prompt is dismissed: the
    // import reports success but the trust setting was never written. Gating the
    // panel on "untrusted" used to swallow the commands in exactly this state.
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getRouteProxyHttpsStatus).mockResolvedValue({
      ...httpsStatusFixture,
      enabled: true,
      certReady: true,
      trustStatus: "unknown" as const,
      message: "Root CA installation completed, but the local trust store could not verify it",
      manualInstructions: [
        "security add-trusted-cert -r trustRoot -k /Users/example/Library/Keychains/login.keychain-db /tmp/root-ca.pem",
      ],
    });

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );

    await userEvent.click(await screen.findByRole("button", { name: /HTTPS/ }));
    expect(
      await screen.findByText(
        "security add-trusted-cert -r trustRoot -k /Users/example/Library/Keychains/login.keychain-db /tmp/root-ca.pem",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Root CA installation completed, but the local trust store could not verify it"),
    ).toBeInTheDocument();
  });

  it("preserves advanced Web TLS fields when saving unrelated settings", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getWebServiceConfig).mockResolvedValue({
      host: "127.0.0.1",
      port: 3090,
      token: "secret-token-123456",
      routeAccessEnabled: false,
      tlsEnabled: true,
      tlsCertPath: " C:/secure/web-cert.pem ",
      tlsKeyPath: " C:/secure/web-key.pem ",
    });

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "网络" }));


    await screen.findByRole("heading", { name: "共享服务端口" });
    await userEvent.click(await screen.findByRole("button", { name: "保存" }));

    await waitFor(() => expect(saveWebServiceConfig).toHaveBeenCalledTimes(1));
    expect(vi.mocked(saveWebServiceConfig).mock.calls[0][0]).toMatchObject({
      tlsEnabled: true,
      tlsCertPath: "C:/secure/web-cert.pem",
      tlsKeyPath: "C:/secure/web-key.pem",
    });
  });

  it("labels the shared service port and falls back to the dev port", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    const existing = await getWebServiceConfig();
    vi.mocked(getWebServiceConfig).mockResolvedValue({ ...existing, port: 0 });
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "Network" }));

    await waitFor(() => expect(screen.getByRole("spinbutton", { name: "Service port" })).toHaveValue(10086));
  });

  it("shows active shared TLS instead of the legacy certificate status", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running:true, shared_listener:true, bind_host:"127.0.0.1", port:3090, base_url:"https://127.0.0.1:3090", https_port:3090, https_base_url:"https://127.0.0.1:3090" });
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "Network" }));

    await userEvent.click(await screen.findByRole("button", { name: /HTTPS/ }));
    expect(await screen.findByText(/Web Service TLS is active/)).toBeInTheDocument();
  });

  it("invalidates pool status when the shared Web service starts or stops", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    const client = createQueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    render(<QueryClientProvider client={client}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "Network" }));

    expect(await screen.findByText(/use this listener/i)).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: "Start service port" }));
    await waitFor(() => expect(invalidate).toHaveBeenCalledWith({ queryKey: ["route-proxy-status"] }));
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["route-proxy-https-status"] });
    invalidate.mockClear();
    await userEvent.click(screen.getByRole("button", { name: "Stop service port" }));
    await waitFor(() => expect(invalidate).toHaveBeenCalledWith({ queryKey: ["route-proxy-status"] }));
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["route-proxy-https-status"] });
  });

  it("directs shared-listener TLS changes to the Web Service configuration", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getRouteProxyStatus).mockResolvedValue({ running:true, shared_listener:true, bind_host:"127.0.0.1", port:3090, base_url:"http://127.0.0.1:3090" });
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("button", { name: /HTTPS/ }));
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "为本地算力池启用 HTTPS" })).toBeDisabled());
    expect(screen.getByText(/请在 Web 服务中配置 TLS/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "生成并导入根证书" })).toBeDisabled();
  });

  it("refreshes the funnel status after starting and stopping Web Service", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="en">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "Network" }));


    await userEvent.click(await screen.findByRole("button", { name: "Start service port" }));
    // `userEvent` drives real timers, and the whole file runs concurrently under
    // load; the 1s default has been observed to expire here at ~1.9s even though
    // the case only needs ~450ms on an idle machine.
    await waitFor(() => expect(startWebServer).toHaveBeenCalledTimes(1), { timeout: 5000 });
    await waitFor(() => expect(getTailscaleFunnelStatus).toHaveBeenCalledTimes(2), { timeout: 5000 });

    await userEvent.click(await screen.findByRole("button", { name: "Stop service port" }));
    await waitFor(() => expect(stopWebServer).toHaveBeenCalledTimes(1), { timeout: 5000 });
    await waitFor(() => expect(getTailscaleFunnelStatus).toHaveBeenCalledTimes(3), { timeout: 5000 });
  });

  it("explains and blocks startup when the Web token is too short", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getWebServiceConfig).mockResolvedValue({
      host: "127.0.0.1",
      port: 10086,
      token: "123456",
      routeAccessEnabled: false,
      tlsEnabled: false,
      tlsCertPath: null,
      tlsKeyPath: null,
    });

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "网络" }));


    await userEvent.click(await screen.findByRole("button", { name: "启动服务端口" }));

    // See the funnel-refresh case: `findBy*` also defaults to 1s, which this
    // file can exceed when every test runs at once.
    expect(
      await screen.findByText(
        "访问令牌至少需要 16 个字符，请更换后再启动。",
        undefined,
        { timeout: 5000 },
      ),
    ).toBeInTheDocument();
    expect(startWebServer).not.toHaveBeenCalled();
    expect(saveWebServiceConfig).not.toHaveBeenCalled();
  });

  it("toggles and copies the Web service token", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });

    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(getWebServiceConfig).mockResolvedValue({
      host: "127.0.0.1",
      port: 3090,
      token: "secret-token-123456",
      routeAccessEnabled: false,
      tlsEnabled: false,
      tlsCertPath: null,
      tlsKeyPath: null,
    });

    render(
      <QueryClientProvider client={createQueryClient()}>
        <I18nProvider initialLanguage="zh-CN">
          <SettingsScreen />
        </I18nProvider>
      </QueryClientProvider>,
    );
    await userEvent.click(await screen.findByRole("tab", { name: "网络" }));


    const input = await screen.findByLabelText("访问令牌");
    expect(input).toHaveAttribute("type", "password");

    await userEvent.click(screen.getByRole("button", { name: "显示访问令牌" }));
    expect(input).toHaveAttribute("type", "text");

    await userEvent.click(screen.getByRole("button", { name: "复制访问令牌" }));
    expect(writeText).toHaveBeenCalledWith("secret-token-123456");

    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: undefined,
    });
  });
  it("keeps an edited long-conversation draft when saving fails and allows retry", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockRejectedValueOnce(new Error("private-config-secret")).mockImplementationOnce(async (value) => value);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab",{name:"Agents"}));
    const input=screen.getByRole("spinbutton",{name:"Auto-compact threshold (tokens)"});
    await userEvent.clear(input);await userEvent.type(input,"48000");await userEvent.tab();
    expect(await screen.findByRole("alert")).not.toHaveTextContent("private-config-secret");
    expect(input).toHaveValue(48000);
    expect(screen.queryByText("Settings saved.")).not.toBeInTheDocument();
    await userEvent.click(input);await userEvent.tab();
    await waitFor(() => expect(saveSettings).toHaveBeenCalledTimes(2));
    expect(vi.mocked(saveSettings).mock.calls[1][0]).toMatchObject({long_conversation_compact_window:48000});
  });
  it("supports keyboard tab navigation and rejects non-object privacy rules", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    const general=await screen.findByRole("tab",{name:"General"});
    general.focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(screen.getByRole("tab",{name:"Privacy"})).toHaveAttribute("aria-selected","true");
    const input=screen.getByLabelText("隐私脱敏规则 JSON");
    await userEvent.clear(input);await userEvent.type(input,"null");
    await userEvent.click(screen.getByRole("button",{name:"保存规则"}));
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(saveSettings).not.toHaveBeenCalled();
    expect(input).toHaveValue("null");
  });

  it("opens the plugin center without duplicating the installer or hiding host settings", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    const onOpenFeature = vi.fn();
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="zh-CN">
      <SettingsScreen onOpenFeature={onOpenFeature} />
    </I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "插件" }));
    await userEvent.click(screen.getByRole("button", { name: "打开插件中心" }));
    expect(onOpenFeature).toHaveBeenCalledWith("Plugins");
    expect(screen.queryByLabelText("从文件夹安装")).not.toBeInTheDocument();
    expect(screen.getByLabelText("启用生图插件")).toBeInTheDocument();
  });

  it("persists the local PII switch independently from regex rules", async () => {
    vi.mocked(getSettings).mockResolvedValue({ ...settingsFixture, privacy_masking_enabled: false });
    vi.mocked(saveSettings).mockImplementation(async (value) => value);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "Privacy" }));
    const toggle = screen.getByRole("checkbox", { name: "启用本地 PII 模型" });
    await userEvent.click(toggle);
    await waitFor(() => expect(toggle).toBeChecked());
    expect(vi.mocked(saveSettings).mock.calls[0][0]).toMatchObject({ pii_model_enabled: true, privacy_masking_enabled: false });
    expect(screen.getByText("PII 模型未安装")).toBeInTheDocument();
    expect(screen.getByText(/模型文件尚未就绪.*请求会被拦截/)).toBeInTheDocument();
  });

  it("validates and saves PII threshold and mirror without losing other settings", async () => {
    vi.mocked(getSettings).mockResolvedValue(settingsFixture);
    vi.mocked(saveSettings).mockImplementation(async (value) => value);
    render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen /></I18nProvider></QueryClientProvider>);
    await userEvent.click(await screen.findByRole("tab", { name: "Privacy" }));
    const threshold = screen.getByRole("slider", { name: "模型置信度阈值" });
    expect(threshold).toHaveAttribute("min", "50");
    expect(threshold).toHaveAttribute("max", "99");
    fireEvent.change(threshold, { target: { value: "85" } });
    const mirror = screen.getByRole("textbox", { name: "下载镜像地址" });
    await userEvent.type(mirror, "https://user:pass@mirror.example/");
    await userEvent.click(screen.getByRole("button", { name: "保存镜像与阈值" }));
    expect(screen.getByRole("alert")).toHaveTextContent("不含凭据");
    expect(saveSettings).not.toHaveBeenCalled();
    await userEvent.clear(mirror);
    await userEvent.type(mirror, "https://mirror.example/model/");
    await userEvent.click(screen.getByRole("button", { name: "保存镜像与阈值" }));
    await waitFor(() => expect(vi.mocked(saveSettings).mock.calls[0]?.[0]).toMatchObject({
      pii_model_threshold_percent: 85, pii_model_mirror_base_url: "https://mirror.example/model/", language: settingsFixture.language,
    }));
  });

});

it("renders a generic host settings contribution and keeps the core tab order", async () => {
  window.localStorage.clear();
  vi.mocked(getSettings).mockResolvedValue({ ...settingsFixture, language: "en" });
  render(<QueryClientProvider client={createQueryClient()}><I18nProvider initialLanguage="en"><SettingsScreen contributions={[{id:"test:general",slot:"general.host",order:0,render:context=><button onClick={()=>context.onOpenTab("plugins")}>Open contributed plugins</button>}]} /></I18nProvider></QueryClientProvider>);
  const open=await screen.findByRole("button",{name:"Open contributed plugins"});
  expect(screen.getAllByRole("tab").map(node=>node.textContent)).toEqual(["General","Agents","Privacy","Network","Notifications","Proxy","Data","Logs","Plugins"]);
  await userEvent.click(open);
  expect(screen.getByRole("tab",{name:"Plugins"})).toHaveAttribute("aria-selected","true");
});
