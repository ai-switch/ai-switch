import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState, type ChangeEvent, type CSSProperties } from "react";
import { AlertTriangle, ArrowLeft, ArrowRightLeft, FlaskConical, HelpCircle, Network, Pause, Play, RefreshCw, Server, SlidersHorizontal } from "lucide-react";
import { AgentLogo } from "../components/brand/AgentLogo";
import { AiSwitchLogo } from "../components/brand/AiSwitchLogo";
import { TrafficDialog } from "../components/traffic/TrafficDialog";
import { TrafficSimulationRate, TrafficSimulationSettings } from "../components/traffic/TrafficSimulationSettings";
import { TrafficSimulationSoundControls } from "../components/traffic/TrafficSimulationSoundControls";
import { TrafficSimulationPacket } from "../components/traffic/TrafficSimulationPacket";
import {
  getRouteProxyPoolMemberIds, getRouteProxyStatus, getTrafficReplayEvents, listConfigWriteClients,
  listPlatformCapabilities, listRouteProxyAccountSummaries,
} from "../lib/api/client";
import { agentClientInfo } from "../lib/agentClients";
import { useI18n } from "../lib/i18n";
import type { RecordedCharge, RouteProxyAccountBalance, TrafficReplayEvent } from "../lib/api/types";
import { buildTrafficModel, type TrafficCatalog, type TrafficClient } from "../lib/trafficState";
import { toOtReplayEvent } from "../lib/trafficReplayAdapter";
import { buildTrafficReplayCatalog, buildTrafficReplaySchedule, getRecordedCharge, loadTrafficReplayEvents, toReplayAttempt, type TrafficReplaySpeed } from "../lib/trafficReplay";
import { buildTrafficViewport, trafficRowLimit, type TrafficSelection } from "../lib/trafficLayout";
import { useTrafficActivity } from "../lib/useTrafficActivity";
import { useTrafficGeometry } from "../lib/useTrafficGeometry";
import { useTrafficSimulation } from "../lib/useTrafficSimulation";
import "./TrafficScreen.css";

async function loadTrafficCatalog(): Promise<TrafficCatalog & { warnings: string[] }> {
  const platforms = (await listPlatformCapabilities())
    .filter((row) => row.operations.generic_api_routing.availability !== "unavailable");
  const [memberIds, summaries] = await Promise.all([
    getRouteProxyPoolMemberIds(), listRouteProxyAccountSummaries("codex"),
  ]);
  const members = new Set(memberIds);
  const results = await Promise.allSettled(platforms.map(async ({ platform }) => ({
    platform, clients: await listConfigWriteClients(platform),
  })));
  const clients = new Map<string, TrafficClient>();
  const accounts = new Map(summaries.filter((row) => members.has(row.id)).map((row) => [row.id, row]));
  const warnings: string[] = [];
  results.forEach((result, index) => {
    if (result.status === "rejected") {
      warnings.push(`${platforms[index].display_name}: ${String(result.reason)}`);
      return;
    }
    const catalog = result.value;
    for (const client of catalog.clients) {
      const current = clients.get(client.client_key);
      if (current) {
        if (!current.platforms.includes(catalog.platform)) current.platforms.push(catalog.platform);
        if (client.file_status === "managed") current.file_status = "managed";
      } else {
        clients.set(client.client_key, {
          client_key: client.client_key, display_name: client.display_name,
          platforms: [catalog.platform], file_status: client.file_status,
        });
      }
    }
  });
  return { clients: [...clients.values()], accounts: [...accounts.values()], account_summaries: summaries, warnings };
}

function TrafficAccountBalanceBadge({ balance, depleted = false }: { balance?: RouteProxyAccountBalance | null; depleted?: boolean }) {
  const { t } = useI18n();
  if (!balance) return null;
  let amount: string;
  if (balance.unlimited) {
    amount = t("traffic.unlimitedBalance");
  } else {
    if (typeof balance.remaining !== "number" || !Number.isFinite(balance.remaining)) return null;
    const value = Math.abs(balance.remaining) >= 1000 ? balance.remaining.toFixed(0) : balance.remaining.toFixed(2);
    const unit = balance.unit?.trim() || "USD";
    amount = unit === "USD" ? `$${value}` : `${value} ${unit}`;
  }
  const amountLabel = balance.unlimited ? t("traffic.unlimitedBalance") : t("traffic.balance", { amount });
  const label = balance.account_level ? `${t("traffic.accountLevel")} · ${amountLabel}` : amountLabel;
  return <span className={`traffic-account-balance ${depleted ? "traffic-balance-depleted" : ""}`} data-testid="traffic-account-balance"
    title={depleted ? `${label} · ${t("traffic.simulationAccountDepleted")}` : label} aria-label={depleted ? `${label} · ${t("traffic.simulationAccountDepleted")}` : undefined}>
    {label}
  </span>;
}

function localDateTimeInput(date: Date): string {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

function formatRecordedCharge(charge: RecordedCharge): string {
  const currency = charge.currency === "usd" ? "USD" : "CNY";
  return new Intl.NumberFormat(undefined, {
    style: "currency", currency, minimumFractionDigits: 2, maximumFractionDigits: 6,
  }).format(charge.amount_micros / 1_000_000);
}

type TrafficMode = "live" | "replay";
type LiveChargeAnimation = { key: string; account_id: string; account_name: string; platform: string; charge: RecordedCharge };
const LIVE_CHARGE_MS = 1700;
function isValidRecordedCharge(charge: RecordedCharge | null | undefined): charge is RecordedCharge {
  return Boolean(charge && (charge.currency === "usd" || charge.currency === "cny")
    && Number.isSafeInteger(charge.amount_micros) && charge.amount_micros > 0);
}

function FlowPath({ d, color, delay = 0, pair, muted }: {
  d: string; color: string; delay?: number; pair?: string; muted: boolean;
}) {
  return (
    <g data-active-pair={pair} data-link-state="active" className={`traffic-active-path ${muted ? "traffic-flow-muted" : ""}`} style={{ color }}>
      <path d={d} />
      <circle className="traffic-dot" r="2.6" style={{ offsetPath: `path("${d}")`, animationDelay: `${delay}s` }} />
      <circle className="traffic-dot traffic-dot-secondary" r="1.8" style={{ offsetPath: `path("${d}")`, animationDelay: `${delay - 1.4}s` }} />
    </g>
  );
}

export function TrafficScreen({ onBack }: { onBack?: () => void }) {
  const { t } = useI18n();
  const catalog = useQuery({ queryKey: ["traffic-catalog"], queryFn: loadTrafficCatalog, staleTime: 0, refetchOnMount: "always" });
  const status = useQuery({
    queryKey: ["route-proxy-status"], queryFn: getRouteProxyStatus,
    refetchInterval: 5000, refetchIntervalInBackground: false,
  });
  const [mode, setMode] = useState<TrafficMode>("live");
  const activity = useTrafficActivity(mode === "live");
  const [visible, setVisible] = useState(() => document.visibilityState !== "hidden");
  const demoAccountName = useMemo(() => (number: number) => t("traffic.demoAccount", { number }), [t]);
  const simulationControl = useTrafficSimulation(catalog.data, demoAccountName);
  const [selection, setSelection] = useState<TrafficSelection>(null);
  const [dialog, setDialog] = useState<"clients" | "accounts" | "help" | "error" | "simulation" | null>(null);
  const helpRef = useRef<HTMLButtonElement>(null);
  const simulationSettingsRef = useRef<HTMLButtonElement>(null);
  const [boardHeight, setBoardHeight] = useState(0);
  const now = Date.now();
  const [replaySince, setReplaySince] = useState(() => localDateTimeInput(new Date(now - 60 * 60 * 1000)));
  const [replayUntil, setReplayUntil] = useState(() => localDateTimeInput(new Date(now)));
  const [replayEvents, setReplayEvents] = useState<TrafficReplayEvent[] | null>(null);
  const [replayLoading, setReplayLoading] = useState(false);
  const [replayProgress, setReplayProgress] = useState(0);
  const [replayError, setReplayError] = useState<string | null>(null);
  const [replaySpeed, setReplaySpeed] = useState<TrafficReplaySpeed>(1);
  const [replayIndex, setReplayIndex] = useState(-1);
  const [replayPlaying, setReplayPlaying] = useState(false);
  const replayGeneration = useRef(0);
  const [chargeAnimations, setChargeAnimations] = useState<LiveChargeAnimation[]>([]);
  const chargeTimers = useRef(new Map<string, number>());
  const seenLiveChargeKeys = useRef(new Set<string>());
  const simulating = simulationControl.running && mode === "live";
  const simulation = simulating ? simulationControl.display : null;
  const replayCatalog = useMemo(() => buildTrafficReplayCatalog(replayEvents ?? []), [replayEvents]);
  const replaySchedule = useMemo(() => buildTrafficReplaySchedule(replayEvents ?? [], replaySpeed), [replayEvents, replaySpeed]);
  const replayRangeValid = Number.isFinite(new Date(replaySince).getTime())
    && Number.isFinite(new Date(replayUntil).getTime())
    && new Date(replaySince).getTime() < new Date(replayUntil).getTime();
  const cancelReplayLoad = () => {
    replayGeneration.current += 1;
    setReplayLoading(false);
  };
  const loadReplay = async () => {
    if (!replayRangeValid) {
      setReplayError(t("traffic.replayInvalidRange"));
      return;
    }
    const generation = ++replayGeneration.current;
    const since = new Date(replaySince).toISOString();
    const until = new Date(replayUntil).toISOString();
    setReplayLoading(true);
    setReplayProgress(0);
    setReplayError(null);
    setReplayEvents(null);
    setReplayIndex(-1);
    setReplayPlaying(false);
    try {
      const result = await loadTrafficReplayEvents(({ since, until, cursor, limit }) => getTrafficReplayEvents(since, until, cursor, limit), since, until,
        (count) => { if (generation === replayGeneration.current) setReplayProgress(count); },
        () => generation !== replayGeneration.current);
      if (generation === replayGeneration.current && result.status === "complete") setReplayEvents(result.events);
    } catch (reason) {
      if (generation === replayGeneration.current) setReplayError(t("traffic.replayLoadFailed"));
    } finally {
      if (generation === replayGeneration.current) setReplayLoading(false);
    }
  };
  const changeReplayRange = (setter: (value: string) => void) => (event: ChangeEvent<HTMLInputElement>) => {
    cancelReplayLoad();
    setter(event.currentTarget.value);
    setReplayEvents(null);
    setReplayIndex(-1);
    setReplayPlaying(false);
    setReplayError(null);
  };
  const enterLiveMode = () => {
    cancelReplayLoad();
    setReplayPlaying(false);
    setReplayError(null);
    setMode("live");
    setReplayIndex(-1);
    setDialog(null);
    setSelection(null);
  };
  const enterReplayMode = () => {
    simulationControl.stop();
    setReplayPlaying(false);
    setMode("replay");
    setDialog(null);
    setSelection(null);
  };
  const playReplay = () => {
    if (!replayEvents?.length) return;
    if (replayIndex >= replaySchedule.length - 1) setReplayIndex(-1);
    setReplayPlaying(true);
  };

  useEffect(() => {
    if (!replayPlaying || mode !== "replay") return;
    if (replayIndex < 0) { setReplayIndex(0); return; }
    if (replayIndex >= replaySchedule.length - 1) { setReplayPlaying(false); return; }
    const timer = window.setTimeout(() => setReplayIndex((index) => index + 1), replaySchedule[replayIndex + 1]?.delay_ms ?? 0);
    return () => window.clearTimeout(timer);
  }, [mode, replayIndex, replayPlaying, replaySchedule]);

  useEffect(() => {
    const visibility = () => {
      const next = document.visibilityState !== "hidden";
      setVisible(next);
      if (!next) {
        replayGeneration.current += 1;
        setReplayLoading(false);
        setReplayPlaying(false);
      }
    };
    document.addEventListener("visibilitychange", visibility);
    return () => { document.removeEventListener("visibilitychange", visibility); replayGeneration.current += 1; };
  }, []);

  useEffect(() => {
    if (mode === "live" && !simulating && visible) return;
    setChargeAnimations([]);
    for (const timer of chargeTimers.current.values()) window.clearTimeout(timer);
    chargeTimers.current.clear();
  }, [mode, simulating, visible]);

  useEffect(() => {
    for (const { event, receivedAt } of activity.recentFinishes) {
      const key = `${event.epoch}:${event.sequence}`;
      if (seenLiveChargeKeys.current.has(key)) continue;
      seenLiveChargeKeys.current.add(key);
      if (seenLiveChargeKeys.current.size > 256) seenLiveChargeKeys.current.delete(seenLiveChargeKeys.current.values().next().value!);
      const remaining = LIVE_CHARGE_MS - (Date.now() - receivedAt);
      if (mode !== "live" || simulating || !visible || document.visibilityState === "hidden"
        || remaining <= 0 || !isValidRecordedCharge(event.charge)) continue;
      const animation: LiveChargeAnimation = { key, account_id: event.attempt.credential_id,
        account_name: event.attempt.credential_name, platform: event.attempt.platform, charge: event.charge };
      if (chargeTimers.current.size >= 32) {
        const oldest = chargeTimers.current.keys().next().value!;
        window.clearTimeout(chargeTimers.current.get(oldest));
        chargeTimers.current.delete(oldest);
      }
      setChargeAnimations((rows) => [...rows.filter((row) => row.key !== key), animation].slice(-32));
      chargeTimers.current.set(key, window.setTimeout(() => {
        setChargeAnimations((rows) => rows.filter((row) => row.key !== key));
        chargeTimers.current.delete(key);
      }, remaining));
    }
  }, [activity.recentFinishes, mode, simulating, visible]);
  useEffect(() => () => {
    for (const timer of chargeTimers.current.values()) window.clearTimeout(timer);
    chargeTimers.current.clear();
  }, []);

  const currentReplayEvent = replayIndex >= 0 ? replaySchedule[replayIndex]?.event ?? null : null;
  const currentReplayDetails = currentReplayEvent ? toOtReplayEvent(currentReplayEvent) : null;
  const activeAttempts = useMemo(() => mode === "replay"
    ? (currentReplayEvent ? [toReplayAttempt(currentReplayEvent)] : [])
    : simulation?.active ?? activity.snapshot?.active ?? [],
  [mode, currentReplayEvent, simulation, activity.snapshot]);
  const confirmed = mode === "replay" ? replayEvents !== null : simulating || (activity.snapshot !== null && !activity.error);
  const modelCatalog = mode === "live"
    ? simulation?.catalog ?? catalog.data ?? { clients: [], accounts: [] }
    : replayCatalog;
  const chargeCatalog = useMemo(() => {
    if (mode !== "live" || simulating || chargeAnimations.length === 0) return modelCatalog;
    const accounts = new Map(modelCatalog.accounts.map((row) => [row.id, row]));
    for (const row of chargeAnimations) {
      if (!accounts.has(row.account_id)) accounts.set(row.account_id, {
        id: row.account_id, platform: row.platform, display_name: row.account_name || row.account_id,
        route_priority: 0, kind: "api", status: "ok", max_concurrency: 0, active_request_count: 0,
      });
    }
    return { ...modelCatalog, accounts: [...accounts.values()] };
  }, [modelCatalog, mode, simulating, chargeAnimations]);
  const simulationParticipants = simulating ? simulationControl.session?.accountIds : undefined;
  const model = useMemo(() => {
    const current = buildTrafficModel(chargeCatalog, activeAttempts);
    if (!simulationParticipants) return current;
    const order = new Map(chargeCatalog.accounts.map((account, index) => [account.id, index]));
    const participants = new Set(simulationParticipants);
    const allAccounts = [...current.all_accounts].sort((a, b) => Number(participants.has(b.id)) - Number(participants.has(a.id))
      || (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
    const clientOrder = new Map(chargeCatalog.clients.map((client, index) => [client.client_key, index]));
    return { ...current, all_accounts: allAccounts, accounts: allAccounts.slice(0, current.accounts.length),
      clients: [...current.clients].sort((a, b) => (clientOrder.get(a.client_key) ?? 0) - (clientOrder.get(b.client_key) ?? 0)) };
  }, [chargeCatalog, activeAttempts, simulationParticipants]);
  const ready = Boolean(status.data?.running && status.data.route_access_enabled !== false);
  const animated = visible && (mode === "replay" ? replayIndex >= 0 : simulating || (confirmed && ready));
  const selected = selection && (selection.kind === "client"
    ? model.clients.some((row) => row.client_key === selection.key)
    : model.all_accounts.some((row) => row.id === selection.key)) ? selection : null;
  useEffect(() => { if (selection && !selected) setSelection(null); }, [selection, selected]);
  const view = useMemo(() => buildTrafficViewport(model, {
    clientLimit: trafficRowLimit(boardHeight, 15), accountLimit: trafficRowLimit(boardHeight, 12),
  }, selected, mode === "live" && !simulating ? [...chargeAnimations].reverse().map((row) => row.account_id) : []),
  [model, boardHeight, selected, chargeAnimations, mode, simulating]);
  const geometry = useTrafficGeometry(view.clients.map((row) => row.client_key), view.accounts.map((row) => row.id));
  useEffect(() => { if (geometry.measured) setBoardHeight(geometry.height); }, [geometry.height, geometry.measured]);
  const error = [activity.error, catalog.error?.message, status.error?.message, replayError, ...(catalog.data?.warnings ?? [])]
    .filter(Boolean).join(" · ");
  const refresh = () => { void catalog.refetch(); void status.refetch(); activity.refresh(); };
  const choose = (kind: "client" | "account", key: string) => {
    setSelection((current) => current?.kind === kind && current.key === key ? null : { kind, key });
  };
  const reveal = (kind: "client" | "account", key: string) => { setSelection({ kind, key }); setDialog(null); };
  const related = (clientKey: string, accountId?: string) => !selected || (selected.kind === "client"
    ? selected.key === clientKey
    : accountId === selected.key || !accountId && model.edges.some((edge) => edge.client_key === clientKey && edge.credential_id === selected.key));
  const clientRelated = (key: string) => !selected || selected.kind === "client" && selected.key === key
    || selected.kind === "account" && model.edges.some((edge) => edge.client_key === key && edge.credential_id === selected.key);
  const accountRelated = (id: string) => !selected || selected.kind === "account" && selected.key === id
    || selected.kind === "client" && model.edges.some((edge) => edge.client_key === selected.key && edge.credential_id === id);
  const clientName = (key: string, name: string) => key === "unknown" ? t("traffic.unknown") : name;
  const selectionName = selected?.kind === "client"
    ? clientName(selected.key, model.clients.find((row) => row.client_key === selected.key)?.display_name ?? selected.key)
    : model.all_accounts.find((row) => row.id === selected?.key)?.display_name;
  const dialogTitle = dialog === "clients" ? t("traffic.clients") : dialog === "accounts" ? t("traffic.pool")
    : dialog === "error" ? t("traffic.errorDetails") : dialog === "simulation" ? t("traffic.simulationSettings") : t("traffic.help");

  return <section className={`traffic-screen ${mode === "replay" ? `traffic-screen-replay${currentReplayEvent ? " traffic-screen-replay-selected" : ""}` : simulating ? "traffic-screen-simulation" : ""}`} aria-label={t("traffic.title")} data-traffic-mode={mode === "replay" ? "replay" : simulating ? "simulation" : "live"}
    onKeyDown={(event) => { if (event.key === "Escape" && selected) { event.stopPropagation(); setSelection(null); } }}>
    <header className="traffic-heading">
      <div className="traffic-heading-copy"><Network size={17} aria-hidden="true" /><h1>{t(mode === "replay" ? "traffic.replayMode" : "traffic.title")}</h1>
        {simulating && <span className="traffic-simulation-notice" role="status" title={t("traffic.simulationHint")}>
          <strong>{t("traffic.simulationMode")}</strong><span className="sr-only">{t("traffic.simulationHint")}</span>
        </span>}
      </div>
      <div className="traffic-toolbar">
        {onBack && <button type="button" onClick={onBack} aria-label={t("traffic.accounts")} title={t("traffic.accounts")}><ArrowLeft size={15} /><span className="traffic-button-label">{t("traffic.accounts")}</span></button>}
        <button type="button" aria-pressed={mode === "live"} onClick={enterLiveMode}>{t("traffic.liveMode")}</button>
        <button type="button" aria-pressed={mode === "replay"} onClick={enterReplayMode}>{t("traffic.replayMode")}</button>
        {mode === "live" && <button type="button" aria-pressed={simulating} className={simulating ? "traffic-simulation-active" : undefined}
          onClick={() => { if (simulating) simulationControl.stop(); else simulationControl.start(); setSelection(null); }}
          disabled={!simulating && !simulationControl.valid} title={t("traffic.simulationHint")}>
          <FlaskConical size={14} />{t(simulating ? "traffic.stopSimulation" : "traffic.simulate")}
        </button>}
        {mode === "live" && <button ref={simulationSettingsRef} type="button" className="traffic-icon-button" aria-label={t("traffic.simulationSettings")}
          title={t("traffic.simulationSettings")} onClick={() => setDialog("simulation")}><SlidersHorizontal size={15} /></button>}
        {mode === "live" && <button type="button" onClick={refresh} aria-label={t("traffic.refresh")} title={t("traffic.refresh")} className="traffic-icon-button">
          <RefreshCw size={15} className={catalog.isFetching ? "traffic-refreshing" : undefined} />
        </button>}
        <button ref={helpRef} type="button" onClick={() => setDialog("help")} aria-label={t("traffic.help")} title={t("traffic.help")} className="traffic-icon-button"><HelpCircle size={15} /></button>
        {error && <button type="button" onClick={() => setDialog("error")} className="traffic-error" role="alert" aria-label={t("traffic.viewError")} title={error}>
          <AlertTriangle size={15} /><span className="sr-only">{error}</span>
        </button>}
      </div>
    </header>

    {simulating && <div className="traffic-simulation-controls" aria-label={t("traffic.simulationControls")}>
      <span>{t("traffic.simulationParticipants", { count: simulationControl.accountIds.length })}</span>
      <TrafficSimulationRate value={simulationControl.draft.requestsPerSecond} onChange={(value) => simulationControl.changeDraft("requestsPerSecond", value)} />
      <TrafficSimulationSoundControls audio={simulationControl.sound} />
      <button type="button" onClick={simulationControl.reset}><RefreshCw size={12} />{t("traffic.simulationReset")}</button>
      {simulationControl.depleted && <strong className="traffic-simulation-depleted">{t("traffic.simulationDepleted")}</strong>}
    </div>}

    {mode === "replay" && <div className="traffic-replay-controls" aria-label={t("traffic.replayControls")}>
      <label>{t("traffic.replayStart")}<input type="datetime-local" aria-label={t("traffic.replayStart")} value={replaySince} onChange={changeReplayRange(setReplaySince)} /></label>
      <label>{t("traffic.replayEnd")}<input type="datetime-local" aria-label={t("traffic.replayEnd")} value={replayUntil} onChange={changeReplayRange(setReplayUntil)} /></label>
      {replayLoading
        ? <button type="button" onClick={cancelReplayLoad}>{t("traffic.cancelLoad")}</button>
        : <button type="button" onClick={() => void loadReplay()} disabled={!replayRangeValid}>{t("traffic.loadHistory")}</button>}
      <button type="button" aria-label={replayPlaying ? t("traffic.pause") : t("traffic.play")} onClick={replayPlaying ? () => setReplayPlaying(false) : playReplay}
        disabled={replayLoading || !replayEvents?.length}>{replayPlaying ? <Pause size={13} /> : <Play size={13} />}{t(replayPlaying ? "traffic.pause" : "traffic.play")}</button>
      <button type="button" aria-label={t("traffic.replayStop")} disabled={replayLoading || !replayEvents?.length} onClick={() => { setReplayPlaying(false); setReplayIndex(-1); }}>{t("traffic.replayStop")}</button>
      <input className="traffic-replay-seek" type="range" aria-label={t("traffic.replayPosition")} min={0} max={Math.max(0, replaySchedule.length - 1)} value={Math.max(0, replayIndex)}
        disabled={!replayEvents?.length} onChange={(event) => { setReplayPlaying(false); setReplayIndex(Number(event.currentTarget.value)); }} />
      <select aria-label={t("traffic.replaySpeed")} value={replaySpeed} onChange={(event) => setReplaySpeed(Number(event.currentTarget.value) as TrafficReplaySpeed)}>
        {[0.5, 1, 2, 4].map((speed) => <option key={speed} value={speed}>{speed}×</option>)}
      </select>
      <span className="traffic-replay-status" role="status">
        {replayLoading ? t("traffic.replayLoading", { count: replayProgress })
          : replayError ? replayError
            : !replayRangeValid ? t("traffic.replayInvalidRange")
              : replayEvents === null ? t("traffic.replayChooseRange")
              : replayEvents.length === 0 ? t("traffic.replayEmpty")
                : `${Math.max(0, replayIndex + 1)} / ${replayEvents.length}${currentReplayEvent ? ` · ${new Date(currentReplayEvent.created_at).toLocaleString()}` : ""}`}
      </span>
    </div>}

    {mode === "replay" && currentReplayDetails && <dl data-testid="traffic-replay-metadata" className="traffic-replay-metadata">
      <div><dt>{t("traffic.replayModel")}</dt><dd>{currentReplayDetails.upstream_model ?? currentReplayDetails.requested_model ?? t("traffic.notRecorded")}</dd></div>
      <div><dt>{t("traffic.replayClient")}</dt><dd>{currentReplayDetails.client_key ? agentClientInfo(currentReplayDetails.client_key).label : t("traffic.notRecorded")}</dd></div>
      <div><dt>{t("traffic.replayPlatform")}</dt><dd>{currentReplayDetails.platform === "unknown" ? t("traffic.notRecorded") : currentReplayDetails.platform}</dd></div>
      <div><dt>{t("traffic.replayOutcome")}</dt><dd>{currentReplayDetails.success === 1 ? t("traffic.replaySuccess") : currentReplayDetails.success === 0 ? t("traffic.replayFailed") : t("traffic.notRecorded")}</dd></div>
      <div><dt>{t("traffic.replayAttempts")}</dt><dd>{currentReplayDetails.attempt == null ? t("traffic.notRecorded") : currentReplayDetails.attempt}</dd></div>
      <div><dt>{t("traffic.replayDuration")}</dt><dd>{currentReplayDetails.duration_ms == null ? t("traffic.notRecorded") : `${currentReplayDetails.duration_ms} ms`}</dd></div>
      <div><dt>{t("traffic.replayCharge")}</dt><dd>{currentReplayDetails.charge ? formatRecordedCharge(currentReplayDetails.charge) : t("traffic.notRecorded")}</dd></div>
    </dl>}
    <div className="traffic-network" ref={geometry.boardRef}>
      <svg className="traffic-links" viewBox={`0 0 ${geometry.width} ${geometry.height}`} aria-hidden="true">
        {view.clients.map((row) => geometry.clientPaths.has(row.client_key) && <path key={`idle-client:${row.client_key}`} className="traffic-idle-path" data-link-state="idle" d={geometry.clientPaths.get(row.client_key)} />)}
        {view.accounts.map((row) => geometry.accountPaths.has(row.id) && <path key={`idle-account:${row.id}`} className="traffic-idle-path" data-link-state="idle" d={geometry.accountPaths.get(row.id)} />)}
        {animated && !simulating && view.clients.map((row, index) => row.active_count > 0 && geometry.clientPaths.has(row.client_key)
          && <FlowPath key={`flow-client:${row.client_key}`} d={geometry.clientPaths.get(row.client_key)!} color={agentClientInfo(row.client_key).color} delay={-index * .23} muted={!related(row.client_key)} />)}
        {animated && !simulating && view.edges.map((edge, index) => geometry.accountPaths.has(edge.credential_id)
          && <FlowPath key={JSON.stringify([edge.client_key, edge.credential_id])} d={geometry.accountPaths.get(edge.credential_id)!}
            color={agentClientInfo(edge.client_key).color} delay={-index * .29} pair={`${edge.client_key}:${edge.credential_id}`} muted={!related(edge.client_key, edge.credential_id)} />)}
        {simulating && simulationControl.session?.pending.map((request) => {
          const clientPath = geometry.clientPaths.get(request.client_key);
          const accountPath = geometry.accountPaths.get(request.credential_id);
          return clientPath && accountPath ? <TrafficSimulationPacket key={request.request_id} request={request}
            elapsedMs={simulationControl.session!.elapsedMs} clientPath={clientPath} accountPath={accountPath}
            color={agentClientInfo(request.client_key).color} muted={!related(request.client_key, request.credential_id)} amount={formatRecordedCharge(request.charge)} /> : null;
        })}
      </svg>

      <div className="traffic-column traffic-client-column">
        <div className="traffic-column-title"><span>{t("traffic.clients")}</span>
          {view.hidden_clients > 0 ? <button type="button" aria-label={t("traffic.viewClients", { count: model.clients.length })} onClick={() => setDialog("clients")}>＋{view.hidden_clients}</button> : <small>{model.clients.length}</small>}
        </div>
        <div className="traffic-node-list" style={{ gridTemplateRows: `repeat(${view.clients.length || 1}, minmax(0, 1fr))` }}>
          {view.clients.map((client) => <button key={client.client_key} type="button" data-testid="traffic-client"
            ref={(node) => { if (node) geometry.clientRefs.current.set(client.client_key, node); else geometry.clientRefs.current.delete(client.client_key); }}
            className={`traffic-node traffic-client ${animated && client.active_count > 0 ? "traffic-node-active" : ""} ${clientRelated(client.client_key) ? "" : "traffic-node-muted"}`}
            style={{ "--client-color": agentClientInfo(client.client_key).color } as CSSProperties}
            aria-label={clientName(client.client_key, client.display_name)} aria-pressed={selected?.kind === "client" && selected.key === client.client_key}
            title={`${client.display_name} · ${confirmed ? t("traffic.activeRequests", { count: client.active_count }) : t("traffic.syncing")}`}
            onClick={() => choose("client", client.client_key)}>
            <AgentLogo clientKey={client.client_key} className="traffic-client-logo" />
            <strong className="traffic-node-name">{clientName(client.client_key, client.display_name)}</strong>
            <span className="traffic-count">{confirmed ? client.active_count : "—"}</span><i className="traffic-port" />
          </button>)}
        </div>
        {confirmed && view.hidden_busy_clients > 0 && <button className="traffic-hidden-busy" type="button" onClick={() => setDialog("clients")}>{t("traffic.hiddenBusy", { count: view.hidden_busy_clients })}</button>}
      </div>

      <div className="traffic-center">
        <span className="traffic-center-title">{t("traffic.gateway")}</span>
        <div className={`traffic-hub ${animated && model.total_attempts > 0 ? "traffic-hub-active" : ""}`} ref={geometry.hubRef}>
          <AiSwitchLogo className="traffic-hub-logo" /><h2>AI Switch</h2>
          <div className="traffic-hub-count"><ArrowRightLeft size={12} />{confirmed ? model.total_attempts : "—"}<small>{t(mode === "replay" ? "traffic.replayEvent" : simulating ? "traffic.simulationMode" : "traffic.inFlight")}</small></div>
          <div className={`traffic-hub-status ${ready ? "traffic-online" : "traffic-offline"}`}><i />{status.isPending ? t("traffic.syncing") : ready ? t("traffic.online") : t("traffic.stopped")}</div>
        </div>
        <div className="traffic-selection-note">{selected ? <><span>{t("traffic.selectionHint", { name: selectionName ?? selected.key })}</span><button type="button" onClick={() => setSelection(null)}>{t("traffic.clearSelection")}</button></> : t("traffic.nodeHint")}</div>
      </div>

      <div className="traffic-column traffic-account-column">
        <div className="traffic-column-title"><span>{t("traffic.pool")} <small className="traffic-sort-label" title={t("traffic.sorted")}>{t("traffic.sorted")}</small></span>
          {view.hidden_accounts > 0 && <button type="button" aria-label={t("traffic.viewAccounts", { count: model.all_accounts.length })} onClick={() => setDialog("accounts")}>＋{view.hidden_accounts}</button>}
        </div>
        <div className="traffic-node-list" style={{ gridTemplateRows: `repeat(${view.accounts.length || 1}, minmax(0, 1fr))` }}>
          {view.accounts.map((account) => {
            const edges = model.edges.filter((edge) => edge.credential_id === account.id);
            const activeModels = account.active_models ?? [];
            const color = edges[0] ? agentClientInfo(edges[0].client_key).color : "#64748b";
            return <button key={account.id} type="button" data-testid="traffic-account"
              ref={(node) => { if (node) geometry.accountRefs.current.set(account.id, node); else geometry.accountRefs.current.delete(account.id); }}
              className={`traffic-node traffic-account ${simulating && simulationControl.session?.balances[account.id] === 0 ? "traffic-account-depleted" : ""} ${animated && account.active_count > 0 ? "traffic-node-active" : ""} ${accountRelated(account.id) ? "" : "traffic-node-muted"}`}
              style={{ "--client-color": color } as CSSProperties} aria-label={account.display_name}
              aria-pressed={selected?.kind === "account" && selected.key === account.id} onClick={() => choose("account", account.id)}
              title={`${account.display_name} · P${account.route_priority} · ${confirmed ? t("traffic.concurrency", { count: account.active_count }) : t("traffic.syncing")} · ${account.max_concurrency > 0 ? account.max_concurrency : "∞"}`}>
              <i className="traffic-port" /><Server size={16} className="traffic-account-icon" />
              <span className="traffic-account-details"><strong className="traffic-node-name">{account.display_name}</strong>
                {!simulating && activeModels.length > 0 && <span className="traffic-account-models">{activeModels.map(({ model: modelName, count }) => <small key={modelName ?? "unknown"} data-testid="traffic-account-model" title={modelName ?? t("traffic.unknownModel")}>
                  {modelName ?? t("traffic.unknownModel")}{count > 1 ? ` ×${count}` : ""}
                </small>)}</span>}
              </span>
              {mode !== "replay" && <TrafficAccountBalanceBadge balance={account.balance} depleted={simulating && simulationControl.session?.balances[account.id] === 0} />}
              {simulating && simulationControl.session?.charges.filter((row) => row.credential_id === account.id).map((row, index) => <span
                key={row.request_id} className="traffic-charge-animation traffic-simulation-charge" data-testid="traffic-charge-animation" style={{ top: `calc(50% - ${6 + index % 3 * 10}px)` }}>−{formatRecordedCharge(row.charge)}</span>)}
              {mode === "live" && !simulating && visible && chargeAnimations.filter((row) => row.account_id === account.id).map((row) => <span
                key={row.key} className="traffic-charge-animation traffic-live-charge" data-testid="traffic-charge-animation">−{formatRecordedCharge(row.charge)}</span>)}
              {mode === "replay" && currentReplayEvent && toReplayAttempt(currentReplayEvent).credential_id === account.id && getRecordedCharge(currentReplayEvent) && <span key={`replay:${currentReplayEvent.id}:${replayIndex}`} className="traffic-charge-animation" data-testid="traffic-charge-animation">−{formatRecordedCharge(getRecordedCharge(currentReplayEvent)!)}</span>}
              <span className="traffic-account-count"><strong>{confirmed ? account.active_count : "—"}</strong><small>{account.max_concurrency > 0 ? `/ ${account.max_concurrency}` : ""}</small></span>
              {edges.length > 0 && <span className="traffic-account-clients">{edges.map((edge) => <i key={edge.client_key} style={{ background: agentClientInfo(edge.client_key).color }} title={`${agentClientInfo(edge.client_key).label} × ${edge.count}`} />)}</span>}
            </button>;
          })}
        </div>
        {confirmed && view.hidden_busy_accounts > 0 && <button className="traffic-hidden-busy" type="button" onClick={() => setDialog("accounts")}>{t("traffic.hiddenBusy", { count: view.hidden_busy_accounts })}</button>}
        {!catalog.isPending && view.accounts.length === 0 && <p className="traffic-empty-pool">{t("traffic.emptyPool")}</p>}
      </div>
      {catalog.isPending && !simulating && <p className="traffic-placeholder">{t("traffic.syncing")}</p>}
    </div>

    <footer className="traffic-network-footer"><div className="traffic-legend">
      <span><i className="traffic-legend-static" />{t("traffic.legendStatic")}</span>
      <span><i className="traffic-legend-active" />{t(mode === "replay" ? "traffic.replayLegend" : simulating ? "traffic.simulatedLegend" : "traffic.legendActive")}</span>
    </div><span className="traffic-account-totals">{t("traffic.accountTotals", { shown: view.accounts.length, total: model.all_accounts.length })}</span></footer>

    {dialog && <TrafficDialog title={dialogTitle} onClose={() => setDialog(null)} returnFocusRef={dialog === "simulation" ? simulationSettingsRef : helpRef}>
      {dialog === "simulation" ? <TrafficSimulationSettings accounts={simulationControl.choices.accounts} selectedIds={simulationControl.accountIds}
        draft={simulationControl.draft} sound={simulationControl.sound} running={simulating} valid={simulationControl.valid} onSelectionChange={simulationControl.setSelectedIds}
        onChange={simulationControl.changeDraft} onStart={() => { simulationControl.start(); setSelection(null); setDialog(null); }} onStop={simulationControl.stop} />
        : dialog === "help" ? <div className="traffic-help-copy"><p>{t("traffic.subtitle")}</p><p>{t("traffic.legacyHint")}</p><p>{t("traffic.hiddenExplanation")}</p><p>{t("traffic.readOnly")}</p><p>{t("traffic.simulationHint")}</p></div>
        : dialog === "error" ? <p className="traffic-error-details">{error}</p>
          : <><p className="traffic-overflow-hint">{t("traffic.hiddenExplanation")}</p><div className="traffic-overflow-list">
            {dialog === "clients" ? model.clients.map((client) => <button key={client.client_key} type="button" aria-label={clientName(client.client_key, client.display_name)} onClick={() => reveal("client", client.client_key)}>
              <AgentLogo clientKey={client.client_key} className="traffic-client-logo" /><strong>{clientName(client.client_key, client.display_name)}</strong><span>{confirmed ? client.active_count : "—"}</span>
            </button>) : model.all_accounts.map((account) => <button key={account.id} type="button" aria-label={account.display_name} onClick={() => reveal("account", account.id)}>
              <Server size={16} /><strong>{account.display_name}</strong>{mode !== "replay" && <TrafficAccountBalanceBadge balance={account.balance} depleted={simulating && simulationControl.session?.balances[account.id] === 0} />}<small>P{account.route_priority}</small><span>{confirmed ? account.active_count : "—"}{account.max_concurrency > 0 ? ` / ${account.max_concurrency}` : ""}</span>
            </button>)}
          </div></>}
    </TrafficDialog>}
  </section>;
}
