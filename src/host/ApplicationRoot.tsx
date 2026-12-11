import { useEffect, type ReactNode } from "react";
import { notifyReadyOnce, reportFrontendDiagnostic } from "./desktopUi";
import { ErrorBoundary } from "../components/ui/ErrorBoundary";

/**
 * Provider-free root wrapper: the only boundary between React and the desktop
 * shell. It deliberately imports no SaaS/query/I18n/motion code so the fallback
 * still renders when a business provider is the thing that failed.
 *
 * Owns the once-per-document ready handshake and the symmetric global error
 * listeners. Ready is sent after the first commit regardless of whether the
 * tree committed normally or into the root fallback.
 */
export function ApplicationRoot({ children }: { children: ReactNode }) {
  useEffect(() => {
    void notifyReadyOnce();
  }, []);

  useEffect(() => {
    const onError = () => reportFrontendDiagnostic("window-error");
    const onRejection = () => reportFrontendDiagnostic("unhandled-rejection");
    window.addEventListener("error", onError);
    window.addEventListener("unhandledrejection", onRejection);
    return () => {
      window.removeEventListener("error", onError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  }, []);

  return (
    <ErrorBoundary variant="root" onError={() => reportFrontendDiagnostic("root-render")}>
      {children}
    </ErrorBoundary>
  );
}
