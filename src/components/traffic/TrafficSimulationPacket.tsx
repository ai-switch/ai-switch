import type { CSSProperties } from "react";
import { SIMULATION_REQUEST_MS, type TrafficSimulationRequest } from "../../lib/trafficSimulation";

export function TrafficSimulationPacket({ request, elapsedMs, clientPath, accountPath, color, muted, amount }: {
  request: TrafficSimulationRequest; elapsedMs: number; clientPath: string; accountPath: string; color: string; muted: boolean; amount: string;
}) {
  const progress = Math.max(0, Math.min(1, (elapsedMs - request.dispatchedAt) / SIMULATION_REQUEST_MS));
  const segment = progress < 0.5 ? "client" : "account";
  const path = segment === "client" ? clientPath : accountPath;
  const style: CSSProperties = { offsetPath: `path("${path}")`, offsetDistance: `${(progress < 0.5 ? progress * 2 : (progress - 0.5) * 2) * 100}%`, offsetRotate: "0deg" };
  return <g data-active-pair={`${request.client_key}:${request.credential_id}`} data-link-state="active"
    className={`traffic-active-path traffic-simulation-path ${muted ? "traffic-flow-muted" : ""}`} style={{ color }}>
    <path d={clientPath} /><path d={accountPath} />
    {/* A new segment must not interpolate the old path's offset-distance backwards. */}
    <circle key={`dot:${segment}`} className="traffic-dot traffic-simulation-dot" r="3" style={style} />
    <text key={`amount:${segment}`} className="traffic-simulation-request-amount" data-testid="traffic-simulation-request-amount" style={style}
      textAnchor="middle" y="-9">−{amount}</text>
  </g>;
}
