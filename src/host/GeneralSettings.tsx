import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { SettingsContributionContext } from "../app/contributions";
import { AutostartSettings } from "../components/settings/autostart-settings";
import { updateSettings } from "../lib/api/settingsUpdates";
import { useI18n } from "../lib/i18n";

export function GeneralSettings({context}:{context:SettingsContributionContext}) {
  const { t } = useI18n();
  const { settings, onOpenFeature } = context;
  const queryClient = useQueryClient();
  const saveMutation = useMutation({mutationFn:updateSettings,onSuccess:(saved)=>{
    queryClient.setQueryData(["settings"],saved);
    void queryClient.invalidateQueries({queryKey:["route-config-stale"]});
  }});
  return <><div className="space-y-2">
  <h2 className="text-[15px] font-semibold text-stone-950">{t("settings.features.title")}</h2>
  <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
    {[
      { screen: "Sessions", title: t("nav.sessions") },
      { screen: "Updates", title: t("nav.updates") },
      { screen: "Log", title: t("nav.log") },
    ].map((entry) => <button key={entry.screen} className="rounded-xl border border-stone-200 bg-stone-50/70 px-3 py-2.5 text-left text-[13px]" onClick={() => onOpenFeature?.(entry.screen)} type="button">{entry.title}</button>)}
    <button className="rounded-xl border border-stone-200 bg-stone-50/70 px-3 py-2.5 text-left text-[13px]" onClick={() => context.onOpenTab("network")} type="button">{t("nav.webService")}</button>
    <button className="rounded-xl border border-stone-200 bg-stone-50/70 px-3 py-2.5 text-left text-[13px]" onClick={() => context.onOpenTab("network")} type="button">{t("settings.https.title")}</button>
    <button className="rounded-xl border border-stone-200 bg-stone-50/70 px-3 py-2.5 text-left text-[13px]" onClick={() => context.onOpenTab("plugins")} type="button">{t("settings.plugins.title")}</button>
    <button className="rounded-xl border border-stone-200 bg-stone-50/70 px-3 py-2.5 text-left text-[13px]" onClick={() => context.onOpenTab("notifications")} type="button">{t("notification.title")}</button>
  </div>
</div>
<p className="rounded-xl border border-stone-200 bg-stone-50 px-3 py-2 text-[12px] text-stone-600">{t("settings.dataDir", { path: settings.data_dir })}</p>
<AutostartSettings />
        <label className="flex max-w-xl items-start gap-2 rounded-xl border border-stone-200 bg-white px-3 py-2.5 text-[12px] font-semibold text-stone-700">
          <input
            aria-label={t("settings.ccswitch.label")}
            checked={settings.ccswitch_deeplink_compat_enabled}
            className="mt-0.5"
            disabled={settings.ccswitch_deeplink_compat_supported === false || saveMutation.isPending}
            onChange={(event) =>
              saveMutation.mutate({
                ccswitch_deeplink_compat_enabled: event.target.checked,
              })
            }
            type="checkbox"
          />
          <span className="grid gap-1">
            <span>{t("settings.ccswitch.label")}</span>
            <span className="text-[11px] font-medium text-stone-500">
              {settings.ccswitch_deeplink_compat_supported !== false
                ? t("settings.ccswitch.warning")
                : t("settings.ccswitch.unsupported")}
            </span>
          </span>
        </label>
        <label className="flex max-w-xl items-start gap-2 rounded-xl border border-stone-200 bg-white px-3 py-2.5 text-[12px] font-semibold text-stone-700">
          <input
            aria-label={t("settings.closeToTray.label")}
            checked={settings.close_to_tray}
            className="mt-0.5"
            disabled={saveMutation.isPending}
            onChange={(event) =>
              saveMutation.mutate({
                close_to_tray: event.target.checked,
              })
            }
            type="checkbox"
          />
          <span className="grid gap-1">
            <span>{t("settings.closeToTray.label")}</span>
            <span className="text-[11px] font-medium text-stone-500">
              {t("settings.closeToTray.hint")}
            </span>
          </span>
        </label>


    {saveMutation.isError && <p className="text-[13px] font-medium text-red-700">{t("settings.saveError")}</p>}
  </>;
}
