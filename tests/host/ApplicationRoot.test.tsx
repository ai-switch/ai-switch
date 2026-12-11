import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({
  desktop: false,
  call: vi.fn<(...args: unknown[]) => Promise<unknown>>(),
}));

vi.mock("../../src/lib/transport", () => ({
  isDesktop: () => state.desktop,
  getTransport: () => ({ call: state.call }),
}));

beforeEach(() => {
  state.desktop = true;
  state.call.mockReset().mockResolvedValue(undefined);
  delete (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_DOCUMENT_ID__;
  delete (window as unknown as Record<string, unknown>).__AI_SWITCH_UI_GENERATION__;
  // fresh module state so the once-per-document ready latch resets each test
  vi.resetModules();
});
afterEach(cleanup);

async function load() {
  return import("../../src/host/ApplicationRoot");
}

describe("ApplicationRoot", () => {
  it("renders a provider-free bilingual root fallback that can retry", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { ApplicationRoot } = await load();
    let shouldThrow = true;
    function Child() {
      if (shouldThrow) throw new Error("secret token leaked");
      return <p>recovered</p>;
    }
    render(<ApplicationRoot><Child /></ApplicationRoot>);
    expect(screen.getByRole("alert")).toHaveTextContent("界面发生异常 / Interface error");
    expect(document.body.textContent).not.toContain("secret token leaked");
    shouldThrow = false;
    fireEvent.click(screen.getByRole("button", { name: /Retry interface/i }));
    expect(screen.getByText("recovered")).toBeInTheDocument();
    consoleError.mockRestore();
  });

  it("renders healthy children without a fallback", async () => {
    const { ApplicationRoot } = await load();
    render(<ApplicationRoot><p>healthy</p></ApplicationRoot>);
    expect(screen.getByText("healthy")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("sends ready once after first commit even when the root falls back", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { ApplicationRoot } = await load();
    function Child(): never { throw new Error("boom"); }
    render(<ApplicationRoot><Child /></ApplicationRoot>);
    const readyCalls = state.call.mock.calls.filter((c) => c[0] === "desktop_frontend_ready");
    expect(readyCalls).toHaveLength(1);
    consoleError.mockRestore();
  });

  it("does not send ready before commit and sends it once under StrictMode double effects", async () => {
    const React = await import("react");
    const { ApplicationRoot } = await load();
    render(
      <React.StrictMode>
        <ApplicationRoot><p>ok</p></ApplicationRoot>
      </React.StrictMode>,
    );
    await Promise.resolve();
    const readyCalls = state.call.mock.calls.filter((c) => c[0] === "desktop_frontend_ready");
    expect(readyCalls).toHaveLength(1);
  });

  it("installs global error listeners once and removes them symmetrically", async () => {
    const add = vi.spyOn(window, "addEventListener");
    const remove = vi.spyOn(window, "removeEventListener");
    const { ApplicationRoot } = await load();
    const view = render(<ApplicationRoot><p>ok</p></ApplicationRoot>);
    const added = add.mock.calls.filter((c) => c[0] === "error" || c[0] === "unhandledrejection");
    expect(added.length).toBeGreaterThan(0);
    view.unmount();
    const removed = remove.mock.calls.filter((c) => c[0] === "error" || c[0] === "unhandledrejection");
    expect(removed.length).toBe(added.length);
    add.mockRestore();
    remove.mockRestore();
  });

  it("reports only fixed enums from global events, never token/url/stack text", async () => {
    const { ApplicationRoot } = await load();
    render(<ApplicationRoot><p>ok</p></ApplicationRoot>);
    window.dispatchEvent(new ErrorEvent("error", { error: new Error("token=SECRET at https://evil.test") }));
    const diagnosticCalls = state.call.mock.calls.filter((c) => c[0] === "desktop_ui_diagnostic");
    expect(diagnosticCalls.length).toBeGreaterThan(0);
    for (const call of diagnosticCalls) {
      const serialized = JSON.stringify(call[1]);
      expect(serialized).not.toContain("SECRET");
      expect(serialized).not.toContain("evil.test");
      expect(typeof (call[1] as { kind: unknown }).kind).toBe("string");
    }
  });
});
