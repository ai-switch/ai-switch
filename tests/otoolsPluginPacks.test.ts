import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { desktopOnlyCommands } from "../src/lib/api/commandSupport";
import {
  installPluginPackFolder,
  installPluginPackUrl,
  listBuiltinPlugins,
  listEnabledPluginPresets,
  setPluginPackEnabled,
} from "../src/lib/api/client";

describe("plugin packs", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("keeps host-folder installs desktop-only", () => {
    expect(desktopOnlyCommands).toContain("install_plugin_pack_folder");
  });

  it("forwards folder and URL install payloads without pretending browser paths work", async () => {
    invoke.mockResolvedValueOnce({ id: "pack.example" });
    await installPluginPackFolder("C:/host/packs/example");
    expect(invoke).toHaveBeenCalledWith("install_plugin_pack_folder", {
      folder: "C:/host/packs/example",
    });

    invoke.mockResolvedValueOnce({ id: "pack.remote" });
    await installPluginPackUrl("http://127.0.0.1:9/pack.zip", "advisory");
    expect(invoke).toHaveBeenCalledWith("install_plugin_pack_url", {
      url: "http://127.0.0.1:9/pack.zip",
      advisoryHash: "advisory",
    });
  });

  it("exposes builtin catalog and preset enable state", async () => {
    invoke.mockResolvedValueOnce([]);
    await listBuiltinPlugins();
    expect(invoke.mock.calls[0][0]).toBe("list_builtin_plugins");

    invoke.mockResolvedValueOnce([]);
    await listEnabledPluginPresets();
    expect(invoke.mock.calls[1][0]).toBe("list_enabled_plugin_presets");

    invoke.mockResolvedValueOnce(undefined);
    await setPluginPackEnabled("pack.example", false);
    expect(invoke).toHaveBeenCalledWith("set_plugin_pack_enabled", {
      id: "pack.example",
      enabled: false,
    });
  });
});
