import { useEffect, useRef, useState } from "react";
import { modelsFromProviderOutput } from "../../lib/accountFetchedModels";
import {
  accountProviderConsent, cancelAccountProviderFeature, grantAccountProviderFeature,
  revokeAccountProviderFeature, runAccountProviderFeature,
} from "../../lib/api/client";
import type {
  FetchedRouteModel, ProviderConsent, ProviderFeature, ProviderTaskResult, RegisteredProvider, RelayBalanceSnapshot,
} from "../../lib/api/types";
import { useI18n } from "../../lib/i18n";

type Props = {
  provider: RegisteredProvider;
  accountId: string;
  name: string;
  config: Record<string, unknown>;
  changes: Record<string, boolean>;
  dirty: boolean;
  onChange: (id: string, enabled: boolean) => void;
  onModels: (models: FetchedRouteModel[]) => void;
  onBalance: (snapshot: RelayBalanceSnapshot) => void;
};

type Callback = Exclude<ProviderFeature, { kind: "pipeline" }>;
const button = "min-h-8 rounded-lg border border-current px-2 text-xs font-semibold disabled:opacity-50";

export function ProviderTasks(props: Props) {
  const { t } = useI18n();
  const { provider, accountId, config, changes, dirty } = props;
  const options = config.provider_options as { version?: number; features?: Record<string, { enabled?: boolean }> } | undefined;
  const driver = (config.relay_balance as { driver_id?: string } | undefined)?.driver_id;
  const features = provider.features.filter((f): f is Callback => f.kind !== "pipeline" && !!f.handler &&
    (f.kind !== "balance" || driver === `${provider.id}:${f.id}`));
  if (!provider.available || !features.length) return null;
  return <section className="pipeline-settings min-w-0 rounded-xl p-3 text-xs">
    <h3 className="break-words font-semibold">{t("account.task.title", { name: props.name })}</h3>
    {features.map(feature => {
      const saved = feature.kind === "balance" || (options?.version === 1 && options.features?.[feature.id]?.enabled === true);
      const enabled = Object.prototype.hasOwnProperty.call(changes, feature.id) ? changes[feature.id] : saved;
      const label = feature.label || feature.id;
      return <div className="mt-3 grid min-w-0 gap-2 border-t border-stone-200 pt-2" key={feature.id}>
        <label className="flex flex-wrap items-center gap-2 font-semibold">
          {feature.kind !== "balance" && <input type="checkbox" role="switch" checked={enabled}
            aria-label={t("account.task.enable", { feature: label })}
            onChange={event => props.onChange(feature.id, event.currentTarget.checked)} />}
          {label} · {t(`account.task.${feature.kind}`)}
        </label>
        {feature.help && <p className="break-words">{feature.help}</p>}
        {feature.kind === "action" && <p className="font-medium text-amber-700 dark:text-amber-300">{t("account.task.risk")}</p>}
        {enabled !== saved || (dirty && saved) ? <p>{t("account.task.save")}</p> : enabled &&
          <TaskControls {...props} key={`${accountId}:${provider.id}:${feature.id}`} feature={feature} />}
      </div>;
    })}
  </section>;
}

function TaskControls({ accountId, name, feature, provider, onModels, onBalance }: Props & { feature: Callback }) {
  const { t } = useI18n();
  const [consent, setConsent] = useState<ProviderConsent>();
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [running, setRunning] = useState<string>();
  const [answer, setAnswer] = useState<ProviderTaskResult>();
  const [selected, setSelected] = useState<string[]>([]);
  const [adopted, setAdopted] = useState(false);
  const generation = useRef(0);
  const active = useRef<string>();
  const id = feature.id;
  const inspect = async () => {
    const token = ++generation.current;
    setFailed(false);
    try {
      const review = await accountProviderConsent(accountId, id);
      if (token !== generation.current) return;
      if (review.feature_id !== `${provider.id}:${id}`) throw new Error();
      setConsent(review);
    } catch {
      if (token === generation.current) { setFailed(true); setConsent(undefined); }
    }
  };
  useEffect(() => {
    void inspect();
    // Changing cards invalidates both pending permission reviews and results.
    // Closing a card cannot undo a dispatched action; do not automatically retry.
    return () => { generation.current++; };
  }, [accountId, id, provider.id]);

  const destinations = consent?.requests.map(r => `${r.method} ${r.origin}${r.path} · ${r.auth}`) ?? [];
  const confirm = (title: string) => window.confirm([title, `${name} (${accountId}) · ${provider.label} · ${feature.label || id}`,
    ...destinations, feature.kind === "action" ? t("account.task.risk") : ""].join("\n"));
  const permission = async (revoke: boolean) => {
    if (!revoke && (!consent || !confirm(t("account.task.confirm", { name })))) return;
    const token = ++generation.current;
    setBusy(true);
    try {
      if (revoke) await revokeAccountProviderFeature(accountId, id);
      else await grantAccountProviderFeature(accountId, id, consent!.revision);
      if (token !== generation.current) return;
      setAnswer(undefined);
      await inspect();
    } catch {
      if (token === generation.current) { setFailed(true); setConsent(undefined); }
    } finally { setBusy(false); }
  };
  const run = async () => {
    if (active.current || !consent?.granted || busy) return;
    if (feature.kind === "action" && !confirm(t("account.task.action"))) return;
    const request = crypto.randomUUID();
    const token = ++generation.current;
    active.current = request;
    setRunning(request);
    setAnswer(undefined);
    setAdopted(false);
    try {
      const response = await runAccountProviderFeature({ credential_id: accountId, feature_id: id, request_id: request });
      if (token !== generation.current || response.request_id !== request) return;
      setAnswer(response);
      if (response.status === "completed" && response.result?.kind === feature.kind) {
        if (response.result.kind === "balance") onBalance(response.result.value);
        if (response.result.kind === "models") setSelected(modelsFromProviderOutput(response.result).map(m => m.id));
      }
      if (response.status === "stale" || response.error_code === "provider.grant_required") await inspect();
    } catch {
      if (token === generation.current) setAnswer({ request_id: request, status: feature.kind === "action" ? "unknown" : "failed" });
    } finally { active.current = undefined; setRunning(undefined); }
  };
  if (!consent) return failed ? <div role="alert" className="flex flex-wrap items-center gap-2">
    {t("account.task.unavailable")}
    <button className={button} type="button" onClick={inspect}>{t("account.task.check")}</button>
    <button className={button} type="button" disabled={busy} onClick={() => permission(true)}>{t("account.task.revoke")}</button>
  </div> : <p role="status">…</p>;
  const output = answer?.status === "completed" && answer.result?.kind === feature.kind ? answer.result : null;
  const models = modelsFromProviderOutput(output);
  const diagnostic = answer ?? consent.last;
  return <>
    <p>{t("account.task.review")}</p>
    {consent.requests.map((r, index) => <div key={r.id} className="min-w-0 break-all">
      <code>{destinations[index]}</code>
      <p className="text-[var(--pipeline-muted)]">{t("account.task.read")} · {r.response_fields.join(", ")}</p>
    </div>)}
    <div className="flex flex-wrap items-center gap-2">
      <button className={button} disabled={busy} type="button" onClick={() => permission(consent.granted)}>
        {t(consent.granted ? "account.task.revoke" : "account.task.grant")}
      </button>
      {running ? <button className={button} type="button" onClick={() => void cancelAccountProviderFeature(running).catch(() => setFailed(true))}>
        {t("account.task.cancel")}
      </button> : consent.granted && <button className={button} type="button" disabled={busy} onClick={run}>{t(`account.task.${feature.kind}`)}</button>}
    </div>
    {failed && <p role="alert">{t("account.task.failed")}</p>}
    {!running && diagnostic && <p role="status" className="break-words">
      {t(`account.task.${output?.kind === "action" ? output.value.status : diagnostic.status}`)}
      {diagnostic.error_code && ` · ${diagnostic.error_code}`}
      {"checked_at" in diagnostic && ` · ${new Date(diagnostic.checked_at).toLocaleString()}`}
    </p>}
    {output?.kind === "usage" && <p>{output.value.metric} · {output.value.value} {output.value.unit} · {output.value.scope}<br/>
      {output.value.start} – {output.value.end}</p>}
    {output?.kind === "balance" && <p>{output.value.account_level && `${t("account.task.shared")} · `}
      {output.value.unlimited ? t("account.task.none") : `${output.value.remaining} ${output.value.unit}`} · {output.value.checked_at}</p>}
    {models.length > 0 && <>
      <div className="grid max-h-48 gap-1 overflow-auto">
        {models.map(model => <label key={model.id} className="flex items-center gap-2 break-all">
          <input type="checkbox" checked={selected.includes(model.id)} onChange={e => {
            setAdopted(false);
            setSelected(e.target.checked ? [...selected, model.id] : selected.filter(m => m !== model.id));
          }} />{model.id}
        </label>)}
      </div>
      <button className={button} type="button" disabled={!selected.length} onClick={() => {
        onModels(models.filter(m => selected.includes(m.id))); setAdopted(true);
      }}>{t("account.task.adopt")}</button>
      {adopted && <p role="status">{t("account.task.adopted")}</p>}
    </>}
  </>;
}
