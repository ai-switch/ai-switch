import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../src/lib/i18n";
import { TrafficSimulationSoundControls } from "../src/components/traffic/TrafficSimulationSoundControls";

function mount(enabled = false, unavailable = false) {
  const audio = { settings: { enabled, style: "motorcycle" as const, volume: 0.2 }, unavailable,
    changeEnabled: vi.fn(), changeStyle: vi.fn(), changeVolume: vi.fn(), preview: vi.fn() };
  render(<I18nProvider initialLanguage="en"><TrafficSimulationSoundControls audio={audio} /></I18nProvider>);
  return audio;
}
describe("simulation sound controls", () => {
  it("defaults to off with four styles and an explicit enabled-only preview", () => {
    const audio = mount();
    expect(screen.getByRole("checkbox", { name: "Simulation sounds" })).not.toBeChecked();
    expect(screen.getAllByRole("option")).toHaveLength(4);
    expect(screen.getByRole("button", { name: "Preview sound" })).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox")); expect(audio.changeEnabled).toHaveBeenCalledWith(true);
  });
  it("allows changing style and volume and previews without submitting the settings form", () => {
    const audio = mount(true);
    fireEvent.change(screen.getByRole("combobox", { name: "Sound style" }), { target: { value: "duck" } });
    fireEvent.change(screen.getByRole("slider", { name: "Sound volume" }), { target: { value: "35" } });
    fireEvent.click(screen.getByRole("button", { name: "Preview sound" }));
    expect(audio.changeStyle).toHaveBeenCalledWith("duck"); expect(audio.changeVolume).toHaveBeenCalledWith(0.35);
    expect(audio.preview).toHaveBeenCalledOnce(); expect(screen.getByRole("button").getAttribute("type")).toBe("button");
  });
  it("displays a nonfatal localized audio failure", () => {
    mount(true, true);
    expect(screen.getByText(/^Sound unavailable/)).toHaveTextContent("Sound unavailable");
    expect(screen.getByRole("button", { name: "Preview sound" })).toBeEnabled();
  });
});
