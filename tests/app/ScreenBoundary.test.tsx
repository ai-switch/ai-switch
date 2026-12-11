import { cleanup, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ScreenBoundary } from "../../src/app/screens/ScreenBoundary";

afterEach(cleanup);

describe("ScreenBoundary", () => {
  it("catches a throw from the render callback itself", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const onError = vi.fn();
    render(
      <ScreenBoundary render={() => { throw new Error("render threw"); }} resetKey="a" onError={onError} />,
    );
    expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();
    expect(onError).toHaveBeenCalledTimes(1);
    consoleError.mockRestore();
  });

  it("catches a throw from a descendant rendered by the callback", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    function Child(): never { throw new Error("child threw"); }
    render(<ScreenBoundary render={() => <Child />} resetKey="a" onError={() => {}} />);
    expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();
    consoleError.mockRestore();
  });

  it("resetKey change clears a failed state", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { rerender } = render(
      <ScreenBoundary render={() => { throw new Error("x"); }} resetKey="first" onError={() => {}} />,
    );
    expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();
    rerender(<ScreenBoundary render={() => <p>healthy</p>} resetKey="second" onError={() => {}} />);
    expect(screen.getByText("healthy")).toBeInTheDocument();
    consoleError.mockRestore();
  });

  it("keeps a healthy persistent subtree mounted across resetKey changes", () => {
    let mounts = 0;
    function Live() {
      useState(() => { mounts += 1; return 0; });
      return <p>live</p>;
    }
    const { rerender } = render(<ScreenBoundary render={() => <Live />} resetKey="a" onError={() => {}} />);
    rerender(<ScreenBoundary render={() => <Live />} resetKey="b" onError={() => {}} />);
    rerender(<ScreenBoundary render={() => <Live />} resetKey="c" onError={() => {}} />);
    expect(mounts).toBe(1);
  });
});
