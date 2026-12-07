import type { Unsubscribe } from "./types";

/** Invoke now so the host can track cleanup before its close acknowledgement. */
export function releaseSubscription(release: Unsubscribe, report: (error: unknown) => void = (error) => console.error("Subscription cleanup failed", error)): void {
  try {
    const completion = release();
    if (completion) void Promise.resolve(completion).catch(report);
  } catch (error) {
    report(error);
  }
}
