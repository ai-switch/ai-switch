import { describe, expect, it } from "vitest";
import { officialQuotaDisplay } from "../src/lib/officialQuota";

describe("official quota display", () => {
  it("keeps unknown providers unknown rather than showing zero", () => {
    const result = officialQuotaDisplay({ provider: "mystery", primary_remain: 0, weekly_remain: 0 });
    expect(result.unknown).toBe(true);
    expect(result.windows).toEqual([]);
  });

  it("uses real values and distinct reset/refresh timestamps", () => {
    const result = officialQuotaDisplay({
      provider: "gemini",
      primary_remain: 120,
      weekly_remain: 800,
      reset_primary: "2026-12-02T00:00:00Z",
      reset_weekly: "2026-12-08T00:00:00Z",
      quota_updated_at: "2026-12-01T10:00:00Z",
    });
    expect(result.unknown).toBe(false);
    expect(result.windows.map((window) => window.label)).toEqual(["5h", "weekly"]);
    expect(result.windows[0].resetAt).toBe("2026-12-02T00:00:00Z");
    expect(result.refreshedAt).toBe("2026-12-01T10:00:00Z");
  });

  it("omits missing windows without inventing data", () => {
    const result = officialQuotaDisplay({ provider: "claude" });
    expect(result.windows).toEqual([]);
    expect(result.refreshedAt).toBeNull();
  });
});
