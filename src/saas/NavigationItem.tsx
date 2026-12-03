import { PlugZap } from "lucide-react";
import { useSaasFeature } from "./integration";

type SaasNavigationItemProps = {
  activeScreen: string;
  collapsed: boolean;
  onNavigate: (screen: string) => void;
};

/** Optional SaaS navigation entry; the generic application shell only hosts it. */
export function SaasNavigationItem({ activeScreen, collapsed, onNavigate }: SaasNavigationItemProps) {
  const { enabled } = useSaasFeature();
  if (!enabled) return null;

  const active = activeScreen === "SaaS";
  const activeClasses = "border-stone-300 bg-stone-100 text-stone-950 shadow-sm";
  const idleClasses = "border-transparent bg-transparent text-stone-600 hover:bg-stone-100 hover:text-stone-950";

  return (
    <button
      aria-current={active ? "page" : undefined}
      aria-label={collapsed ? "SaaS" : undefined}
      className={`group relative flex w-full items-center rounded-xl border py-2 text-left text-[13px] motion-control duration-150 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 ${collapsed ? "justify-center px-0" : "justify-between px-3"} ${active ? activeClasses : idleClasses}`}
      onClick={() => onNavigate("SaaS")}
      title="SaaS"
      type="button"
    >
      {active ? <span aria-hidden="true" className="pointer-events-none absolute inset-y-1 left-0.5 w-0.5 rounded-full bg-amber-500" /> : null}
      <span className={`relative z-10 flex min-w-0 items-center ${collapsed ? "justify-center gap-0" : "gap-2"}`}>
        <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${collapsed ? "hidden" : ""} ${active ? "bg-amber-500" : "bg-stone-300 group-hover:bg-stone-400"}`} />
        <PlugZap aria-hidden="true" className={`h-4 w-4 shrink-0 ${active ? "text-amber-600" : "text-stone-500"}`} />
        <span className={`truncate font-medium ${collapsed ? "sr-only" : ""}`}>SaaS</span>
      </span>
    </button>
  );
}
