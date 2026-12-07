import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import type { AgentIconPlatform } from "../components/brand/AgentIcon";
import type { AppSettingsView } from "../lib/api/types";

export type ContributionId = `${string}:${string}`;
export type ScreenContribution = {
  id: ContributionId;
  route: string;
  access: { allowed: true } | { allowed: false; fallback: string };
  mount: "while-active" | "after-first-visit";
  render: () => ReactNode;
};
export type NavigationItem = {
  kind: "item";
  id: ContributionId;
  route: string;
  label: string;
  icon: LucideIcon | AgentIconPlatform;
  visible?: boolean;
  activeFor?: readonly string[];
  variant?: "primary" | "standard";
};
export type NavigationGroup = {
  kind: "group";
  id: ContributionId;
  label: string;
  items: readonly NavigationItem[];
  visible?: boolean;
  icon?: LucideIcon;
  collapsible?: boolean;
  expanded?: boolean;
  onToggle?: () => void;
  headerActions?: ReactNode;
};
export type NavigationNode = NavigationItem | NavigationGroup;
export type SettingsTab = "general" | "agents" | "privacy" | "network" | "notifications" | "proxy" | "data" | "logs" | "plugins";
export type SettingsSlot = "plugins.cards" | "general.host" | "network.host";
export type SettingsContributionContext = {
  settings: AppSettingsView;
  onOpenFeature: (screen: string) => void;
  onOpenTab: (tab: SettingsTab) => void;
};
export type SettingsContribution = {
  id: ContributionId;
  slot: SettingsSlot;
  order: number;
  render: (context: SettingsContributionContext) => ReactNode;
};
export type ContributionIssue = {
  code: "duplicate-id" | "duplicate-route" | "unknown-route" | "invalid-fallback";
  id: string;
  target?: string;
};
