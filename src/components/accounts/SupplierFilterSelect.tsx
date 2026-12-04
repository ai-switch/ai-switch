import { useId, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { SupplierFilterMenu, supplierFilterOptionClassName, supplierFilterSelectedClassName } from "./SupplierFilterMenu";

export const supplierFilterClassName = "inline-flex h-8 min-w-0 shrink-0 items-center gap-1.5 rounded-lg border border-stone-200/80 bg-stone-50 px-2.5 text-[12px] font-medium text-stone-700 motion-control hover:bg-stone-100 focus-within:ring-2 focus-within:ring-blue-400";

type SupplierFilterSelectProps = {
  ariaLabel: string;
  label: string;
  value: string;
  options: ReadonlyArray<{ value: string; label: string }>;
  onChange: (value: string) => void;
};

/** Keep the existing trigger pixels/intrinsic width; replace only its native popup. */
export function SupplierFilterSelect({ ariaLabel, label, value, options, onChange }: SupplierFilterSelectProps) {
  const [open, setOpen] = useState(false);
  const anchorRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuId = useId();
  const valueId = `${menuId}-value`;
  const selectedLabel = options.find((option) => option.value === value)?.label ?? "";
  const choose = (next: string) => {
    if (next !== value) onChange(next);
    setOpen(false);
    triggerRef.current?.focus();
  };

  return (
    <div className={`${supplierFilterClassName} relative max-w-48 pr-7`} ref={anchorRef}>
      <span className="shrink-0 text-stone-500">{label}：</span>
      {/* Display/sizing only: the transparent combobox owns pointer and keyboard input. */}
      <select
        aria-hidden="true"
        className="pointer-events-none min-w-0 max-w-32 cursor-pointer appearance-none truncate border-0 bg-transparent py-1 pr-0 text-[12px] font-medium text-stone-700 outline-none"
        onChange={(event) => onChange(event.target.value)}
        tabIndex={-1}
        value={value}
      >
        {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
      </select>
      <ChevronDown aria-hidden="true" className="pointer-events-none absolute right-2.5 h-3 w-3 text-stone-400" />
      <span className="sr-only" id={valueId}>{selectedLabel}</span>
      <button
        aria-controls={open ? menuId : undefined}
        aria-describedby={valueId}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-label={ariaLabel}
        className="absolute inset-0 h-full w-full cursor-pointer rounded-lg border-0 bg-transparent p-0 outline-none"
        data-plain-text=""
        onClick={() => setOpen((current) => !current)}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            setOpen(true);
          }
        }}
        ref={triggerRef}
        role="combobox"
        type="button"
      />
      <SupplierFilterMenu anchorRef={anchorRef} ariaLabel={ariaLabel} id={menuId} onClose={() => setOpen(false)} open={open} role="listbox">
        {options.length ? options.map((option) => (
          <button
            aria-selected={option.value === value}
            className={`${supplierFilterOptionClassName} ${option.value === value ? supplierFilterSelectedClassName : "bg-transparent text-stone-700"}`}
            key={option.value}
            onClick={() => choose(option.value)}
            role="option"
            tabIndex={-1}
            type="button"
          >
            <span className="min-w-0 truncate">{option.label}</span>
            {option.value === value ? <Check aria-hidden="true" className="h-3.5 w-3.5 shrink-0 text-emerald-600" /> : <span aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />}
          </button>
        )) : <p className="px-2.5 py-2 text-[12px] text-stone-500">暂无可选项</p>}
      </SupplierFilterMenu>
    </div>
  );
}
