import { describe, expect, it } from "vitest";
import { officialQuotaDisplay } from "../src/lib/officialQuota";
import type { RouteCredential } from "../src/lib/api/types";

function account(overrides: Partial<RouteCredential> = {}): RouteCredential {
  return { kind: "official", provider: "openai", platform: "codex", config_json: "{}", ...overrides } as RouteCredential;
}

describe("officialQuotaDisplay", () => {
  it("does not misread repository-synthesized timestamps as refresh or reset provenance", () => {
    const reset = "2026-12-01T01:00:00Z";
    const display = officialQuotaDisplay(account({ primary_remain: 10, reset_primary: reset, quota_updated_at: reset,
      config_json: JSON.stringify({ primary_remain: 10, reset_primary: reset }),
    }));
    expect(display.updatedAt).toBeNull();
    expect(display.windows[0].resetAt).toBe(reset);
    const updated = "2026-11-30T12:00:00Z";
    const refreshOnly = officialQuotaDisplay(account({ primary_remain: 10, reset_primary: updated, quota_updated_at: updated,
      config_json: JSON.stringify({ primary_remain: 10, quota_updated_at: updated }),
    }));
    expect(refreshOnly.updatedAt).toBe(updated);
    expect(refreshOnly.windows[0].resetAt).toBeNull();
  });

  it("separates both reset windows from the refresh timestamp", () => {
    const display = officialQuotaDisplay(account({
      primary_remain: 0, weekly_remain: 64,
      reset_primary: "2026-12-01T01:00:00Z", reset_weekly: "2026-12-06T00:00:00Z",
      quota_updated_at: "2026-11-30T12:00:00Z",
    }));
    expect(display.windows).toEqual([
      { id: "primary", label: "5H额度", remaining: 0, unit: null, resetAt: "2026-12-01T01:00:00Z" },
      { id: "weekly", label: "周额度", remaining: 64, unit: null, resetAt: "2026-12-06T00:00:00Z" },
    ]);
    expect(display.updatedAt).toBe("2026-11-30T12:00:00Z");
  });

  it("does not turn a refresh time into a reset time or invent zero quotas", () => {
    const display = officialQuotaDisplay(account({ config_json: JSON.stringify({ quota_updated_at: "2026-11-30T12:00:00Z" }) }));
    expect(display.windows).toEqual([]);
    expect(display.updatedAt).toBe("2026-11-30T12:00:00Z");
  });

  it("uses Gemini model buckets, not stale OpenAI five-hour or weekly fields", () => {
    const display = officialQuotaDisplay(account({ provider: "gemini", primary_remain: 90, weekly_remain: 80,
      config_json: JSON.stringify({ quota_windows: [
        { id: "gemini-pro:0", label: "gemini-pro", remaining: 42.5, unit: "percent", reset_at: "2026-12-01T00:00:00Z" },
        { id: "gemini-flash:1", label: "gemini-flash", remaining: 0, unit: "count", reset_at: null },
      ] }),
    }));
    expect(display.windows).toHaveLength(2);
    expect(display.windows[0]).toMatchObject({ label: "gemini-pro", remaining: 42.5, unit: "percent" });
    expect(display.windows[1]).toMatchObject({ remaining: 0, unit: "count", resetAt: null });
    expect(display.windows.some(w => /5H|周/.test(w.label))).toBe(false);
  });

  it("distinguishes missing data from unsupported provider queries", () => {
    expect(officialQuotaDisplay(account({ provider: "gemini" })).notice?.label).toBe("额度暂未获取");
    expect(officialQuotaDisplay(account({ provider: "copilot" })).notice?.label).toBe("额度查询暂不支持");
    expect(officialQuotaDisplay(account({ provider: "claude", primary_remain: 0 })).notice).toBeNull();
  });

  it("keeps missing quotas unknown for Gemini and unsupported providers", () => {
    for (const provider of ["gemini", "copilot", "unknown"]) {
      expect(officialQuotaDisplay(account({ provider, primary_remain: 99, weekly_remain: 99 })).windows).toEqual([]);
    }
  });

  it("ignores invalid windows and preserves reset-only windows", () => {
    const display = officialQuotaDisplay(account({ provider: "gemini", config_json: JSON.stringify({ quota_windows: [
      null, { id: "bad", label: "bad", remaining: "oops" },
      { id: "reset", label: "gemini-pro", reset_at: "2026-12-01T00:00:00Z" },
    ] }) }));
    expect(display.windows).toEqual([{ id: "reset", label: "gemini-pro", remaining: null, unit: null, resetAt: "2026-12-01T00:00:00Z" }]);
    expect(officialQuotaDisplay(account({ kind: "api", primary_remain: 50 })).windows).toEqual([]);
  });
});
