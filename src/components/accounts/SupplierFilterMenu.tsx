import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

export const supplierFilterClassName =
  "inline-flex h-8 min-w-0 shrink-0 items-center gap-1.5 rounded-lg border border-stone-200/80 bg-stone-50 px-2.5 text-[12px] font-medium text-stone-700 motion-control hover:bg-stone-100 focus-within:ring-2 focus-within:ring-blue-400";

export const supplierFilterOptionClassName =
  "flex min-h-8 w-full items-center justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left text-[12px] font-medium outline-none hover:bg-stone-100 focus-visible:bg-stone-100";
export const supplierFilterSelectedClassName = "bg-emerald-50 text-emerald-800";

type Props = {
  open: boolean;
  anchorRef: RefObject<HTMLElement | null>;
  ariaLabel: string;
  role: "listbox" | "menu";
  id?: string;
  minWidth?: number;
  onClose: () => void;
  children: ReactNode;
};

/** Floating surface for supplier filters; uses the browser viewport, not a
 * second global overlay manager. */
export function SupplierFilterMenu({
  open,
  anchorRef,
  ariaLabel,
  role,
  id,
  minWidth = 224,
  onClose,
  children,
}: Props) {
  const panelRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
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
    const desired = Math.min(320, panel.scrollHeight || 320);
    const upward = below < desired && above > below;
    const maxHeight = Math.min(320, upward ? above : below);
    const next = {
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      top: upward ? Math.max(8, rect.top - Math.min(desired, maxHeight) - 6) : rect.bottom + 6,
      width,
      maxHeight,
    };
    setPosition((current) =>
      current.left === next.left && current.top === next.top
      && current.width === next.width && current.maxHeight === next.maxHeight
        ? current
        : next,
    );
  }, [anchorRef, minWidth]);

  useLayoutEffect(() => {
    if (open) place();
  });

  useLayoutEffect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      const target = event.target as Node | null;
      if (target && !anchorRef.current?.contains(target) && !panelRef.current?.contains(target)) {
        closeRef.current();
      }
    };
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    document.addEventListener("pointerdown", outside);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      document.removeEventListener("pointerdown", outside);
    };
  }, [open, anchorRef, place]);

  const navigate = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      closeRef.current();
      focusTrigger();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const items = Array.from(
      panelRef.current?.querySelectorAll<HTMLElement>('[role="option"], [role="menuitem"]') ?? [],
    );
    if (items.length === 0) return;
    const current = items.indexOf(document.activeElement as HTMLElement);
    const next = event.key === "Home" ? 0
      : event.key === "End" ? items.length - 1
        : (current + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items[next].focus();
  };

  if (!open) return null;
  return createPortal(
    <div
      aria-label={ariaLabel}
      className="fixed z-[70] overflow-y-auto rounded-xl border border-stone-200 bg-white p-1 shadow-lg outline-none"
      data-supplier-filter-panel=""
      id={id}
      onKeyDown={navigate}
      ref={panelRef}
      role={role}
      style={{ left: position.left, top: position.top, width: position.width, maxHeight: position.maxHeight }}
      tabIndex={-1}
    >
      {children}
    </div>,
    document.body,
  );
}
