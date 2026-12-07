import type { ContributionIssue, NavigationNode, ScreenContribution, SettingsContribution } from "./contributions";

/** Validate static descriptors without rendering, requesting data or registering globals. */
export function validateContributions(input: {
  screens: readonly ScreenContribution[];
  navigation: readonly NavigationNode[];
  settings: readonly SettingsContribution[];
}): readonly ContributionIssue[] {
  const issues: ContributionIssue[] = [];
  const checkId = (seen: Set<string>, id: string) => {
    if (seen.has(id)) issues.push({ code: "duplicate-id", id });
    seen.add(id);
  };
  const screenIds = new Set<string>();
  const routes = new Map<string, ScreenContribution>();
  for (const screen of input.screens) {
    checkId(screenIds, screen.id);
    if (routes.has(screen.route)) issues.push({ code: "duplicate-route", id: screen.id, target: screen.route });
    else routes.set(screen.route, screen);
  }
  for (const screen of input.screens) {
    if (!screen.access.allowed && !routes.get(screen.access.fallback)?.access.allowed) {
      issues.push({ code: "invalid-fallback", id: screen.id, target: screen.access.fallback });
    }
  }
  const navigationIds = new Set<string>();
  const checkNavigation = (node: NavigationNode) => {
    checkId(navigationIds, node.id);
    if (node.kind === "group") {
      node.items.forEach(checkNavigation);
    } else {
      for (const target of new Set([node.route, ...(node.activeFor ?? [])])) {
        if (!routes.has(target)) issues.push({ code: "unknown-route", id: node.id, target });
      }
    }
  };
  input.navigation.forEach(checkNavigation);
  const settingsIds = new Set<string>();
  input.settings.forEach((item) => checkId(settingsIds, item.id));
  return issues;
}
