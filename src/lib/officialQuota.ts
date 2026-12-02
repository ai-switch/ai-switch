//! Display helper for provider-specific quota windows. Unknown or unavailable
//! data stays unknown; it is never shown as zero.

export type OfficialQuotaWindowDisplay = {
  id: "primary" | "weekly";
  label: string;
  remaining: number | null;
  resetAt: string | null;
};

export type OfficialQuotaDisplay = {
  windows: OfficialQuotaWindowDisplay[];
  refreshedAt: string | null;
  unknown: boolean;
};

type QuotaLike = {
  provider?: string | null;
  primary_remain?: number | null;
  weekly_remain?: number | null;
  reset_primary?: string | null;
  reset_weekly?: string | null;
  quota_updated_at?: string | null;
};

const KNOWN = new Set(["openai", "codex", "claude", "anthropic", "gemini", "google", "grok", "xai"]);

export function officialQuotaDisplay(credential: QuotaLike): OfficialQuotaDisplay {
  const provider = credential.provider?.trim().toLowerCase() ?? "";
  const unknown = !KNOWN.has(provider);
  const windows: OfficialQuotaWindowDisplay[] = [];
  if (!unknown && credential.primary_remain !== null && credential.primary_remain !== undefined) {
    windows.push({
      id: "primary",
      label: "5h",
      remaining: credential.primary_remain,
      resetAt: credential.reset_primary ?? null,
    });
  }
  if (!unknown && credential.weekly_remain !== null && credential.weekly_remain !== undefined) {
    windows.push({
      id: "weekly",
      label: "weekly",
      remaining: credential.weekly_remain,
      resetAt: credential.reset_weekly ?? null,
    });
  }
  return {
    windows,
    refreshedAt: credential.quota_updated_at ?? null,
    unknown,
  };
}
