import { describe, expect, it } from "vitest";
import { periodSince } from "../src/lib/usageView";

describe("usage time period helpers", () => {
  it("uses the custom local start and treats a missing custom start as incomplete", () => {
    expect(periodSince("custom", "2026-11-20T12:00")).toBe(new Date("2026-11-20T12:00").toISOString());
    expect(periodSince("custom", "")).toBeNull();
  });
});
