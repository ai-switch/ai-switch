import { useI18n } from "../lib/i18n";
import { SaasPluginSwitch } from "./settings";
import { SaasLocaleProvider } from "./i18n";

type SaasSettingsExtensionProps = {
  onConfigChanged?: () => void;
};

/** Owns the SaaS settings UI while exposing a framework-neutral React-node slot to the settings shell. */
export function SaasSettingsExtension({ onConfigChanged }: SaasSettingsExtensionProps) {
  const { language } = useI18n();
  const locale = language === "zh-CN" ? "zh" : "en";

  return (
    <SaasLocaleProvider locale={locale}>
      <SaasPluginSwitch onConfigChanged={onConfigChanged} />
    </SaasLocaleProvider>
  );
}
