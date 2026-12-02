import { useI18n } from "../../lib/i18n";
import { SIMULATION_SOUND_STYLES, type SimulationSoundSettings, type SimulationSoundStyle } from "../../lib/trafficSimulationAudio";
export type SimulationSoundControl = { settings: SimulationSoundSettings; unavailable: boolean; changeEnabled: (enabled: boolean) => void;
  changeStyle: (style: SimulationSoundStyle) => void; changeVolume: (volume: number) => void; preview: () => void };

export function TrafficSimulationSoundControls({ audio }: { audio: SimulationSoundControl }) {
  const { t } = useI18n();
  const { enabled, style, volume } = audio.settings;
  return <div className="traffic-simulation-sound">
    <label className="traffic-simulation-sound-toggle"><input type="checkbox" checked={enabled}
      onChange={(event) => audio.changeEnabled(event.currentTarget.checked)} />{t("traffic.simulationSound")}</label>
    <label className="traffic-simulation-sound-style"><span>{t("traffic.simulationSoundStyle")}</span>
      <select aria-label={t("traffic.simulationSoundStyle")} value={style} onChange={(event) => audio.changeStyle(event.currentTarget.value as SimulationSoundStyle)}>
        {SIMULATION_SOUND_STYLES.map((key) => <option key={key} value={key}>{t(`traffic.simulationSound.${key}`)}</option>)}
      </select>
    </label>
    <label className="traffic-simulation-sound-volume"><span>{t("traffic.simulationSoundVolume")}</span>
      <input type="range" min="0" max="100" step="1" aria-label={t("traffic.simulationSoundVolume")} value={Math.round(volume * 100)}
        onChange={(event) => audio.changeVolume(Number(event.currentTarget.value) / 100)} /><span className="traffic-simulation-sound-value" aria-hidden="true">{Math.round(volume * 100)}%</span>
    </label>
    <button type="button" disabled={!enabled || volume === 0} onClick={() => audio.preview()}>{t("traffic.simulationSoundPreview")}</button>
    {audio.unavailable && <span className="traffic-simulation-sound-error" role="status">{t("traffic.simulationSoundUnavailable")}</span>}
  </div>;
}
