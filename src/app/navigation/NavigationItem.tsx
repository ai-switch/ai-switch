import { motion } from "motion/react";
import type { LucideIcon } from "lucide-react";
import { AgentIcon, type AgentIconPlatform } from "../../components/brand/AgentIcon";
import type { NavigationItem as Item } from "../contributions";

export function NavigationButton({
  collapsed,
  icon,
  label,
  active,
  onClick,
  variant = "standard",
}: {
  collapsed: boolean;
  icon: LucideIcon | AgentIconPlatform;
  label: string;
  active: boolean;
  onClick: () => void;
  variant?: "primary" | "standard";
}) {
  const baseClasses = `group flex w-full items-center rounded-xl border py-2 text-left text-[13px] motion-control duration-150 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 ${
    collapsed ? "justify-center px-0" : "justify-between px-3"
  }`;
  const activeClasses =
    variant === "primary"
      ? "border-stone-300 bg-white text-stone-950 shadow-sm"
      : "border-stone-300 bg-stone-100 text-stone-950 shadow-sm";
  const idleClasses =
    variant === "primary"
      ? "border-transparent bg-transparent text-stone-600 hover:bg-white/60 hover:text-stone-950"
      : "border-transparent bg-transparent text-stone-600 hover:bg-stone-100 hover:text-stone-950";
  const LucideIconComponent = typeof icon === "string" ? null : icon;

  return (
    <button
      aria-current={active ? "page" : undefined}
      className={`relative ${baseClasses} ${active ? activeClasses : idleClasses}`}
      onClick={onClick}
      title={label}
      type="button"
    >
      {active ? (
        <motion.span
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-1 left-0.5 w-0.5 rounded-full bg-amber-500"
          layoutId="app-sidebar-active-indicator"
          transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
        />
      ) : null}
      <span
        className={`relative z-10 flex min-w-0 items-center ${collapsed ? "justify-center gap-0" : "gap-2"}`}
      >
        <span
          className={`h-1.5 w-1.5 shrink-0 rounded-full ${collapsed ? "hidden" : ""} ${
            active ? "bg-amber-500" : "bg-stone-300 group-hover:bg-stone-400"
          }`}
        />
        {typeof icon === "string" ? (
          <AgentIcon className="h-4 w-4" platform={icon} />
        ) : (
          LucideIconComponent ? (
            <LucideIconComponent aria-hidden="true" className={`h-4 w-4 shrink-0 ${active ? "text-amber-600" : "text-stone-500"}`} />
          ) : null
        )}
        <span className={`truncate font-medium ${collapsed ? "sr-only" : ""}`}>{label}</span>
      </span>
      <span
        aria-hidden="true"
        className={`${collapsed ? "hidden" : ""} ${
          active ? "text-stone-400" : "text-transparent"
        }`}
      >
        /
      </span>
    </button>
  );
}


export function NavigationItem({ item, activeScreen, collapsed, onNavigate }: { item: Item; activeScreen: string; collapsed: boolean; onNavigate: (route: string) => void }) {
  if (item.visible === false) return null;
  return <NavigationButton label={item.label} icon={item.icon} active={item.route === activeScreen || !!item.activeFor?.includes(activeScreen)} collapsed={collapsed} variant={item.variant} onClick={() => onNavigate(item.route)} />;
}
