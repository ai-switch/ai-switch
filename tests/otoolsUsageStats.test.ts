import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { exportUsageCsv, getUsageOverview } from "../src/lib/api/client";

describe("usage stats and CSV export contracts", () => {
  beforeEach(() => {
    invoke.mockReset();
    vi.restoreAllMocks();
  });

  it("forwards an explicit [since, until) boundary and a non-hour timezone offset", async () => {
    vi.spyOn(Date.prototype, "getTimezoneOffset").mockReturnValue(-330);
    invoke.mockResolvedValueOnce({ content: "", row_count: 0, truncated: false });

    const csv = await exportUsageCsv("2026-01-01T00:00:00Z", "2026-02-01T00:00:00Z");

    expect(invoke).toHaveBeenCalledWith("export_usage_csv", {
      since: "2026-01-01T00:00:00Z",
      until: "2026-02-01T00:00:00Z",
      utc_offset_minutes: 330,
    });
    expect(csv).toEqual({ content: "", row_count: 0, truncated: false });
  });

  it("keeps empty results and the truncation flag distinct", async () => {
    invoke.mockResolvedValueOnce({ content: "\uFEFFheader\n", row_count: 50_001, truncated: true });
    const csv = await exportUsageCsv(null, null);
    expect(csv.row_count).toBe(50_001);
    expect(csv.truncated).toBe(true);
    expect(invoke.mock.calls[0][1]).toMatchObject({ since: null, until: null });
  });

  it("preserves RFC-4180 quoting and the BOM without leaking request bodies", async () => {
    const content =
      "\uFEFFoccurred_at,model\n2026-01-01T00:00:00Z,\"m,\"\"x\"\"\nq\"\n";
    invoke.mockResolvedValueOnce({ content, row_count: 1, truncated: false });
    const csv = await exportUsageCsv(null, null);
    expect(csv.content).toBe(content);
    expect(csv.content).toContain("\"m,\"\"x\"\"\nq\"");
    expect(csv.content).not.toContain("sk-synthetic");
  });

  it("forwards the exclusive end boundary before request-log filters", async () => {
    invoke.mockResolvedValueOnce({ totals: {}, speed: {}, rows: [] });
    await getUsageOverview(
      "2026-11-20T12:00:00Z",
      1,
      20,
      "2026-11-20T13:00:00Z",
      false,
      "cursor",
      null,
    );
    expect(invoke.mock.calls[0][1]).toMatchObject({
      since: "2026-11-20T12:00:00Z",
      until: "2026-11-20T13:00:00Z",
      include_session_only: false,
      client_key: "cursor",
      account_key: null,
    });
  });

  it("keeps the existing overview contract intact", async () => {
    invoke.mockResolvedValueOnce({ totals: {}, speed: {}, rows: [] });
    await getUsageOverview(null, 1, 20);
    expect(invoke.mock.calls[0][0]).toBe("get_usage_overview");
    expect(invoke.mock.calls[0][1]).toMatchObject({ since: null, page: 1, page_size: 20 });
  });
  it("forwards request log filters without changing the statistics default", async () => {
    invoke.mockResolvedValue({ totals: {}, rows: [] });
    await getUsageOverview(null, 2, 20, null, false, "gemini_cli", "credential-stable-id");
    expect(invoke.mock.calls[0][1]).toMatchObject({
      include_session_only: false,
      client_key: "gemini_cli",
      account_key: "credential-stable-id",
      page: 2,
    });
    await getUsageOverview(null, 1, 20, null);
    expect(invoke.mock.calls[1][1]).toMatchObject({
      include_session_only: true,
      client_key: null,
      account_key: null,
    });
  });

});
