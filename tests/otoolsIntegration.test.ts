import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { resolvePipeline, writePipelineToConfig } from "../src/lib/pipeline";

function read(path: string) {
  return readFileSync(path, "utf8");
}

describe("standalone integration", () => {
  it("standalone_only_entry_points_survive_merge", () => {
    const layout = read("src/components/layout/AppLayout.tsx");
    const settings = read("src/screens/SettingsScreen.tsx");
    const accounts = read("src/screens/AccountsScreen.tsx");
    const client = read("src/lib/api/client.ts");
    const server = read("src-tauri/src/server.rs");
    const saas = read("src/saas/api.ts");
    const combined = [layout, settings, accounts, client, server, saas].join("\n").toLowerCase();
    for (const entry of [
      "terminal",
      "web",
      "tailscale",
      "saas",
      "update",
      "backup",
      "image",
      "import",
    ]) {
      expect(combined.includes(entry), `${entry} must remain reachable`).toBe(true);
    }
    expect(read("src/host/settings.tsx")).toContain("plugin-management-settings");
    expect(settings).toContain("renderContributions(\"plugins.cards\")");
    expect(settings).not.toContain("plugin-management-settings");
    expect(settings).toContain("PluginsSettings");
    expect(read("src-tauri/src/desktop.rs")).toContain("get_client_direct_targets");
  });

  it("migration_checksums_match_appended_files", () => {
    const manifest = read("src-tauri/src/database/migration_checksums.txt");
    const files = readdirSync("src-tauri/migrations").filter((name) => name.endsWith(".sql"));
    const names = new Set(
      manifest
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line && !line.startsWith("#"))
        .map((line) => line.split(/\s+/)[0]),
    );
    for (const file of files) {
      expect(names.has(file), `${file} must be in the checksum manifest`).toBe(true);
    }
    // The manifest is committed with LF and .gitattributes pins it to LF, but a
    // Windows checkout can still normalize it to CRLF; the parser below trims
    // each line, so the checksum comparison stays correct on every platform.
    for (const line of manifest.split("\n")) {
      const match = line.trim().match(/^(\S+\.sql)\s+([0-9a-f]+)$/);
      if (!match) continue;
      const bytes = readFileSync(`src-tauri/migrations/${match[1]}`);
      expect(createHash("sha384").update(bytes).digest("hex"), match[1]).toBe(match[2]);
    }
  });

  it("config_round_trip_keeps_unknown_keys", () => {
    const config: Record<string, unknown> = {
      future_unknown_key: "keep-me",
      headers: { "X-Future": "keep" },
    };
    const pipeline = resolvePipeline(JSON.stringify(config));
    writePipelineToConfig(config, pipeline);
    const reloaded = JSON.parse(JSON.stringify(config));
    expect(reloaded.future_unknown_key).toBe("keep-me");
    expect(reloaded.pipeline).toEqual(pipeline);
    expect(resolvePipeline(JSON.stringify(reloaded)).request.chain).toEqual(pipeline.request.chain);
  });
});
