import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PluginManagementSettings } from "../src/components/settings/plugin-management-settings";
import { SaasSettingsExtension } from "../src/saas/SaasSettingsExtension";
import { I18nProvider } from "../src/lib/i18n";
import { createQueryClient } from "../src/lib/query/queryClient";
import { adminCall } from "../src/saas/api";
import { settingsFixture } from "../src/test/fixtures";

vi.mock("../src/lib/api/client", () => ({
  getSettings: vi.fn(async () => settingsFixture),
  saveSettings: vi.fn(async (settings) => settings),
}));
vi.mock("../src/saas/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../src/saas/api")>();
  return { ...actual, adminCall: vi.fn(async () => ({ enabled: false, unlocked: true })) };
});

function renderSettings(saasSettings?: React.ReactNode, onImageGenerationEnabledChange?: (enabled: boolean) => void) {
  return render(
    <QueryClientProvider client={createQueryClient()}>
      <I18nProvider initialLanguage="zh-CN">
        <PluginManagementSettings
          onImageGenerationEnabledChange={onImageGenerationEnabledChange}
          extensionContent={saasSettings}
          settings={settingsFixture}
        />
      </I18nProvider>
    </QueryClientProvider>,
  );
}

describe("SaaS settings extension boundary", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(adminCall).mockImplementation(async (operation) => {
      if (operation === "config.get") return { enabled: false } as never;
      if (operation === "activation.status") return { unlocked: true } as never;
      return { enabled: true } as never;
    });
  });

  it("renders the supplied extension beside independent image-generation settings", async () => {
    const onSaasAction = vi.fn();
    renderSettings(<button onClick={onSaasAction}>SaaS extension action</button>);

    await userEvent.click(await screen.findByRole("button", { name: "SaaS extension action" }));
    expect(onSaasAction).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("checkbox", { name: "启用生图插件" })).toBeInTheDocument();
    expect(adminCall).not.toHaveBeenCalled();
  });

  it("loads the SaaS switch and refreshes feature state after saving", async () => {
    const onConfigChanged = vi.fn();
    renderSettings(<SaasSettingsExtension onConfigChanged={onConfigChanged} />);

    const saasSwitch = await screen.findByRole("checkbox", { name: /启用 SaaS 插件/ });
    await userEvent.click(saasSwitch);

    await waitFor(() => {
      expect(adminCall).toHaveBeenCalledWith("config.save", { enabled: true });
      expect(onConfigChanged).toHaveBeenCalledTimes(1);
    });
  });

  it("contains SaaS configuration query errors inside the explicit extension", async () => {
    vi.mocked(adminCall).mockRejectedValue(new Error("admin service unavailable"));
    renderSettings(<SaasSettingsExtension />);

    expect(await screen.findByRole("alert")).toHaveTextContent("admin service unavailable");
    expect(screen.getByRole("checkbox", { name: "启用生图插件" })).toBeInTheDocument();
  });

  it("keeps image-generation settings usable without a SaaS extension", async () => {
    const onImageGenerationEnabledChange = vi.fn();
    renderSettings(undefined, onImageGenerationEnabledChange);

    const imageGeneration = await screen.findByRole("checkbox", { name: "启用生图插件" });
    await userEvent.click(imageGeneration);

    await waitFor(() => expect(onImageGenerationEnabledChange).toHaveBeenCalledWith(true));
    expect(adminCall).not.toHaveBeenCalled();
  });
});
