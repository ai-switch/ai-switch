//! Build Claude Code `/model` candidates from the unified model pool.
//! Only enabled, mapped upstream model IDs are used; display names are labels.

export type MappedSlot = {
  accountId: string;
  enabled: boolean;
  vendor?: string | null;
  models: Array<{ to: string; displayName?: string | null }>;
};

export function buildClaudeModelCandidates(slots: MappedSlot[]): string[] {
  const seen = new Set<string>();
  for (const slot of slots) {
    if (!slot.enabled) continue;
    for (const mapping of slot.models) {
      const model = mapping.to?.trim();
      if (model) seen.add(model);
    }
  }
  return [...seen].sort((left, right) => left.localeCompare(right));
}

export function describeCandidate(
  candidates: string[],
  model: string,
): { label: string; available: boolean } {
  return {
    label: candidates.includes(model) ? model : `${model}（账号已移除或禁用）`,
    available: candidates.includes(model),
  };
}
