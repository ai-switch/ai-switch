import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ErrorBoundary } from "../src/components/ui/ErrorBoundary";

afterEach(cleanup);

function Boom({ value }: { value: unknown }): never {
  throw value;
}

describe("ErrorBoundary", () => {
  it("keeps the legacy label+children entry rendering errors with message", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary label="Panel">
        <Boom value={new Error("boom")} />
      </ErrorBoundary>,
    );
    expect(screen.getByText(/Panel: boom/)).toBeInTheDocument();
    consoleError.mockRestore();
  });

  it("root variant shows fixed bilingual text without the error message or stack", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const onError = vi.fn();
    const error = new Error("secret token abc123");
    render(
      <ErrorBoundary variant="root" onError={onError}>
        <Boom value={error} />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("界面发生异常 / Interface error");
    expect(screen.getByText(/Retrying does not restart background services/)).toBeInTheDocument();
    expect(screen.queryByText(/secret token abc123/)).not.toBeInTheDocument();
    expect(document.body.textContent).not.toContain("Error: secret");
    expect(onError).toHaveBeenCalledTimes(1);
    expect(onError.mock.calls[0]).toEqual([]);
    consoleError.mockRestore();
  });

  it("does not stringify a hostile thrown value", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const hostile = {
      toString: () => "leaked-token",
      message: "leaked-token",
    };
    render(
      <ErrorBoundary variant="root">
        <Boom value={hostile} />
      </ErrorBoundary>,
    );
    expect(document.body.textContent).not.toContain("leaked-token");
    consoleError.mockRestore();
  });

  it("retry remounts children without reloading the page", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    let shouldThrow = true;
    function Flaky() {
      if (shouldThrow) throw new Error("first");
      return <p>recovered</p>;
    }
    render(
      <ErrorBoundary variant="root">
        <Flaky />
      </ErrorBoundary>,
    );
    expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();
    shouldThrow = false;
    fireEvent.click(screen.getByRole("button", { name: /Retry interface/i }));
    expect(screen.getByText("recovered")).toBeInTheDocument();
    consoleError.mockRestore();
  });

  it("resetKey change clears a failed state without remounting a healthy subtree", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { rerender } = render(
      <ErrorBoundary variant="screen" resetKey="a">
        <Boom value={new Error("fail")} />
      </ErrorBoundary>,
    );
    expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();
    rerender(
      <ErrorBoundary variant="screen" resetKey="b">
        <p>ok</p>
      </ErrorBoundary>,
    );
    expect(screen.getByText("ok")).toBeInTheDocument();
    consoleError.mockRestore();
  });
});
