import { useId, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import {
  SupplierFilterMenu,
  supplierFilterClassName,
  supplierFilterOptionClassName,
  supplierFilterSelectedClassName,
} from "./SupplierFilterMenu";

export { supplierFilterClassName };

type Props = {
  ariaLabel: string;
  label: string;
  value: string;
  options: ReadonlyArray<{ value: string; label: string }>;
  onChange: (value: string) => void;
};

export function SupplierFilterSelect({ ariaLabel, label, value, options, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const anchorRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuId = useId();
  const selectedLabel = options.find((option) => option.value === value)?.label ?? "";

  function choose(next: string) {
    if (next !== value) onChange(next);
    setOpen(false);
    triggerRef.current?.focus();
  }

  return (
    <div className={`${supplierFilterClassName} relative max-w-48 pr-7`} ref={anchorRef}>
      <span className="shrink-0 text-stone-500">{label}</span>
      <span aria-hidden="true" className="max-w-32 truncate text-[12px] font-medium text-stone-700">
        {selectedLabel || "全部"}
      </span>
      <ChevronDown aria-hidden="true" className="pointer-events-none absolute right-2.5 h-3 w-3 text-stone-400" />
      <button
        aria-controls={open ? menuId : undefined}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-label={ariaLabel}
        className="absolute inset-0 h-full w-full cursor-pointer rounded-lg border-0 bg-transparent p-0 outline-none"
        onClick={() => setOpen((current) => !current)}
        ref={triggerRef}
        type="button"
      />
      <SupplierFilterMenu
        anchorRef={anchorRef}
        ariaLabel={ariaLabel}
        id={menuId}
        onClose={() => setOpen(false)}
        open={open}
        role="listbox"
      >
        {[{ value: "", label: "全部" }, ...options].map((option) => (
          <button
            aria-selected={option.value === value}
            className={`${supplierFilterOptionClassName} ${option.value === value ? supplierFilterSelectedClassName : ""}`}
            key={option.value || "all"}
            onClick={() => choose(option.value)}
            role="option"
            type="button"
          >
            {option.label}
          </button>
        ))}
      </SupplierFilterMenu>
    </div>
  );
}
