import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { open } from "@tauri-apps/plugin-dialog";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  accountProviderCatalog,
  pluginPackGetDetail,
  pluginPackInstallFolder,
  pluginPackInstallUrl,
  pluginPackList,
  pluginPackSetEnabled,
  pluginPackUninstall,
} from "../src/lib/api/client";
import { PluginsSettings } from "../src/components/settings/PluginsSettings";
import { I18nProvider } from "../src/lib/i18n";
import { createQueryClient } from "../src/lib/query/queryClient";
import type { PluginDetail, PluginSummary } from "../src/lib/api/types";

const runtime = vi.hoisted(() => ({ desktop: true }));
vi.mock("../src/lib/transport", () => ({ isDesktop: () => runtime.desktop }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../src/lib/api/client", () => ({
  accountProviderCatalog: vi.fn(),
  pluginPackList: vi.fn(),
  pluginPackGetDetail: vi.fn(),
  pluginPackInstallFolder: vi.fn(),
  pluginPackInstallUrl: vi.fn(),
  pluginPackSetEnabled: vi.fn(),
  pluginPackUninstall: vi.fn(),
}));

const pack: PluginSummary = {
  id: "example-relay",
  version: "1.0.0",
  name: "Example Relay",
  description: "A relay pack",
  author: "tester",
  license: "MIT",
  enabled: true,
  preset_count: 1,
  source: "local",
  warnings: [],
  has_middleware: false,
};

const detail: PluginDetail = {
  manifest: {
    schema_version: 1,
    id: "example-relay",
    version: "1.0.0",
    name: "Example Relay",
    description: "A relay pack",
    author: "tester",
    license: "MIT",
    contributes: {
      provider_presets: [
        {
          id: "primary",
          platform: "codex",
          label: "Example",
          provider: "Example",
          default_name: "Example",
          base_url: "https://example.com/v1",
          interface_format: "openai",
          model_mappings: [{ from: "m1", to: "m1" }],
        },
      ],
    },
  },
  enabled: true,
  source: "local",
  path: "/data/plugins/example-relay",
};

// Older standalone manifests can contain summary-only metadata.
const standalonePack = {
  id: "standalone-pack", name: "Standalone Pack", version: "1.0.0",
  enabled: true, preset_count: 1,
};
const standaloneDetail = {
  summary: standalonePack,
  manifest: {
    id: "standalone-pack", name: "Standalone Pack", version: "1.0.0",
    contributes: {
      presets: [{ id: "native", label: "Native preset", interface_format: "anthropic", platform: "claude", pipeline: null }],
      middleware: [],
    },
  },
  advisory_hash_mismatch: false,
};

function renderPanel() {
  return render(
    <QueryClientProvider client={createQueryClient()}>
      <I18nProvider initialLanguage="zh-CN">
        <PluginsSettings />
      </I18nProvider>
    </QueryClientProvider>,
  );
}

describe("PluginsSettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    runtime.desktop = true;
    vi.mocked(accountProviderCatalog).mockResolvedValue({ revision:"1",providers:[],warnings:[],stored_ids:[] });
    vi.mocked(pluginPackList).mockResolvedValue([pack]);
    vi.mocked(pluginPackGetDetail).mockResolvedValue(detail as never);
    vi.mocked(pluginPackInstallFolder).mockResolvedValue(pack);
    vi.mocked(pluginPackInstallUrl).mockResolvedValue(pack);
    vi.mocked(pluginPackSetEnabled).mockResolvedValue();
    vi.mocked(pluginPackUninstall).mockResolvedValue();
    vi.mocked(open).mockResolvedValue(null);
    window.confirm = vi.fn(() => true);
  });

  it("lists installed packs with their details", async () => {
    renderPanel();
    expect(await screen.findByRole("button", { name: "Example Relay" })).toBeInTheDocument();
    expect(screen.getByText("v1.0.0")).toBeInTheDocument();
    expect(screen.getByText(/1 个预设/)).toBeInTheDocument();
    expect(await screen.findByText("https://example.com/v1")).toBeInTheDocument();
  });

  it("renders V2 script requests without treating them as pipeline targets", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([{ ...pack, schema_version: 2, enabled: false }]);
    vi.mocked(accountProviderCatalog).mockResolvedValue({
      revision: "3", warnings: [], stored_ids: [], providers: [{
        id: "example-relay:main", label: "Demo relay", pack_id: pack.id, kind: "api", available: false,
        template_version: 1, hosts: [], presets: [], features: [{
          id: "discover", kind: "models", enabled_by_default: false, handler: "list",
          requests: [{ id: "list", method: "GET", origin: "https://relay.example.test", path: "/models",
            auth: "api_key", params: {}, response_fields: ["data[].id"] }],
        }],
      }],
    });
    renderPanel();
    expect(await screen.findByText(/GET https:\/\/relay\.example\.test\/models.*api_key/)).toBeInTheDocument();
    expect(pluginPackSetEnabled).not.toHaveBeenCalled();
  });

  it("shows V2 declarations before asking to trust a package", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([{ ...pack, schema_version: 2, enabled: false }]);
    vi.mocked(accountProviderCatalog).mockResolvedValue({
      revision: "2", warnings: [], stored_ids: [], providers: [{
        id: "example-relay:main", label: "Demo relay", pack_id: pack.id, kind: "api", available: false,
        template_version: 1, hosts: [{ hostname: "relay.example.test", include_subdomains: false }],
        features: [{ id: "wallet", kind: "balance", enabled_by_default: false, drivers: ["sub2api"] }], presets: [],
      }],
    });
    renderPanel();
    expect(await screen.findByText(/relay.example.test/)).toBeInTheDocument();
    expect(screen.getByText(/sub2api/)).toBeInTheDocument();
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    const toggle = screen.getByRole("checkbox", { name: /Example Relay/ });
    await userEvent.click(toggle);
    expect(window.confirm).toHaveBeenCalledOnce();
    expect(pluginPackSetEnabled).not.toHaveBeenCalled();
    await userEvent.click(toggle);
    await waitFor(() => expect(pluginPackSetEnabled).toHaveBeenCalledWith(pack.id, true));
    await waitFor(() => expect(accountProviderCatalog).toHaveBeenCalledTimes(2));
  });

  it("shows changed package identity and account permission impact before enabling", async () => {
    vi.mocked(open).mockResolvedValue("/tmp/pack");
    const upgrade = { ...pack, source: "local", version: "2.0.0", schema_version: 2, enabled: false } as PluginSummary;
    vi.mocked(pluginPackInstallFolder).mockResolvedValue(upgrade);
    renderPanel();
    await screen.findByText("v1.0.0");
    await userEvent.click(screen.getByRole("button", { name: "从文件夹安装" }));
    expect(await screen.findByText(/1.0.0.*→.*2.0.0/)).toBeVisible();
    expect(screen.getByText(/重新核对.*授权/)).toBeVisible();
    expect(pluginPackSetEnabled).not.toHaveBeenCalled();
  });

  it("does not offer incomplete legacy preset summaries as provider presets", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([standalonePack]);
    vi.mocked(pluginPackGetDetail).mockResolvedValue(standaloneDetail);
    renderPanel();
    expect(await screen.findByText("该插件包没有贡献预设。")).toBeInTheDocument();
    expect(screen.queryByText(/Native preset.*anthropic/)).not.toBeInTheDocument();
    expect(screen.queryByText("中间件", { selector: "span" })).not.toBeInTheDocument();
  });

  it("renders standalone manifests with no contributions", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([{ ...standalonePack, preset_count: 0 }]);
    vi.mocked(pluginPackGetDetail).mockResolvedValue({
      ...standaloneDetail, manifest: { ...standaloneDetail.manifest, contributes: null },
    });
    renderPanel();
    expect(await screen.findByText("该插件包没有贡献预设。")).toBeInTheDocument();
  });

  it("shows the standalone persisted hash mismatch warning", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([standalonePack]);
    vi.mocked(pluginPackGetDetail).mockResolvedValue({ ...standaloneDetail, advisory_hash_mismatch: true });
    renderPanel();
    expect(await screen.findByRole("status")).toHaveTextContent(/SHA-256.*不匹配/);
  });

  it("accepts standalone installation summaries without a warnings array", async () => {
    vi.mocked(pluginPackInstallUrl).mockResolvedValue(standalonePack);
    renderPanel();
    await userEvent.type(await screen.findByRole("textbox", { name: "从 URL 安装" }), "https://x.test/plugin.zip");
    await userEvent.click(screen.getByRole("button", { name: "安装" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "从 URL 安装" })).toHaveValue(""));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows an empty state when nothing is installed", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([]);
    renderPanel();
    expect(await screen.findByText("尚未安装插件包。")).toBeInTheDocument();
  });

  it("toggles a pack on and off", async () => {
    renderPanel();
    const toggle = await screen.findByRole("checkbox", { name: "已启用 Example Relay" });
    await userEvent.click(toggle);
    await waitFor(() =>
      expect(pluginPackSetEnabled).toHaveBeenCalledWith("example-relay", false),
    );
  });

  it("uninstalls a pack after confirmation", async () => {
    renderPanel();
    await userEvent.click(
      await screen.findByRole("button", { name: "卸载 Example Relay" }),
    );
    await waitFor(() => expect(pluginPackUninstall).toHaveBeenCalledWith("example-relay"));
  });

  it("keeps folder installation desktop-only, with a data-only Web installer", async () => {
    runtime.desktop = false;
    renderPanel();
    const folder = await screen.findByRole("button", {name: "从文件夹安装"});
    expect(folder).toBeDisabled();
    expect(screen.getByText(/仅桌面端.*文件夹/)).toBeVisible();
    expect(screen.getByText(/URL.*JSON.*ZIP.*不.*脚本/)).toBeVisible();
    expect(screen.getByRole("textbox", {name: "从 URL 安装"})).toBeEnabled();
    expect(open).not.toHaveBeenCalled();
  });

  it("displays declared capabilities and persisted installation warnings without showing scripts", async () => {
    vi.mocked(pluginPackList).mockResolvedValue([{ ...pack, has_middleware: true,
      middleware_descriptor: {id:"pack:example-relay",name:pack.name,description:"",lane:"response",kind:"transform",
        config_fields:[],capabilities:["response.transform"]},warnings:["本地插件文件已变化，请核对后重新安装。"] }]);
    renderPanel();
    expect(await screen.findByText(/声明能力.*response.transform/)).toBeVisible();
    expect(screen.getByText(/本地插件文件已变化/)).toBeVisible();
  });

  it("installs from a folder picked in the dialog", async () => {
    vi.mocked(open).mockResolvedValue("/tmp/example-relay");
    renderPanel();
    await userEvent.click(
      await screen.findByRole("button", { name: "从文件夹安装" }),
    );
    await waitFor(() =>
      expect(pluginPackInstallFolder).toHaveBeenCalledWith("/tmp/example-relay"),
    );
  });

  it("describes the standalone folder and ZIP installers accurately", async () => {
    renderPanel();
    expect(await screen.findByText(/本地文件夹.*plugin\.json/)).toBeInTheDocument();
    expect(screen.getByText(/URL.*ZIP/)).toBeInTheDocument();
    expect(screen.getByText(/SHA-256.*可选.*不.*阻止安装/)).toBeInTheDocument();
  });

  it("installs from a URL without a SHA-256 digest", async () => {
    renderPanel();
    const install = await screen.findByRole("button", { name: "安装" });
    expect(install).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: "从 URL 安装" }), "https://x.test/plugin.zip");
    expect(install).toBeEnabled();
    await userEvent.click(install);
    await waitFor(() =>
      expect(pluginPackInstallUrl).toHaveBeenCalledWith("https://x.test/plugin.zip", ""),
    );
    await waitFor(() => expect(screen.getByRole("textbox", { name: "从 URL 安装" })).toHaveValue(""));
  });

  it("passes an optional SHA-256 digest to the installer", async () => {
    renderPanel();
    await userEvent.type(await screen.findByRole("textbox", { name: "从 URL 安装" }), "https://x.test/plugin.zip");
    await userEvent.type(screen.getByRole("textbox", { name: /SHA-256/ }), "a".repeat(64));
    await userEvent.click(screen.getByRole("button", { name: "安装" }));
    await waitFor(() =>
      expect(pluginPackInstallUrl).toHaveBeenCalledWith("https://x.test/plugin.zip", "a".repeat(64)),
    );
  });

  it("shows advisory hash warnings after installation and clears them on the next attempt", async () => {
    const warning = "SHA-256 校验值格式无效，已跳过校验并继续安装。";
    vi.mocked(pluginPackInstallUrl).mockResolvedValueOnce({ ...pack, warnings: [warning] });
    renderPanel();
    await userEvent.type(await screen.findByRole("textbox", { name: "从 URL 安装" }), "https://x.test/plugin.zip");
    await userEvent.type(screen.getByRole("textbox", { name: /SHA-256/ }), "not-a-hash");
    await userEvent.click(screen.getByRole("button", { name: "安装" }));
    expect(await screen.findByRole("status")).toHaveTextContent(warning);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("textbox", { name: "从 URL 安装" })).toHaveValue(""));
    let finishInstall!: (value: PluginSummary) => void;
    vi.mocked(pluginPackInstallUrl).mockReturnValueOnce(new Promise((resolve) => {
      finishInstall = resolve;
    }));
    await userEvent.type(screen.getByRole("textbox", { name: "从 URL 安装" }), "https://x.test/next.zip");
    await userEvent.click(screen.getByRole("button", { name: "安装" }));
    expect(await screen.findByRole("button", { name: "安装中…" })).toBeDisabled();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    finishInstall(pack);
    await waitFor(() => expect(screen.getByRole("textbox", { name: "从 URL 安装" })).toHaveValue(""));
  });
});
