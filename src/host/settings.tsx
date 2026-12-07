import type { ReactNode } from "react";
import type { SettingsContribution } from "../app/contributions";
import { PluginManagementSettings } from "../components/settings/plugin-management-settings";
import { WebServiceSettings } from "../components/settings/web-service-settings";
import { GeneralSettings } from "./GeneralSettings";

export function useHostSettingsContributions(options: {
  onImageGenerationEnabledChange?: (enabled: boolean) => void;
  pluginSettings?: ReactNode;
} = {}): readonly SettingsContribution[] {
  return [
    {id:"standalone:general",slot:"general.host",order:0,render:context=><GeneralSettings context={context}/>},
    {id:"standalone:web-service",slot:"network.host",order:0,render:()=> <WebServiceSettings/>},
    {id:"standalone:plugin-management",slot:"plugins.cards",order:0,render:context=><PluginManagementSettings settings={context.settings} extensionContent={options.pluginSettings} onImageGenerationEnabledChange={options.onImageGenerationEnabledChange}/>},
  ];
}
