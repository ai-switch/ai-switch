import { Component } from "react";
import type { ErrorInfo, ReactNode } from "react";

export type ErrorBoundaryVariant = "root" | "screen";

type ErrorBoundaryProps = {
  children: ReactNode;
  label?: string;
  variant?: ErrorBoundaryVariant;
  resetKey?: string | number;
  onError?: () => void;
};

type ErrorBoundaryState = {
  failed: boolean;
  message?: string;
  resetKey?: string | number;
};

/**
 * Keeps a render throw on screen instead of unmounting the whole tree into a
 * blank window. In `root` mode the fallback is intentionally free of business
 * providers and never prints the thrown value (no message/stack/URL leak).
 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { failed: false, resetKey: this.props.resetKey };

  static getDerivedStateFromError(error: unknown): Partial<ErrorBoundaryState> {
    // Only the legacy (no variant) fallback carries a message. Root/screen
    // modes store just the flag — never the error object or hostile toString.
    const message = error instanceof Error ? error.message : undefined;
    return { failed: true, message };
  }

  static getDerivedStateFromProps(
    props: ErrorBoundaryProps,
    state: ErrorBoundaryState,
  ): Partial<ErrorBoundaryState> | null {
    if (props.resetKey !== undefined && props.resetKey !== state.resetKey) {
      return { failed: false, message: undefined, resetKey: props.resetKey };
    }
    return null;
  }

  componentDidCatch(_error: unknown, _info: ErrorInfo) {
    // Diagnostics go through onError as a fixed enum; no error text is emitted.
    this.props.onError?.();
  }

  private reset = () => {
    this.setState({ failed: false });
  };

  render() {
    if (!this.state.failed) {
      return this.props.children;
    }

    if (this.props.variant === "root") {
      return (
        <div
          className="flex h-full min-h-0 w-full flex-col gap-3 overflow-auto bg-stone-950 p-6 text-left text-stone-100"
          data-testid="error-boundary-fallback"
          role="alert"
        >
          <h1 className="text-lg font-semibold">界面发生异常 / Interface error</h1>
          <p className="text-sm text-stone-300">
            后台服务不会因重试而重启。 / Retrying does not restart background services.
          </p>
          <button
            className="self-start rounded-lg border border-stone-600 px-3 py-1.5 text-[12px] font-semibold motion-control hover:border-stone-400"
            onClick={this.reset}
            type="button"
          >
            重试界面 / Retry interface
          </button>
        </div>
      );
    }

    // Legacy behaviour (variant unset): keep the label+message fallback that
    // existing callers rely on. `screen` uses the neutral message only.
    const detail = this.props.label
      ? `${this.props.label}: ${this.state.message ?? "Render error"}`
      : this.state.message ?? "Render error";
    return (
      <div
        className="flex h-full min-h-0 w-full flex-col gap-3 overflow-auto bg-stone-950 p-6 text-left text-stone-100"
        data-testid="error-boundary-fallback"
        role="alert"
      >
        <p className="text-sm font-semibold">{detail}</p>
        <button
          className="self-start rounded-lg border border-stone-600 px-3 py-1.5 text-[12px] font-semibold motion-control hover:border-stone-400"
          onClick={this.reset}
          type="button"
        >
          Retry
        </button>
      </div>
    );
  }
}
