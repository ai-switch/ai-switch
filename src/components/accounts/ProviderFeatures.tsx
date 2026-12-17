import { useId, useState } from "react";
import type { BuiltinPluginDescriptor, PipelineConfig, PluginConfigField, RegisteredProvider } from "../../lib/api/types";
import { describeFeatures, editFeature, featureRecipes, type FeatureEdit, type FeatureView } from "../../lib/providerFeatures";
import { useI18n } from "../../lib/i18n";
import { HeaderRulesField, UserAgentField } from "../HeaderRulesField";
import { PipelineFlowEditor } from "../PipelineFlowEditor";

type Props = {
  pipeline: PipelineConfig;
  catalog: BuiltinPluginDescriptor[];
  provider?: RegisteredProvider;
  providerMiddlewareIds?: readonly string[];
  onChange: (next: PipelineConfig) => void;
};
const groups = ["compat", "retry", "stream", "health", "extensions"] as const;

export function ProviderFeatures({ pipeline, catalog: templates, provider, providerMiddlewareIds, onChange: save }: Props) {
  const [advanced, setAdvanced] = useState(false);
  // The editor normally falls back to descriptor defaults. For V2 those
  // are creation templates only, even if a newer pack adds another field.
  const materialized = new Set(providerMiddlewareIds);
  if (provider?.pack_id) materialized.add(`pack:${provider.pack_id}`);
  const catalog = templates.map(d => materialized.has(d.id) ? {
    ...d, defaults: {}, config_fields: d.config_fields.map(field => ({ ...field, default: undefined })),
  } : d);
  const onChange = (next: PipelineConfig) => {
    // Both editors use the same per-direction insertion rule. Do not apply
    // defaults to a retained (including disabled) instance or another lane.
    for (const lane of ["request", "response", "recovery"] as const) {
      const direction = next[lane];
      if (!direction || pipeline[lane] === direction) continue;
      const chain = direction.chain.map(item => {
        if (!materialized.has(item.id) || pipeline[lane]?.chain.some(p => p.id === item.id)) return item;
        const defaults = templates.find(d => d.id === item.id)?.defaults;
        return { ...item, config: { ...structuredClone(defaults ?? {}), ...item.config } };
      });
      next = { ...next, [lane]: { ...direction, chain } };
    }
    save(next);
  };
  const { t } = useI18n();
  const views = advanced ? [] : describeFeatures(pipeline, catalog, featureRecipes(pipeline, catalog, provider));
  return <section className="pipeline-settings" aria-label={t("account.features.view")}>
    <div className="pipeline-toolbar">
      <div className="pipeline-modes" role="group" aria-label={t("account.features.view")}>
        <button type="button" aria-pressed={!advanced} onClick={() => setAdvanced(false)}>{t("account.features.basic")}</button>
        <button type="button" aria-pressed={advanced} onClick={() => setAdvanced(true)}>{t("account.features.advanced")}</button>
      </div>
      <p className="text-[11px] text-[var(--pipeline-muted)]">{t("account.features.hint")}</p>
    </div>
    {advanced ? <PipelineFlowEditor pipeline={pipeline} catalog={catalog} onChange={onChange} /> : <>
      {!views.length && <p className="pipeline-empty">{t("account.features.empty")}</p>}
      {groups.map(group => {
        const items = views.filter(view => view.group === group);
        if (!items.length) return null;
        const title = t(`account.features.${group}`);
        return <section key={group} aria-label={title}>
          <h3 className="bg-[var(--pipeline-soft)] px-4 py-2 font-semibold">{title}</h3>
          {items.map(view => <FeatureRow key={view.id} view={view} pipeline={pipeline}
            update={edit => onChange(editFeature(pipeline, view, edit))} />)}
        </section>;
      })}
    </>}
  </section>;
}

function FeatureRow({ pipeline, view, update }: { pipeline: PipelineConfig; view: FeatureView; update: (edit: FeatureEdit) => void }) {
  const { t } = useI18n();
  const id = useId();
  const disabled = view.state === "unavailable" || view.state === "bypassed";
  const status = view.conflict ? t("account.features.conflict")
    : view.state === "unavailable" ? t("account.features.missing")
    : view.state === "bypassed" ? t("account.features.bypassed")
    : view.state === "mixed" ? t("account.features.mixed")
    : t(view.state === "on" ? "account.pipeline.enabled" : "account.pipeline.disabled");
  return <div className="pipeline-row px-4">
    <div className="flex flex-wrap items-center justify-between gap-2 py-2.5">
      <div className="min-w-0 flex-1 basis-48 break-words">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <strong className="font-semibold">{view.label}</strong>
          {view.provider && <span className="text-[11px] text-[var(--pipeline-muted)]">
            {t(view.recommended ? "account.features.recommended" : "account.features.provided", { provider: view.provider })}
          </span>}
          {view.customized && <span className="text-[11px] text-[var(--pipeline-muted)]">{t("account.features.custom")}</span>}
        </div>
        {view.help && <p id={`${id}-help`} className="mt-0.5 text-[11px] leading-4 text-[var(--pipeline-muted)]">{view.help}</p>}
      </div>
      <label className="pipeline-toggle">
        <span id={id}>{status}</span>
        <input type="checkbox" role="switch" aria-label={`${t("account.pipeline.enablePlugin")} ${view.label}`}
          aria-describedby={view.help ? `${id} ${id}-help` : id} disabled={disabled} checked={view.state === "on"}
          onChange={event => update({ enabled: event.currentTarget.checked })} />
      </label>
    </div>
    {view.state === "on" && view.targets.map(({ descriptor, lane, plugin_id, fields }) => {
      if (!descriptor || !fields.length) return null;
      const config = pipeline[lane]?.chain.find(p => p.id === plugin_id)?.config;
      const label = lane === "request" ? "account.pipeline.requestLane" : lane === "response" ? "account.pipeline.responseLane" : "account.pipeline.recoveryLane";
      const source = view.targets.length > 1 ? `${descriptor.name} · ${t(label)}` : descriptor.name;
      return <div className="pipeline-fields" key={`${lane}:${plugin_id}`}>
        {descriptor.config_fields.filter(f => fields.includes(f.key)).map(field => <FeatureField key={field.key}
          label={`${source} ${field.label}`} field={field} value={config?.[field.key] ?? descriptor.defaults?.[field.key] ?? field.default}
          onChange={value => update({ lane, plugin_id, field: field.key, value })} />)}
      </div>;
    })}
  </div>;
}

function FeatureField({ label, field, value, onChange }: {
  label: string; field: PluginConfigField; value: unknown; onChange: (value: unknown) => void;
}) {
  const { t } = useI18n();
  const props = { label, value, onChange };
  if (field.kind === "userAgent") return <UserAgentField {...props} />;
  if (field.kind === "headers") return <HeaderRulesField {...props} />;
  if (field.kind === "bool") return <label className="pipeline-field pipeline-field-bool">
    <input type="checkbox" aria-label={label} checked={Boolean(value)} onChange={e => onChange(e.currentTarget.checked)} />
    {field.label}
  </label>;
  if (!["number", "select", "textarea"].includes(field.kind)) return null;
  return <label className={`pipeline-field${field.kind === "textarea" ? " pipeline-field-wide" : ""}`}>
    <span>{field.label}</span>
    {field.kind === "number" ? <input type="number" aria-label={label} min={field.min ?? 0} max={field.max}
      value={typeof value === "number" ? value : 0} onChange={e => onChange(Number(e.currentTarget.value))} />
      : field.kind === "select" ? <select aria-label={label} value={typeof value === "string" ? value : "auto"}
        onChange={e => onChange(e.currentTarget.value)}>
        {(["auto", "on", "off"] as const).map(v => <option key={v} value={v}>{t(`account.pipeline.${v}`)}</option>)}
      </select> : <textarea aria-label={label} rows={3} value={typeof value === "string" ? value : ""}
        onChange={e => onChange(e.currentTarget.value)} />}
  </label>;
}
