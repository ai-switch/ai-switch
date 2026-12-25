/**
 * Client-side mirror of the Codex catalog defaults in
 * `src-tauri/src/services/route_model_capability.rs`.
 *
 * The mapping editor has to show which context window and which reasoning
 * efforts a row will advertise *before* the account is saved, and the backend is
 * what actually writes the catalog. So the two tables have to agree: change one
 * and change the other. A mapping that declares nothing keeps using the
 * baseline, which is how every mapping written before these fields existed
 * behaves.
 */

/** Efforts the editor offers. The backend keeps whatever is stored, so this list
 * bounds what the UI can produce rather than what the catalog can carry. */
export const CODEX_REASONING_LEVEL_OPTIONS = [
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
  "ultra",
] as const;

/** GPT baseline models ship with a known effort ladder; the editor preselects it
 * so "auto" and "explicit" start from the same place.
 *
 * `gpt-6.1-sol` stops at `max` on purpose: its Responses upstream rejects
 * `ultra` ("Supported values are ... and 'max'"), and the default effort is the
 * last tier of this ladder, so advertising `ultra` would make every fresh
 * account fail its first request. */
const CODEX_BASELINE_REASONING_PROFILES: Record<string, readonly string[]> = {
  "gpt-6-astra": ["low", "medium", "high", "xhigh", "max", "ultra"],
  "gpt-6.1-sol": ["low", "medium", "high", "xhigh", "max"],
  "gpt-6.2-astra": ["low", "medium", "high", "xhigh", "max"],
  "gpt-6.2-sol": ["low", "medium", "high", "xhigh", "max"],
  "gpt-6.3-astra": ["low", "medium", "high", "xhigh", "max", "ultra"],
  "gpt-6.3-sol": ["low", "medium", "high", "xhigh", "max"],
  "gpt-6.4-astra": ["low", "medium", "high", "xhigh", "max", "ultra"],
  "gpt-5.6-sol": ["low", "medium", "high", "xhigh", "max", "ultra"],
  "gpt-5.6-terra": ["low", "medium", "high", "xhigh", "max", "ultra"],
  "gpt-5.6-luna": ["low", "medium", "high", "xhigh", "max"],
  "gpt-5.5": ["low", "medium", "high", "xhigh"],
};

/** Anything the profile table does not know — a relay's own model id — starts on
 * the three efforts every reasoning model understands. */
const CODEX_DEFAULT_REASONING_LEVELS: readonly string[] = ["low", "medium", "high"];

/** DeepSeek‑V4 family: the generic three plus `max`, matching
 * `DEEPSEEK_V4_REASONING_LEVELS` on the Rust side. */
const CODEX_DEEPSEEK_V4_REASONING_LEVELS: readonly string[] = [
  "low",
  "medium",
  "high",
  "max",
];

function isDeepSeekV4Model(model: string): boolean {
  const name = model.trim().toLowerCase();
  const bare = name.slice(name.lastIndexOf("/") + 1);
  return name.startsWith("deepseek-v4") || bare.startsWith("deepseek-v4");
}

/** The ladder the tables describe for a model, or `null` when nothing does.
 *
 * Shared by both previews on purpose. They used to disagree for DeepSeek‑V4:
 * `codexBaselineReasoningLevels` answered three tiers while
 * `thirdPartyDefaultReasoningLevels` answered four, so the same undeclared model
 * showed a different menu in the Codex catalog and in a third-party client — and
 * the Codex row, which is the one the per-mapping declaration is written for,
 * silently dropped `max`. */
function describedReasoningLevels(model: string): readonly string[] | null {
  const name = model.trim().toLowerCase();
  const baseline = CODEX_BASELINE_REASONING_PROFILES[name];
  if (baseline) {
    return baseline;
  }
  return isDeepSeekV4Model(name) ? CODEX_DEEPSEEK_V4_REASONING_LEVELS : null;
}

export function codexBaselineReasoningLevels(model: string): readonly string[] {
  return describedReasoningLevels(model) ?? CODEX_DEFAULT_REASONING_LEVELS;
}

/**
 * Reasoning ladder advertised to **third-party clients** (ZCode, WorkBuddy,
 * CodeBuddy) for a model whose account declared no reasoning efforts.
 *
 * Mirrors `default_third_party_reasoning_levels` on the Rust side. A model the
 * profile table describes advertises **its own** ladder — Codex already shows all
 * six of `gpt-6-astra`'s tiers, and the generic three would read as "no reasoning
 * control" on a third-party client. DeepSeek‑V4 upstreams get `max` on top of the
 * generic three, the same ladder the Codex catalog writes, so the editor preview
 * matches what the catalog produces.
 */
export function thirdPartyDefaultReasoningLevels(
  upstreamModel: string,
): readonly string[] {
  return describedReasoningLevels(upstreamModel) ?? CODEX_DEFAULT_REASONING_LEVELS;
}

/**
 * What one row will actually advertise. An absent *or empty* list means "use the
 * baseline": the editor writes an empty list when the user unticks every box,
 * and an empty effort menu would leave the client with nothing to pick.
 */
export function codexEffectiveReasoningLevels(
  model: string,
  declared: string[] | null | undefined,
): readonly string[] {
  const normalized = normalizeCodexReasoningLevels(declared);
  return normalized.length > 0 ? normalized : codexBaselineReasoningLevels(model);
}

/**
 * The tier a client should preselect for one row. Mirrors the Rust
 * `codex_reasoning_metadata` default: the **highest** advertised tier, so a model
 * opens at its deepest reasoning effort rather than a conservative default. The
 * list is already ordered low → high, so the last entry is the top tier.
 *
 * Returns `null` when the row has no tiers (audio, image, plain chat) — there is
 * nothing to preselect.
 */
export function codexDefaultReasoningLevel(
  model: string,
  declared: string[] | null | undefined,
): string | null {
  const levels = codexEffectiveReasoningLevels(model, declared);
  return levels.length > 0 ? levels[levels.length - 1] : null;
}

/** Trim, lowercase, dedupe and drop anything the bridges cannot express — the
 * same normalization the backend applies, so a round trip through the editor
 * cannot change what gets advertised.
 *
 * An unrecognised effort is discarded rather than displayed. It used to be kept
 * so a save would not silently drop it, but the catalog now filters it out on the
 * way to the client, and the protocol bridges answer `None` for a name they do
 * not know — which strips reasoning from the request instead of failing it. So
 * showing `insane` as an available tier would offer a checkbox that quietly does
 * nothing. */
export function normalizeCodexReasoningLevels(
  declared: string[] | null | undefined,
): string[] {
  if (!Array.isArray(declared)) {
    return [];
  }
  const seen = new Set<string>();
  const normalized: string[] = [];
  for (const level of declared) {
    if (typeof level !== "string") {
      continue;
    }
    const value = level.trim().toLowerCase();
    if (!value || seen.has(value)) {
      continue;
    }
    if (!CODEX_REASONING_LEVEL_OPTIONS.some((option) => option === value)) {
      continue;
    }
    seen.add(value);
    normalized.push(value);
  }
  return normalized;
}

/** True when the row leans on the baseline instead of a hand-picked list. */
export function usesCodexBaselineReasoning(
  declared: string[] | null | undefined,
): boolean {
  return normalizeCodexReasoningLevels(declared).length === 0;
}

/**
 * Context windows offered as one-click choices.
 *
 * Deliberately decimal (1M = 1_000_000, not 1_048_576): the Claude 1M tier uses
 * the binary value as its marker, and matching it here would make a Codex row
 * look like a Claude 1M declaration to the CPA transfer format.
 */
export const CODEX_CONTEXT_WINDOW_OPTIONS = [
  { value: 64_000, label: "64K" },
  { value: 128_000, label: "128K" },
  { value: 192_000, label: "192K" },
  { value: 200_000, label: "200K" },
  { value: 256_000, label: "256K" },
  { value: 400_000, label: "400K" },
  { value: 512_000, label: "512K" },
  { value: 1_000_000, label: "1M" },
] as const;

/** Written into the catalog when a row declares no window and its upstream model
 * is not one of the known 1M families. Mirrors `CODEX_DEFAULT_CONTEXT_WINDOW` on
 * the Rust side — the conservative number on purpose: under-claiming only makes
 * Codex compact early, while over-claiming lets it pack to 95% of a window the
 * upstream does not have and the turn dies on a 400. A row that knows better
 * declares its own value. */
export const CODEX_DEFAULT_CONTEXT_WINDOW = 128_000;

/** Decimal 1M, for the same reason the option list uses it. */
export const CODEX_ONE_M_CONTEXT_WINDOW = 1_000_000;

/** Largest window a mapping may declare. `context_window` is a `u32` on the Rust
 * side, so a larger number would fail to deserialize and reject the whole save;
 * the custom entry field caps here instead of letting a typo through. */
export const CODEX_CONTEXT_WINDOW_MAX = 4_294_967_295;

/**
 * Upstream model families that really serve 1M context, matched on the start of
 * the mapped-to name so every dated or sized variant is covered
 * (`deepseek-v4-flash-0731`, `glm-5.3-air`, …).
 */
export const CODEX_ONE_M_UPSTREAM_PREFIXES = [
  "deepseek-v4",
  "glm-5.2",
  "glm-5.3",
  "qwen-3.8",
  "kimi-k3",
  // Claude series served through a `message` (OpenAI-compatible) upstream also
  // offer 1M context; mirror `is_claude_route_model` so Codex is told the full
  // window. Keep in sync with the Rust `CODEX_ONE_M_UPSTREAM_PREFIXES`.
  "claude-",
  "anthropic/claude-",
] as const;

/** Shipped context windows for the baseline models the pool advertises when an
 * account has no mappings. These are not one-click editor options: a user can
 * still declare a different number, and the pool merge keeps the maximum. */
const CODEX_BASELINE_CONTEXT_WINDOWS: Record<string, number> = {
  "gpt-6-astra": 1_050_000,
  "gpt-6.1-sol": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-6.2-astra": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-6.2-sol": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-6.3-astra": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-6.3-sol": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-6.4-astra": CODEX_ONE_M_CONTEXT_WINDOW,
  "gpt-5.6-sol": 272_000,
  "gpt-5.6-terra": 272_000,
  "gpt-5.6-luna": 272_000,
  "gpt-5.5": 272_000,
};

/**
 * The window a row will advertise when it declares none. Keyed by the *upstream*
 * model, not the alias the client asks for, since the window is a property of
 * what actually serves the request.
 *
 * Relays publish these families under a vendor path as often as bare
 * (`z-ai/glm-5.3`), so the last path segment is tried too — otherwise the same
 * model would silently fall back to the generic default on half the relays.
 */
export function codexDefaultContextWindow(upstreamModel: string): number {
  const name = upstreamModel.trim().toLowerCase();
  const bare = name.slice(name.lastIndexOf("/") + 1);
  if (CODEX_ONE_M_UPSTREAM_PREFIXES.some((prefix) => name.startsWith(prefix) || bare.startsWith(prefix))) {
    return CODEX_ONE_M_CONTEXT_WINDOW;
  }
  return CODEX_BASELINE_CONTEXT_WINDOWS[name] ?? CODEX_BASELINE_CONTEXT_WINDOWS[bare] ?? CODEX_DEFAULT_CONTEXT_WINDOW;
}

/** Label for a stored window, including one an import brought in that is not on
 * the option list. */
export function codexContextWindowLabel(value: number): string {
  const known = CODEX_CONTEXT_WINDOW_OPTIONS.find((option) => option.value === value);
  if (known) {
    return known.label;
  }
  if (value >= 1_000_000 && value % 1_000_000 === 0) {
    return `${value / 1_000_000}M`;
  }
  if (value >= 1_000 && value % 1_000 === 0) {
    return `${value / 1_000}K`;
  }
  return String(value);
}

/** Reads a stored `context_window`, rejecting the shapes a hand-edited config or
 * an older export can hold. */
export function normalizeCodexContextWindow(
  value: unknown,
): number | null {
  const parsed =
    typeof value === "number"
      ? value
      : typeof value === "string" && value.trim()
        ? Number(value)
        : Number.NaN;
  if (!Number.isFinite(parsed) || parsed <= 0) {
    return null;
  }
  return Math.trunc(parsed);
}
