import { describe, expect, it } from "vitest";
import {
  buildClaudeModelCandidates,
  describeCandidate,
  type MappedSlot,
} from "../src/lib/claudeModelPicker";

const slots: MappedSlot[] = [
  {
    accountId: "a",
    enabled: true,
    vendor: "claude",
    models: [{ to: "claude-sonnet", displayName: "Sonnet" }, { to: "claude-opus" }],
  },
  { accountId: "b", enabled: false, models: [{ to: "disabled-model" }] },
  { accountId: "c", enabled: true, models: [{ to: "claude-sonnet" }, { to: "  " }] },
];

describe("Claude model mapping", () => {
  it("claude_model_picker_uses_mapped_pool_and_slot", () => {
    const candidates = buildClaudeModelCandidates(slots);
    expect(candidates).toEqual(["claude-opus", "claude-sonnet"]);
    expect(describeCandidate(candidates, "claude-sonnet").available).toBe(true);
    expect(describeCandidate(candidates, "claude-sonnet").label).toBe("claude-sonnet");
  });

  it("claude_model_picker_excludes_disabled_or_removed_accounts", () => {
    const candidates = buildClaudeModelCandidates(slots);
    expect(candidates).not.toContain("disabled-model");
    expect(describeCandidate(candidates, "disabled-model").available).toBe(false);
    expect(buildClaudeModelCandidates([])).toEqual([]);
  });

  it("does not treat display names as upstream ids", () => {
    const candidates = buildClaudeModelCandidates(slots);
    expect(candidates).not.toContain("Sonnet");
  });
});
