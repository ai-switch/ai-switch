import { useCallback, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { MotionMenu } from "../motion/MotionPrimitives";

export const supplierFilterOptionClassName = "flex min-h-8 w-full items-center justify-between gap-3 rounded-lg border-0 px-2.5 py-1.5 text-left text-[12px] font-medium outline-none motion-control hover:bg-stone-100 focus-visible:bg-stone-100";
export const supplierFilterSelectedClassName = "bg-emerald-50 text-emerald-800";

type Props = {
  open: boolean;
  anchorRef: RefObject<HTMLElement>;
  ariaLabel: string;
  role: "listbox" | "menu";
  id?: string;
  minWidth?: number;
  onClose: () => void;
  children: ReactNode;
};

/** Shared floating surface for supplier filters only; never changes their triggers. */
export function SupplierFilterMenu({ open, anchorRef, ariaLabel, role, id, minWidth = 224, onClose, children }: Props) {
  const panelRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  const typeAheadRef = useRef({ text: "", at: 0 });
  closeRef.current = onClose;
  const [position, setPosition] = useState({ left: 8, top: 8, width: minWidth, maxHeight: 320 });

  const focusTrigger = () => {
    const anchor = anchorRef.current;
    const trigger = anchor?.matches("button") ? anchor : anchor?.querySelector<HTMLButtonElement>("button");
    trigger?.focus();
  };

  const place = useCallback(() => {
    const anchor = anchorRef.current;
    const panel = panelRef.current;
    if (!anchor || !panel) return;
    const rect = anchor.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width, minWidth), window.innerWidth - 16);
    const below = Math.max(0, window.innerHeight - rect.bottom - 14);
    const above = Math.max(0, rect.top - 14);
    const desiredHeight = Math.min(320, panel.scrollHeight || 320);
    const upward = below < desiredHeight && above > below;
    const maxHeight = Math.min(320, upward ? above : below);
    const next = {
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      top: upward ? Math.max(8, rect.top - Math.min(desiredHeight, maxHeight) - 6) : rect.bottom + 6,
      width,
      maxHeight,
    };
    setPosition((current) => current.left === next.left && current.top === next.top
      && current.width === next.width && current.maxHeight === next.maxHeight ? current : next);
  }, [anchorRef, minWidth]);

  // Batch labels/content can reflow the toolbar without a window resize or scroll.
  // Reposition after renders, but do not reset keyboard focus on multi-selection.
  useLayoutEffect(() => {
    if (open) place();
  });

  useLayoutEffect(() => {
    if (!open) return;
    const dismissOutside = (event: Event) => {
      const target = event.target as Node | null;
      if (target && !anchorRef.current?.contains(target) && !panelRef.current?.contains(target)) closeRef.current();
    };
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    document.addEventListener("pointerdown", dismissOutside);
    document.addEventListener("focusin", dismissOutside);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      document.removeEventListener("pointerdown", dismissOutside);
      document.removeEventListener("focusin", dismissOutside);
    };
  }, [open, anchorRef, place]);

  useLayoutEffect(() => {
    if (!open) return;
    typeAheadRef.current = { text: "", at: 0 };
    const selected = panelRef.current?.querySelector<HTMLElement>('[aria-selected="true"], [aria-checked="true"]')
      ?? panelRef.current?.querySelector<HTMLElement>('[role="option"], [role="menuitemcheckbox"]');
    (selected ?? panelRef.current)?.focus();
    selected?.scrollIntoView?.({ block: "nearest" });
  }, [open]);

  const navigate = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeRef.current();
      focusTrigger();
      return;
    }
    if (event.key === "Tab") {
      // Let the browser continue tabbing from the original toolbar control.
      closeRef.current();
      focusTrigger();
      return;
    }
    const navigationKey = ["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key);
    const printableKey = event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && !event.altKey;
    if (!navigationKey && !printableKey) return;
    event.preventDefault();
    const items = Array.from(panelRef.current?.querySelectorAll<HTMLElement>('[role="option"], [role="menuitemcheckbox"], [role="menuitem"]') ?? []);
    if (!items.length) return;
    const current = items.indexOf(document.activeElement as HTMLElement);
    if (printableKey) {
      const now = Date.now();
      const previous = typeAheadRef.current;
      const text = (now - previous.at < 650 ? previous.text : "") + event.key.toLocaleLowerCase();
      typeAheadRef.current = { text, at: now };
      const prefix = [...text].every((letter) => letter === text[0]) ? text[0] : text;
      const ordered = [...items.slice(current + 1), ...items.slice(0, current + 1)];
      const match = ordered.find((item) => item.textContent?.trim().toLocaleLowerCase().startsWith(prefix));
      match?.focus();
      match?.scrollIntoView?.({ block: "nearest" });
      return;
    }
    const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1
      : (current + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items[next].focus();
    items[next].scrollIntoView?.({ block: "nearest" });
  };

  if (!open) return null;
  return createPortal(
    <div
      aria-label={ariaLabel}
      className="fixed z-[70] overflow-y-auto overscroll-contain rounded-xl border border-stone-200 bg-white text-stone-700 shadow-[0_12px_32px_-8px_rgba(15,23,42,0.22),0_2px_8px_rgba(15,23,42,0.06)] outline-none"
      data-supplier-filter-panel=""
      id={id}
      onKeyDown={navigate}
      ref={panelRef}
      role={role}
      style={position}
      tabIndex={-1}
    >
      <MotionMenu className="p-1" open origin="top-left">{children}</MotionMenu>
    </div>,
    document.body,
  );
}
