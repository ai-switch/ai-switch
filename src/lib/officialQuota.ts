import type { RouteCredential } from "./api/types";

export type OfficialQuotaWindowDisplay = {
  id: string;
  label: string;
  remaining: number | null;
  unit: "percent" | "count" | null;
  resetAt: string | null;
};

type OfficialQuotaDisplay = {
  windows: OfficialQuotaWindowDisplay[];
  updatedAt: string | null;
  notice: { label: string; title: string } | null;
};

function nonempty(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}
function finite(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function legacyNumber(value: unknown): number | null {
  return finite(value) ?? (typeof value === "string" && value.trim() ? finite(Number(value)) : null);
}

export function officialQuotaDisplay(credential: RouteCredential): OfficialQuotaDisplay {
  if (credential.kind !== "official") return { windows: [], updatedAt: null, notice: null };
  let config: Record<string, unknown> = {};
  try {
    const parsed: unknown = JSON.parse(credential.config_json || "{}");
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) config = parsed as Record<string, unknown>;
  } catch { /* A malformed config must not break the account list. */ }
  const configuredUpdate = nonempty(config.quota_updated_at);
  const dtoUpdate = nonempty(credential.quota_updated_at);
  const dtoPrimaryReset = nonempty(credential.reset_primary);
  const dtoWeeklyReset = nonempty(credential.reset_weekly);
  // Legacy repository columns cross-filled reset and refresh timestamps. Only an
  // explicit config update, or a DTO update distinct from its resets, is provenance.
  const updatedAt = configuredUpdate ?? (dtoUpdate !== dtoPrimaryReset && dtoUpdate !== dtoWeeklyReset ? dtoUpdate : null);
  const provider = credential.provider?.trim().toLowerCase();
  const result = (windows: OfficialQuotaWindowDisplay[]): OfficialQuotaDisplay => {
    const supported = ["openai", "claude", "gemini", "grok"].includes(provider ?? "");
    const label = !supported ? "额度查询暂不支持" : updatedAt ? "额度暂未提供" : "额度暂未获取";
    return { windows, updatedAt, notice: windows.some((window) => window.remaining !== null) ? null : {
      label, title: nonempty(config.quota_message) ?? label,
    } };
  };
  // Do not show a cached snapshot that belongs to a different vendor.
  if (nonempty(config.quota_provider) && config.quota_provider !== provider) return { windows: [], updatedAt: null, notice: { label: "额度暂未获取", title: "缓存额度来源与账号 provider 不一致，请刷新" } };
  if (Array.isArray(config.quota_windows)) {
    const windows = config.quota_windows.flatMap((entry, index): OfficialQuotaWindowDisplay[] => {
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) return [];
      const item = entry as Record<string, unknown>;
      const label = nonempty(item.label);
      const remaining = finite(item.remaining);
      const resetAt = nonempty(item.reset_at);
      if (!label || (remaining === null && resetAt === null)) return [];
      return [{ id: nonempty(item.id) ?? String(index), label, remaining,
        unit: item.unit === "percent" || item.unit === "count" ? item.unit : null, resetAt }];
    });
    return result(windows);
  }
  // Only known legacy vendors have these windows. The pool name is NOT a vendor.
  if (provider !== "openai" && provider !== "claude" && provider !== "grok") return result([]);
  const primary = finite(credential.primary_remain) ?? legacyNumber(config.primary_remain) ?? legacyNumber(config.quota_remaining);
  const weekly = finite(credential.weekly_remain) ?? legacyNumber(config.weekly_remain);
  const windows: OfficialQuotaWindowDisplay[] = [];
  const primaryReset = nonempty(config.reset_primary) ?? (dtoPrimaryReset !== configuredUpdate ? dtoPrimaryReset : null);
  const weeklyReset = nonempty(config.reset_weekly) ?? dtoWeeklyReset;
  const realPrimaryReset = primaryReset;
  if (primary !== null || realPrimaryReset !== null) windows.push({ id: "primary", label: provider === "grok" ? "额度" : "5H额度", remaining: primary, unit: null, resetAt: realPrimaryReset });
  if (weekly !== null || weeklyReset !== null) windows.push({ id: "weekly", label: "周额度", remaining: weekly, unit: null, resetAt: weeklyReset });
  return result(windows);
}
