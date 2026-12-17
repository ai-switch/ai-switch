import type { RoutePoolGroup } from "./api/types";
import type { TranslationKey } from "./i18n";

export function routePoolGroupLabel(
  group: RoutePoolGroup,
  groups: readonly RoutePoolGroup[],
  t: (key: TranslationKey) => string,
): string {
  return group.id === "claude-default" && groups.some((other) => other.id === "codex-default" && other.name === group.name)
    ? `${group.name} · ${t("accounts.legacyClaudeGroup")}`
    : group.name;
}
