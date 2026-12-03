import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SaasNavigationItem } from "../src/saas/NavigationItem";
import { adminCall } from "../src/saas/api";
import { SaasFeatureProvider, useSaasFeature } from "../src/saas/integration";

vi.mock("../src/saas/api", () => ({ adminCall: vi.fn() }));

function NavigationHarness({ activeScreen, onNavigate }: { activeScreen: string; onNavigate: (screen: string) => void }) {
  const { refresh } = useSaasFeature();
  useEffect(() => { void refresh(); }, [refresh]);
  return <SaasNavigationItem activeScreen={activeScreen} collapsed={false} onNavigate={onNavigate} />;
}

describe("SaaS navigation extension", () => {
  beforeEach(() => vi.resetAllMocks());

  it("hides only the SaaS entry when the SaaS feature is disabled", async () => {
    vi.mocked(adminCall).mockResolvedValue({ enabled: false } as never);
    render(<SaasFeatureProvider><NavigationHarness activeScreen="Dashboard" onNavigate={vi.fn()} /></SaasFeatureProvider>);
    await waitFor(() => expect(adminCall).toHaveBeenCalledWith("config.get"));
    expect(screen.queryByRole("button", { name: "SaaS" })).not.toBeInTheDocument();
  });

  it("navigates to SaaS and marks the current page when enabled", async () => {
    vi.mocked(adminCall).mockResolvedValue({ enabled: true } as never);
    const onNavigate = vi.fn();
    render(<SaasFeatureProvider><NavigationHarness activeScreen="SaaS" onNavigate={onNavigate} /></SaasFeatureProvider>);
    const link = await screen.findByRole("button", { name: "SaaS" });
    expect(link).toHaveAttribute("aria-current", "page");
    await userEvent.click(link);
    expect(onNavigate).toHaveBeenCalledWith("SaaS");
  });
});
