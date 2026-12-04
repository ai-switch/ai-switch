import { motion } from "motion/react";
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Account-row details must escape the workspace's clipping and stacking contexts. */
export function StatsDetailsPopover({
  label,
  trigger,
  triggerLabel,
  triggerClassName = "text-stone-500 hover:text-stone-950",
  width = 256,
  children,
}: {
  label: string;
  trigger: ReactNode;
  triggerLabel?: string;
  triggerClassName?: string;
  width?: number;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState({ left: 8, top: 8, width, maxHeight: 320 });
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const closeTimer = useRef<ReturnType<typeof setTimeout>>();
  const panelId = useId();

  const cancelClose = useCallback(() => clearTimeout(closeTimer.current), []);
  const close = useCallback(() => {
    cancelClose();
    setOpen(false);
  }, [cancelClose]);
  const show = () => {
    cancelClose();
    setOpen(true);
  };
  const scheduleClose = () => {
    cancelClose();
    // Keep the panel reachable across the gap, including long, scrollable model lists.
    closeTimer.current = setTimeout(close, 120);
  };
  useEffect(() => cancelClose, [cancelClose]);

  const place = useCallback(() => {
    const anchor = triggerRef.current;
    const panel = panelRef.current;
    if (!anchor || !panel) return;
    const rect = anchor.getBoundingClientRect();
    const panelWidth = Math.max(0, Math.min(width, window.innerWidth - 16));
    const below = Math.max(0, window.innerHeight - rect.bottom - 14);
    const above = Math.max(0, rect.top - 14);
    const desiredHeight = Math.min(320, panel.scrollHeight + panel.offsetHeight - panel.clientHeight);
    const upward = below < desiredHeight && above > below;
    const maxHeight = Math.max(0, Math.min(320, window.innerHeight - 16, upward ? above : below));
    const height = Math.min(desiredHeight, maxHeight);
    const next = {
      left: Math.max(8, Math.min(rect.left, window.innerWidth - panelWidth - 8)),
      top: Math.max(8, Math.min(upward ? rect.top - height - 6 : rect.bottom + 6, window.innerHeight - height - 8)),
      width: panelWidth,
      maxHeight,
    };
    setPosition((current) => current.left === next.left && current.top === next.top
      && current.width === next.width && current.maxHeight === next.maxHeight ? current : next);
  }, [width]);

  useLayoutEffect(() => {
    if (open) place();
  });

  useEffect(() => {
    if (!open) return;
    const dismissOutside = (event: Event) => {
      const target = event.target as Node | null;
      if (target && !triggerRef.current?.contains(target) && !panelRef.current?.contains(target)) close();
    };
    const dismissEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    document.addEventListener("pointerdown", dismissOutside);
    document.addEventListener("focusin", dismissOutside);
    document.addEventListener("keydown", dismissEscape);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      document.removeEventListener("pointerdown", dismissOutside);
      document.removeEventListener("focusin", dismissOutside);
      document.removeEventListener("keydown", dismissEscape);
    };
  }, [open, close, place]);

  return <>
    <button
      aria-controls={open ? panelId : undefined}
      aria-expanded={open}
      aria-haspopup="dialog"
      aria-label={triggerLabel}
      className={`rounded motion-control focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 ${triggerClassName}`}
      data-plain-text=""
      onBlur={(event) => {
        if (!panelRef.current?.contains(event.relatedTarget as Node | null)) close();
      }}
      onClick={show}
      onFocus={show}
      onMouseEnter={show}
      onMouseLeave={scheduleClose}
      ref={triggerRef}
      type="button"
    >{trigger}</button>
    {open ? createPortal(
      <motion.div
        animate={{ opacity: 1 }}
        initial={{ opacity: 0 }}
        transition={{ duration: 0.15 }}
        aria-label={label}
        // Keep the viewport-fitted surface out of the global translating dialog animation.
        className="motion-dialog z-[70] overflow-y-auto overscroll-contain break-words rounded-xl border border-stone-200 bg-white/95 p-2.5 text-left text-stone-700 shadow-xl backdrop-blur"
        id={panelId}
        onMouseEnter={cancelClose}
        onMouseLeave={scheduleClose}
        ref={panelRef}
        role="dialog"
        style={{ position: "fixed", ...position }}
        tabIndex={-1}
      >{children}</motion.div>,
      document.body,
    ) : null}
  </>;
}
