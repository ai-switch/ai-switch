import { useState } from "react";
import { BarChart3, Bot, Boxes, History, Images, Info, Layers3, Network, PlugZap, Puzzle, ScrollText, Server, Settings2, Sparkles } from "lucide-react";
import type { NavigationNode, NavigationItem } from "../app/contributions";
import { modalityScreenById } from "../lib/accountModalities";
import { useI18n } from "../lib/i18n";

// 与 OT 插件一致的扁平主导航：网关、供应商、智能体、流量、会话、统计、请求日志、插件、其他、设置、关于。
// 独立版专属页面（SaaS、更新）由宿主从 navigationExtensions 注入。
export const settingsFeatureScreens = ["Log", "Insights", "Updates"] as const;

export function useHostNavigation(_options: { activeScreen: string }): readonly NavigationNode[] {
  const { t } = useI18n();
  const [otherOpen, setOtherOpen] = useState(false);
  const item = (route: string, label: string, icon: NavigationItem["icon"], extra: Partial<NavigationItem> = {}): NavigationItem => ({ kind: "item", id: `core:${route}`, route, label, icon, ...extra });
  return [
    item("Gateway", t("nav.gateway"), Server, { variant: "primary" }),
    item("Suppliers", t("nav.suppliers"), Boxes, { variant: "primary", activeFor: Object.values(modalityScreenById) }),
    item("ClientSetup", t("nav.agents"), Bot),
    item("Traffic", t("nav.traffic"), Network),
    item("Sessions", t("nav.sessions"), History),
    item("Stats", t("nav.stats"), BarChart3),
    item("RequestLog", t("nav.requestLog"), ScrollText),
    item("Plugins", t("nav.plugins"), Puzzle),
    { kind: "group", id: "core:other", label: t("nav.other"), icon: Layers3, collapsible: true, expanded: otherOpen, onToggle: () => setOtherOpen(value => !value), items: [
      item("ImageGen", t("nav.imagegen"), Images),
      item("MCP", t("nav.mcp"), PlugZap),
      item("Skills", t("nav.skills"), Sparkles),
    ] },
    item("Settings", t("nav.settings"), Settings2, { activeFor: settingsFeatureScreens }),
    item("About", t("nav.about"), Info),
  ];
}