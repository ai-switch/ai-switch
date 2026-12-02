import { useI18n } from "../../lib/i18n";
import type { RouteProxyAccountSummary } from "../../lib/api/types";
import type { TrafficSimulationDraft } from "../../lib/useTrafficSimulation";

import { TrafficSimulationSoundControls, type SimulationSoundControl } from "./TrafficSimulationSoundControls";

export function TrafficSimulationRate({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useI18n();
  return <label className="traffic-simulation-rate">{t("traffic.simulationRate")}<input type="number" min="0.5" max="20" step="any"
    aria-label={t("traffic.simulationRate")} value={value} onChange={(event) => onChange(event.currentTarget.value)} /></label>;
}

export function TrafficSimulationSettings({ accounts, selectedIds, draft, running, valid, sound, onSelectionChange, onChange, onStart, onStop }: {
  sound: SimulationSoundControl;
  accounts: RouteProxyAccountSummary[]; selectedIds: string[]; draft: TrafficSimulationDraft; running: boolean; valid: boolean;
  onSelectionChange: (ids: string[]) => void; onChange: (field: keyof TrafficSimulationDraft, value: string) => void;
  onStart: () => void; onStop: () => void;
}) {
  const { t } = useI18n();
  const selected = new Set(selectedIds);
  return <form className="traffic-simulation-settings" onSubmit={(event) => { event.preventDefault(); if (valid && !running) onStart(); }}>
    <p className="traffic-simulation-hint">{t("traffic.simulationSettingsHint")}</p>
    <div className="traffic-simulation-fields">
      <label>{t("traffic.simulationInitialBalance")}<input type="number" min="0.01" max="1000000" step="0.01" disabled={running}
        aria-label={t("traffic.simulationInitialBalance")} value={draft.initialBalance} onChange={(event) => onChange("initialBalance", event.currentTarget.value)} /></label>
      <TrafficSimulationRate value={draft.requestsPerSecond} onChange={(value) => onChange("requestsPerSecond", value)} />
      <fieldset className="traffic-simulation-amount-range" disabled={running}>
        <legend>{t("traffic.simulationAmountRange")}</legend>
        <div>{(["requestAmountMin", "requestAmountMax"] as const).map((field) => <label key={field}>
          {t(field === "requestAmountMin" ? "traffic.simulationAmountMin" : "traffic.simulationAmountMax")}
          <input type="number" min="0.01" max="1000000" step="0.01"
            aria-label={t(field === "requestAmountMin" ? "traffic.simulationAmountMin" : "traffic.simulationAmountMax")}
            value={draft[field]} onChange={(event) => onChange(field, event.currentTarget.value)} />
        </label>)}</div>
      </fieldset>
    </div>
    <TrafficSimulationSoundControls audio={sound} />
    <fieldset disabled={running} className="traffic-simulation-accounts">
      <legend>{t("traffic.simulationAccounts", { selected: selected.size, total: accounts.length })}</legend>
      <div className="traffic-simulation-selection-actions">
        <button type="button" onClick={() => onSelectionChange(accounts.map((a) => a.id))}>{t("traffic.simulationSelectAll")}</button>
        <button type="button" onClick={() => onSelectionChange([])}>{t("traffic.simulationClearAccounts")}</button>
      </div>
      <div className="traffic-simulation-checklist">{accounts.map((account) => <label key={account.id}>
        <input type="checkbox" aria-label={account.display_name} checked={selected.has(account.id)} onChange={(event) => onSelectionChange(
          event.currentTarget.checked ? [...selectedIds, account.id] : selectedIds.filter((id) => id !== account.id),
        )} /><span title={account.display_name}>{account.display_name}</span><small>P{account.route_priority}</small>
      </label>)}</div>
    </fieldset>
    {!valid && <p className="traffic-simulation-validation">{t("traffic.simulationInvalidSettings")}</p>}
    {running && <p className="traffic-simulation-hint">{t("traffic.simulationStopToEdit")}</p>}
    <div className="traffic-simulation-actions">{running
      ? <button type="button" onClick={onStop}>{t("traffic.stopSimulation")}</button>
      : <button type="submit" disabled={!valid}>{t("traffic.simulationStart")}</button>}</div>
  </form>;
}
