import { getSettings, saveSettings } from "./client";
import type { AppSettings, AppSettingsView } from "./types";

export type SettingsPatch = Partial<AppSettings> | ((latest: Readonly<AppSettingsView>) => Partial<AppSettings>);
export type SettingsUpdater = (patch: SettingsPatch) => Promise<AppSettingsView>;

/** Serialize writes in this view; the existing backend still accepts full settings. */
export function createSettingsUpdater(io: {
  read: () => Promise<AppSettingsView>;
  write: (settings: AppSettings) => Promise<AppSettingsView>;
}): SettingsUpdater {
  let tail: Promise<void> = Promise.resolve();
  return (patch) => {
    const operation = tail.then(async () => {
      const latest = await io.read();
      const changes = typeof patch === "function" ? patch(latest) : patch;
      const { ccswitch_deeplink_compat_supported: _viewOnly, ...settings } = { ...latest, ...changes };
      return io.write(settings);
    });
    // A rejected operation belongs to its caller, not to later queue entries.
    tail = operation.then(() => undefined, () => undefined);
    return operation;
  };
}

export const updateSettings = createSettingsUpdater({ read: () => getSettings(), write: (settings) => saveSettings(settings) });
