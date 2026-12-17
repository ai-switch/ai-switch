import { useEffect, useRef, type KeyboardEvent } from "react";

// Re-evaluate the ends on each Tab: the review footer changes while loading,
// and the account editor replaces its fields when switching tabs.
export function containDialogTab(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "Tab" || event.defaultPrevented) return;
  const dialog = event.currentTarget;
  if (!dialog.contains(event.target as Node)) return; // a nested portal
  const stops = Array.from(dialog.querySelectorAll<HTMLElement>(
    'button, input:not([type="hidden"]), select, textarea, a[href], [tabindex]',
  )).filter(el => el.tabIndex >= 0 && !el.matches(":disabled") && !el.closest('[hidden], [inert], [aria-hidden="true"]'));
  const first = stops[0];
  const last = stops[stops.length - 1];
  const current = document.activeElement;
  if (!first || (event.shiftKey ? current === first || current === dialog : current === last)) {
    event.preventDefault();
    (event.shiftKey ? last : first)?.focus();
  }
}

export function useAccountDialogFocus<T extends HTMLElement>(open: boolean, cancel?: () => void) {
  const ref = useRef<T>(null);
  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement;
    ref.current?.querySelector<HTMLButtonElement>("button")?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
    };
  }, [open]);
  function onKeyDown(event: KeyboardEvent<T>) {
    if (event.defaultPrevented || (event.target as Element).closest('[role="dialog"]') !== event.currentTarget) return;
    if (event.key === "Escape" && cancel) {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    } else containDialogTab(event);
  }
  return { ref, onKeyDown };
}
