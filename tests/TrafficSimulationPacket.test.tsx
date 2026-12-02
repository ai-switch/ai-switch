import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { TrafficSimulationPacket } from "../src/components/traffic/TrafficSimulationPacket";
import type { TrafficSimulationRequest } from "../src/lib/trafficSimulation";

const request: TrafficSimulationRequest = {
  request_id: "simulation-0", attempt_id: "simulation-0", client_key: "zcode", platform: "codex",
  credential_id: "account", credential_name: "Account", started_at: "1970-01-01T00:00:00Z",
  dispatchedAt: 0, settlesAt: 650, charge: { currency: "usd", amount_micros: 99_000_000 },
};
const packet = (elapsedMs: number) => <svg><TrafficSimulationPacket request={request} elapsedMs={elapsedMs}
  clientPath="M 0 0 L 100 0" accountPath="M 200 0 L 300 0" color="red" muted={false} amount="$99.00" /></svg>;

describe("simulation packet motion", () => {
  it("starts a fresh motion segment at the gateway instead of interpolating backwards on the new path", () => {
    const { container, rerender } = render(packet(250));
    const dot = container.querySelector("circle")!;
    const amount = container.querySelector("text")!;
    rerender(packet(300));
    expect(container.querySelector("circle")).toBe(dot);
    rerender(packet(350));
    expect(dot).not.toBeInTheDocument();
    expect(amount).not.toBeInTheDocument();
    expect(container.querySelector("circle")).toHaveStyle({ offsetPath: 'path("M 200 0 L 300 0")' });
    expect(container.querySelector("text")).toHaveTextContent("−$99.00");
  });
});
