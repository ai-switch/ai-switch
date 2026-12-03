import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { adminCall } from "../src/saas/api";
import { SaasFeatureProvider, useSaasFeature } from "../src/saas/integration";

vi.mock("../src/saas/api", () => ({ adminCall: vi.fn() }));

function FeatureProbe({ loadOnMount = false }: { loadOnMount?: boolean }) {
  const { enabled, refresh } = useSaasFeature();
  useEffect(() => {
    if (loadOnMount) void refresh();
  }, [loadOnMount, refresh]);
  return (
    <div>
      <output aria-label="SaaS enabled">{String(enabled)}</output>
      <button onClick={() => void refresh()} type="button">Refresh SaaS</button>
    </div>
  );
}

describe("SaaS feature integration", () => {
  beforeEach(() => vi.resetAllMocks());

  it("loads feature state from the SaaS config without exposing the admin API to the consumer", async () => {
    vi.mocked(adminCall).mockResolvedValue({ enabled: true } as never);
    render(<SaasFeatureProvider><FeatureProbe loadOnMount /></SaasFeatureProvider>);
    expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("false");
    await waitFor(() => expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("true"));
    expect(adminCall).toHaveBeenCalledWith("config.get");
  });

  it("refreshes the feature state after SaaS configuration changes", async () => {
    vi.mocked(adminCall)
      .mockResolvedValueOnce({ enabled: false } as never)
      .mockResolvedValueOnce({ enabled: true } as never);
    render(<SaasFeatureProvider><FeatureProbe loadOnMount /></SaasFeatureProvider>);
    await waitFor(() => expect(adminCall).toHaveBeenCalledTimes(1));
    expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("false");
    await userEvent.click(screen.getByRole("button", { name: "Refresh SaaS" }));
    await waitFor(() => expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("true"));
    expect(adminCall).toHaveBeenCalledTimes(2);
  });

  it("turns an enabled feature off after the server disables SaaS", async () => {
    vi.mocked(adminCall)
      .mockResolvedValueOnce({ enabled: true } as never)
      .mockResolvedValueOnce({ enabled: false } as never);
    render(<SaasFeatureProvider><FeatureProbe loadOnMount /></SaasFeatureProvider>);

    await waitFor(() => expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("true"));
    await userEvent.click(screen.getByRole("button", { name: "Refresh SaaS" }));
    await waitFor(() => expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("false"));
    expect(adminCall).toHaveBeenCalledTimes(2);
  });

  it("fails closed when the SaaS configuration service is unavailable", async () => {
    vi.mocked(adminCall).mockRejectedValue(new Error("service unavailable"));
    render(<SaasFeatureProvider><FeatureProbe loadOnMount /></SaasFeatureProvider>);
    await waitFor(() => expect(adminCall).toHaveBeenCalledTimes(1));
    expect(screen.getByLabelText("SaaS enabled")).toHaveTextContent("false");
    expect(screen.queryByText("service unavailable")).not.toBeInTheDocument();
  });
});
