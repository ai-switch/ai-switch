import { useState } from "react";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BalanceDriverField } from "../src/components/accounts/BalanceDriverField";
import {
  emptyRelayBalancePanelAccount, relayBalanceFormFromConfig, writeRelayBalanceToConfig,
  balanceDraftChange, canRefreshBalance, balanceScope,
} from "../src/lib/relayBalanceForm";
import type { RegisteredProvider, RelayBalanceSnapshot } from "../src/lib/api/types";

const provider: RegisteredProvider = {
  id: "relay:main", label: "Relay", available: true, kind: "api", pack_id: "relay", hosts: [], presets: [], template_version: 1,
  features: [{ id: "wallet", kind: "balance", drivers: ["new_api", "sub2api", "custom"], recommended: "sub2api", enabled_by_default: false }],
};
function Account({ id, config = {}, owner = provider }: { id: string; config?: Record<string, unknown>; owner?: RegisteredProvider }) {
  const [form, change] = useState(() => relayBalanceFormFromConfig(config, owner));
  const [panel, setPanel] = useState(emptyRelayBalancePanelAccount);
  return <div data-testid={id}><BalanceDriverField idPrefix={id} provider={owner} fieldClass="" labelClass=""
    value={form} onChange={change} panelAccount={panel} onPanelAccountChange={setPanel} /></div>;
}
const snapshot: RelayBalanceSnapshot = { provider: "new_api", remaining: 0, unit: "USD", source_url: "https://example.test", checked_at: "2026-12-13T00:00:00Z" };
const saved = (provider: string) => ({ relay_balance: { provider }, relay_balance_snapshot: snapshot });

describe("account balance driver", () => {
  it("selects an installed provider-owned balance driver and preserves its account settings", () => {
    const driverId = "relay:main:wallet";
    const owner = { ...provider, features: [{ ...provider.features[0], drivers: [driverId, "new_api"], recommended: driverId }] };
    const config = { relay_balance: { driver_id: driverId, settings: { region: "eu" } }, other: 3 };
    render(<Account id="A" config={config} owner={owner} />);
    const selected = screen.getByLabelText("A 余额查询 Relay 专属");
    expect(selected).toHaveAttribute("aria-pressed", "true");
    const form = relayBalanceFormFromConfig(config, owner);
    expect(canRefreshBalance(form)).toBe(true);
    expect(balanceDraftChange(owner, form)).toEqual({
      id: "wallet", enabled: true, driver: driverId, settings: { region: "eu" },
    });
    expect(writeRelayBalanceToConfig(config, form, null)).toEqual(config);
    expect(writeRelayBalanceToConfig(config, form, snapshot, owner)).toEqual({ ...config, relay_balance_snapshot: snapshot });
  });

  it("edits only declared settings and clears the draft when changing driver", () => {
    const driver = "relay:main:wallet";
    const owner: RegisteredProvider = { ...provider, features: [{ id: "wallet", kind: "balance", drivers: [driver],
      setting_choices: { region: ["eu", "us"] }, handler: "query", requests: [], enabled_by_default: false }] };
    render(<Account id="A" owner={owner} config={{relay_balance:{driver_id:driver,settings:{region:"eu"}}}} />);
    const region=screen.getByRole("combobox",{name:/region/});
    expect(region).toHaveValue("eu");
    fireEvent.change(region,{target:{value:"us"}});
    expect(region).toHaveValue("us");
    fireEvent.click(screen.getByLabelText("A 余额查询 sub2api"));
    fireEvent.click(screen.getByLabelText("A 余额查询 Relay 专属"));
    expect(screen.getByRole("combobox",{name:/region/})).toHaveValue("");
  });

  it("rejects mixed selections and settings from a different provider", () => {
    const driver_id = "other:main:wallet";
    const owner = { ...provider, features: [{ ...provider.features[0], drivers: [driver_id] }] } as RegisteredProvider;
    for (const block of [{ driver_id }, { driver_id, provider: "new_api" }]) {
      expect(relayBalanceFormFromConfig({relay_balance: block}, owner).provider).toBe("unavailable");
    }
    const form = { ...relayBalanceFormFromConfig({}), provider: driver_id, pluginSettings: { region: "A" } };
    expect(balanceDraftChange(owner, form)).toBeUndefined();
    expect(() => writeRelayBalanceToConfig({}, form, null, owner)).toThrow();
  });

  it("offers the provider recommendation without enabling either account", () => {
    render(<><Account id="A" /><Account id="B" config={saved("new-api")} /></>);
    expect(within(screen.getByTestId("A")).getByText(/推荐.*sub2api/i)).toBeVisible();
    expect(screen.getByLabelText("A 余额查询 关闭")).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(screen.getByLabelText("A 余额查询 sub2api"));
    expect(screen.getByLabelText("A 余额查询 sub2api")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByLabelText("B 余额查询 new-api")).toHaveAttribute("aria-pressed", "true");
  });
  it("never transfers the previous panel credentials across drivers", () => {
    render(<Account id="A" config={saved("new_api")} />);
    fireEvent.change(screen.getByLabelText("A 余额查询面板访问令牌"), { target: { value: "panel-A" } });
    fireEvent.click(screen.getByLabelText("A 余额查询 AI Switch SaaS"));
    expect(screen.getByLabelText("A 余额查询 SaaS 账户安全密钥")).toHaveValue("");
  });
  it("preserves missing implementations and marks them unavailable, not off", () => {
    const config = { relay_balance: { driver_id: "missing:main:wallet", settings: { region: 2 } }, other: 1 };
    render(<Account id="A" config={config} />);
    expect(screen.getByText(/不可用.*missing:main:wallet/)).toBeVisible();
    expect(screen.getByLabelText("A 余额查询 关闭")).toHaveAttribute("aria-pressed", "false");
    for (const raw of [config, saved("other"), { relay_balance: { provider: "none", driver_id: "bad" } }]) {
      const form = relayBalanceFormFromConfig(raw);
      expect(canRefreshBalance(form)).toBe(false);
      expect(writeRelayBalanceToConfig(raw, form, null)).toEqual(raw);
    }
  });
  it("restores disabled custom fields without treating the draft as a live selection", () => {
    const draft = { provider: "custom", endpoint: "https://panel.test/usage", remaining_path: "wallet.amount" };
    const form = relayBalanceFormFromConfig({ provider_options: { version: 1, disabled_drafts: { wallet: draft } } }, provider);
    expect(form.provider).toBe("none");
    expect(canRefreshBalance(form)).toBe(false);
    expect(form.endpoint).toBe(draft.endpoint);
    expect(form.remainingPath).toBe(draft.remaining_path);
  });
  it("round-trips aliases, removes stale snapshots and scopes local status to the selected endpoint", () => {
    for (const [key, canonical] of [["sub_2_api", "sub2api"], ["ai_switch_saas", "ai-switch-saas"], ["newapi", "new_api"], ["new-api", "new_api"], ["NONE", "none"]]) {
      const form = relayBalanceFormFromConfig(saved(key));
      expect(form.provider).toBe(canonical);
      if (canonical !== "none") expect(writeRelayBalanceToConfig(saved(key), form, snapshot)).toEqual(saved(key));
    }
    const source = saved("new_api");
    const sub = relayBalanceFormFromConfig(saved("sub2api"));
    expect(writeRelayBalanceToConfig(source, sub, snapshot)).not.toHaveProperty("relay_balance_snapshot");
    const custom = { relay_balance: { provider: "custom", endpoint: "https://site.test", remaining_path: "data.amount", divisor: 100 } };
    const form = relayBalanceFormFromConfig(custom);
    expect(writeRelayBalanceToConfig(custom, { ...form, endpoint: "https://other.test" }, snapshot)).not.toHaveProperty("relay_balance_snapshot");
    expect(balanceScope({ ...source, base_url: "https://one.test" })).not.toBe(balanceScope({ ...source, base_url: "https://two.test" }));
    expect(balanceDraftChange(provider, form)).toEqual({ id: "wallet", driver: "custom", enabled: true, settings: custom.relay_balance });
    expect(balanceDraftChange(provider, relayBalanceFormFromConfig({}))).toBeUndefined();
  });
});
