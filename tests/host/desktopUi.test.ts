import { beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({
  desktop: false,
  call: vi.fn<(...args: unknown[]) => Promise<unknown>>(),
}));

vi.mock("../../src/lib/transport", () => ({
  isDesktop: () => state.desktop,
  getTransport: () => ({ call: state.call }),
}));

beforeEach(() => {
  state.desktop = false;
  state.call.mockReset().mockResolvedValue(undefined);
  delete (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_GENERATION__;
  delete (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_DOCUMENT_ID__;
  vi.resetModules();
});

async function load() {
  return import("../../src/host/desktopUi");
}

describe("desktopUi", () => {
  it("creates one document identity per document and publishes it on window", async () => {
    const { getDocumentIdentity } = await load();
    const first = getDocumentIdentity();
    const second = getDocumentIdentity();
    expect(second).toEqual(first);
    expect(first.documentId).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i);
    expect((window as unknown as Record<string, unknown>).__AI_SWITCH_UI_DOCUMENT_ID__).toBe(first.documentId);
    expect(first.generation).toBe(0);
  });

  it("reads an integer generation from the injected value and rejects invalid values", async () => {
    (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_GENERATION__ = 7;
    vi.resetModules();
    expect((await load()).getDocumentIdentity().generation).toBe(7);
    (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_GENERATION__ = "7" as unknown as number;
    vi.resetModules();
    expect((await load()).getDocumentIdentity().generation).toBe(0);
    (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_GENERATION__ = Number.MAX_SAFE_INTEGER + 1;
    vi.resetModules();
    expect((await load()).getDocumentIdentity().generation).toBe(0);
  });

  it("notifies ready once per document even under repeated calls", async () => {
    state.desktop = true;
    const ui = await load();
    const identity = ui.getDocumentIdentity();
    await ui.notifyReadyOnce();
    await ui.notifyReadyOnce();
    await ui.notifyReadyOnce();
    expect(state.call).toHaveBeenCalledTimes(1);
    expect(state.call).toHaveBeenCalledWith("desktop_frontend_ready", {
      generation: identity.generation,
      documentId: identity.documentId,
    });
  });

  it("is a no-op off the desktop runtime", async () => {
    const ui = await load();
    ui.getDocumentIdentity();
    await ui.notifyReadyOnce();
    ui.reportFrontendDiagnostic("root-render");
    expect(state.call).not.toHaveBeenCalled();
  });

  it("maps diagnostic kinds to the snake_case enum the Rust command accepts", async () => {
    state.desktop = true;
    const ui = await load();
    ui.reportFrontendDiagnostic("root-render");
    ui.reportFrontendDiagnostic("screen-render");
    ui.reportFrontendDiagnostic("window-error");
    ui.reportFrontendDiagnostic("unhandled-rejection");
    expect(state.call.mock.calls.map((call) => call[0])).toEqual([
      "desktop_ui_diagnostic",
      "desktop_ui_diagnostic",
      "desktop_ui_diagnostic",
      "desktop_ui_diagnostic",
    ]);
    expect(state.call.mock.calls.map((call) => (call[1] as { kind: string }).kind)).toEqual([
      "root_render",
      "screen_render",
      "window_error",
      "unhandled_rejection",
    ]);
  });

  it("swallows a rejected ready promise without creating an unhandled rejection", async () => {
    state.desktop = true;
    state.call.mockRejectedValueOnce(new Error("ipc down"));
    const ui = await load();
    ui.getDocumentIdentity();
    await expect(ui.notifyReadyOnce()).resolves.toBeUndefined();
  });
});
