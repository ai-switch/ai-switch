import type { ReactNode } from "react";
import { SettingsScreen as CoreSettingsScreen, type SettingsScreenProps } from "../../src/screens/SettingsScreen";
import { useHostSettingsContributions } from "../../src/host/settings";

/** Integration harness: core SettingsScreen must not know the standalone cards. */
export function HostSettingsScreen({ pluginSettings, ...props }: SettingsScreenProps & { pluginSettings?: ReactNode }) {
  const host = useHostSettingsContributions({pluginSettings,onImageGenerationEnabledChange:props.onImageGenerationEnabledChange});
  return <CoreSettingsScreen {...props} contributions={[...host,...(props.contributions ?? [])]}/>;
}
