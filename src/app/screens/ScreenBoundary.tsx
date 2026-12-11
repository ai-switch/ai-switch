import type { ReactNode } from "react";
import { ErrorBoundary } from "../../components/ui/ErrorBoundary";

type ScreenBoundaryProps = {
  render: () => ReactNode;
  resetKey: string | number;
  onError?: () => void;
};

/** Executes render() below the boundary so a throw in the callback itself is caught. */
function ScreenContent({ render }: { render: () => ReactNode }) {
  return <>{render()}</>;
}

/**
 * Isolates a screen render without remounting a healthy persistent subtree on
 * navigation: a resetKey change only clears a failed state inside the boundary.
 */
export function ScreenBoundary({ render, resetKey, onError }: ScreenBoundaryProps) {
  return (
    <ErrorBoundary variant="screen" resetKey={resetKey} onError={onError}>
      <ScreenContent render={render} />
    </ErrorBoundary>
  );
}
