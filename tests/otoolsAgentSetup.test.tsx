import { readFileSync } from "node:fs";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  AgentSetupPanel,
  defaultAgentSetupItems,
  type AgentSetupItem,
} from "../src/components/accounts/AgentSetupPanel";

describe("agent setup", () => {
  it("agent_list_expand_detail_retains_selection", () => {
    const onConfigure = vi.fn();
    render(<AgentSetupPanel items={defaultAgentSetupItems()} onConfigure={onConfigure} />);
    fireEvent.click(screen.getByRole("button", { name: "展开 Codex CLI" }));
    expect(screen.getByText(/Codex CLI 使用本机官方登录/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "复制 Codex CLI 接入信息" }));
    fireEvent.click(screen.getByRole("button", { name: "配置 Codex CLI" }));
    expect(onConfigure).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "展开 Claude Code" }));
    expect(screen.queryByText(/Codex CLI 使用本机官方登录/)).toBeNull();
  });

  it("agent_setup_reports_real_capability", () => {
    const items: AgentSetupItem[] = [
      { key: "gemini_cli", capability: "unavailable", detail: "not wired" },
      { key: "cursor", capability: "manual", detail: "byok" },
    ];
    render(<AgentSetupPanel items={items} onConfigure={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "展开 Gemini CLI" }));
    const configure = screen.getByRole("button", { name: "配置 Gemini CLI" }) as HTMLButtonElement;
    expect(configure.disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "展开 Cursor IDE" }));
    expect(screen.getByText("手动 BYOK")).toBeTruthy();
  });

  it("standalone_navigation_and_backup_actions_survive_alignment", () => {
    const layout = readFileSync("src/components/layout/AppLayout.tsx", "utf8");
    const settings = readFileSync("src/screens/SettingsScreen.tsx", "utf8");
    const accounts = readFileSync("src/screens/AccountsScreen.tsx", "utf8");
    const apiTypes = readFileSync("src/lib/api/types.ts", "utf8");
    for (const label of ["Terminal", "Web", "Tailscale", "SaaS", "Update"]) {
      const found = [layout, settings, accounts].some((source) =>
        source.toLowerCase().includes(label.toLowerCase()),
      );
      expect(found, `${label} entry must survive`).toBe(true);
    }
    expect(readFileSync("src/host/settings.tsx", "utf8")).toContain("plugin-management-settings");
    expect(settings).toContain("renderContributions(\"plugins.cards\")");
    expect(settings).not.toContain("plugin-management-settings");
    expect(settings).toContain("PluginsSettings");
    expect(apiTypes).toContain("DeleteClaudeBackupGroupInput");
    expect(accounts.length).toBeGreaterThan(1000);
  });
});
