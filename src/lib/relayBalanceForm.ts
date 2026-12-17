import type {
  ProviderBalanceConfig,
  ProviderFeatureChange,
  RegisteredProvider,
  RelayBalanceConfig,
  RelayBalanceProvider,
  RelayBalanceSelectionConfig,
  RelayBalanceSnapshot,
} from "./api/types";

type Config = Record<string, unknown>;

function object(value: unknown): Config | undefined {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Config : undefined;
}

function stringFromRecord(record: Config, key: string) {
  const value = record[key];
  return typeof value === "string" ? value.trim() : "";
}

/// Form shape for `config_json.relay_balance`. "none" is a UI-only value: an
/// account with querying off carries no `relay_balance` key at all. Provider
/// owned drivers use their fully-qualified driver id as `provider` here; the
/// generic form does not interpret their settings.
export type RelayBalanceFormState = {
  provider: string;
  unavailableId?: string;
  disabledProvider?: string;
  pluginSettings?: Config;
  endpoint: string;
  remainingPath: string;
  usedPath: string;
  limitPath: string;
  planPath: string;
  unit: string;
  divisor: string;
};

export const relayBalanceProviderOptions: Array<{
  value: RelayBalanceProvider | "none";
  label: string;
  hint: string;
}> = [
  { value: "none", label: "关闭", hint: "不查询余额" },
  {
    value: "new_api",
    label: "new-api",
    hint: "用账号自己的 API Key 查 /api/usage/token/，无需额外填写；仅在找不到查询接口时尝试 sub2api",
  },
  {
    value: "sub2api",
    label: "sub2api",
    hint: "用账号自己的 API Key 查 /v1/usage，无需额外填写；仅在找不到查询接口时尝试 new-api",
  },
  {
    value: "ai-switch-saas",
    label: "AI Switch SaaS",
    hint: "用 SaaS 个人设置里的账户安全密钥查 /v1/usage；不会使用模型 API Key",
  },
  { value: "custom", label: "自定义", hint: "自己填请求 URL 与取值路径" },
];

export const emptyRelayBalanceForm: RelayBalanceFormState = {
  provider: "none",
  endpoint: "",
  remainingPath: "",
  usedPath: "",
  limitPath: "",
  planPath: "",
  unit: "",
  divisor: "",
};

/// The relay panel account's own credentials, used to read a balance that an
/// uncapped new-api key cannot report. Both live in `secret_payload_json` rather
/// than the `relay_balance` config block, so they are tracked apart from the form
/// above.
export type RelayBalancePanelAccount = {
  accessToken: string;
  userId: string;
};

export const emptyRelayBalancePanelAccount: RelayBalancePanelAccount = {
  accessToken: "",
  userId: "",
};

export function relayBalancePanelAccountFromSecret(
  secret: Record<string, unknown>,
): RelayBalancePanelAccount {
  return {
    accessToken: stringFromRecord(secret, "relay_balance_access_token"),
    userId: stringFromRecord(secret, "relay_balance_access_token_user_id"),
  };
}

function protocol(value: unknown): RelayBalanceProvider | undefined {
  switch (value) {
    case "new-api": case "newapi": case "new_api": return "new_api";
    case "sub_2_api": case "sub2api": return "sub2api";
    case "ai_switch_saas": case "ai-switch-saas": return "ai-switch-saas";
    case "custom": return "custom";
  }
}

export function isBuiltinDriver(value: unknown): value is RelayBalanceProvider {
  return typeof value === "string" && relayBalanceProviderOptions.some(option => option.value !== "none" && option.value === value);
}

export function balanceFeature(provider?: RegisteredProvider) {
  return provider?.available ? provider.features.find(f => f.kind === "balance") : undefined;
}

function pluginDriver(owner: RegisteredProvider | undefined, value: unknown): string | undefined {
  const driver = typeof value === "string" ? value.trim() : "";
  const feature = balanceFeature(owner);
  return owner?.pack_id && feature && driver === `${owner.id}:${feature.id}` && feature.drivers.includes(driver) ? driver : undefined;
}

function formFromBlock(block: Config, owner?: RegisteredProvider): RelayBalanceFormState {
  if ("provider" in block && "driver_id" in block) return { ...emptyRelayBalanceForm, provider: "unavailable", unavailableId: "重复的余额驱动" };
  const builtin = protocol(block.provider);
  if (builtin) {
    const divisor = block.divisor;
    return {
      provider: builtin,
      endpoint: stringFromRecord(block, "endpoint"),
      remainingPath: stringFromRecord(block, "remaining_path"),
      usedPath: stringFromRecord(block, "used_path"),
      limitPath: stringFromRecord(block, "limit_path"),
      planPath: stringFromRecord(block, "plan_path"),
      unit: stringFromRecord(block, "unit"),
      divisor: typeof divisor === "number" && Number.isFinite(divisor) ? String(divisor) : "",
    };
  }
  const driver = pluginDriver(owner, block.driver_id);
  if (driver) {
    return {
      ...emptyRelayBalanceForm,
      provider: driver,
      pluginSettings: object(block.settings) ?? {},
    };
  }
  const id = block.driver_id ?? block.provider;
  return {
    ...emptyRelayBalanceForm,
    provider: "unavailable",
    unavailableId: typeof id === "string" ? id : "未知配置",
  };
}

export function relayBalanceFormFromConfig(config: Config, owner?: RegisteredProvider): RelayBalanceFormState {
  const raw = config.relay_balance;
  const block = object(raw);
  const off = raw == null || (typeof raw === "string" && raw.trim().toLowerCase() === "none") ||
    (block && !('driver_id' in block) && typeof block.provider === "string" && ["", "none"].includes(block.provider.trim().toLowerCase()));
  if (off) {
    const drafts = object(object(config.provider_options)?.disabled_drafts);
    const saved = object(drafts?.[balanceFeature(owner)?.id ?? "$balance"] ?? drafts?.$balance);
    if (!saved) return emptyRelayBalanceForm;
    const restored = formFromBlock(saved, owner);
    if (restored.provider === "unavailable") return emptyRelayBalanceForm;
    return { ...restored, provider: "none", disabledProvider: restored.provider };
  }
  if (!block) return { ...emptyRelayBalanceForm, provider: "unavailable", unavailableId: "未知配置" };
  return formFromBlock(block, owner);
}

export function canRefreshBalance(form: RelayBalanceFormState): boolean {
  return form.provider !== "none" && form.provider !== "unavailable" && !relayBalanceFormError(form);
}

// This is a form-local key, never a transport/query-cache key or a log value.
export function balanceScope(config: Config): string {
  return JSON.stringify([config.base_url, config.interface_format, config.relay_balance]);
}

function settings(form: RelayBalanceFormState): RelayBalanceSelectionConfig | undefined {
  if (form.provider === "none" || form.provider === "unavailable") return undefined;
  if (!isBuiltinDriver(form.provider)) {
    const plugin: ProviderBalanceConfig = {
      driver_id: form.provider,
      settings: form.pluginSettings ?? {},
    };
    return plugin;
  }
  const block: RelayBalanceConfig = { provider: form.provider };
  if (form.provider === "custom") {
    block.endpoint = form.endpoint.trim();
    block.remaining_path = form.remainingPath.trim();
    for (const [key, value] of [
      ["used_path", form.usedPath],
      ["limit_path", form.limitPath],
      ["plan_path", form.planPath],
      ["unit", form.unit],
    ] as const) {
      const trimmed = value.trim();
      if (trimmed) {
        block[key] = trimmed;
      }
    }
    const divisor = Number(form.divisor.trim());
    if (form.divisor.trim() && Number.isFinite(divisor) && divisor > 0) {
      block.divisor = divisor;
    }
  }
  return block;
}

export function balanceDriverOptions(provider?: RegisteredProvider, allowCustom = true) {
  const builtins = allowCustom
    ? relayBalanceProviderOptions
    : relayBalanceProviderOptions.filter(option => option.value !== "custom");
  const feature = balanceFeature(provider);
  const pluginOptions = (feature?.drivers ?? [])
    .filter(driver => pluginDriver(provider, driver))
    .map(driver => ({
      value: driver,
      label: feature?.label || `${provider?.label ?? "供应商"} 专属`,
      hint: feature?.help || "由供应商插件提供，仅对当前账号生效",
    }));
  return [...builtins, ...pluginOptions];
}

export function balanceDraftChange(provider: RegisteredProvider, form: RelayBalanceFormState): ProviderFeatureChange | undefined {
  const feature = balanceFeature(provider);
  const block = settings(form);
  if (!feature || !block) return undefined;
  if ("driver_id" in block) {
    if (!pluginDriver(provider, block.driver_id)) return undefined;
    return { id: feature.id, enabled: true, driver: block.driver_id, settings: block.settings ?? {} };
  }
  if (!feature.drivers.includes(block.provider)) return undefined;
  return {
    id: feature.id,
    enabled: true,
    driver: block.provider,
    ...(block.provider === "custom" ? { settings: block } : {}),
  };
}

function normalizedStoredSelection(config: Config): RelayBalanceSelectionConfig | undefined {
  const block = object(config.relay_balance);
  if (!block) return undefined;
  if (typeof block.driver_id === "string" && block.driver_id.trim()) {
    return { driver_id: block.driver_id.trim(), settings: object(block.settings) ?? {} };
  }
  const provider = protocol(block.provider);
  if (!provider) return undefined;
  const form = formFromBlock({ ...block, provider });
  return settings(form);
}

export function writeRelayBalanceToConfig(
  config: Config,
  form: RelayBalanceFormState,
  snapshot: RelayBalanceSnapshot | null,
  owner?: RegisteredProvider,
): Config {
  const next = { ...config };
  // An unavailable selection is opaque; editing another field must not rewrite it.
  if (form.provider === "unavailable") return next;
  const block = settings(form);
  if (block && "driver_id" in block && owner && !pluginDriver(owner, block.driver_id)) {
    throw new Error("当前供应商不支持该专属余额驱动，请重新选择。");
  }
  if (!block) {
    delete next.relay_balance;
    delete next.relay_balance_snapshot;
  } else if (JSON.stringify(normalizedStoredSelection(config)) !== JSON.stringify(block)) {
    next.relay_balance = block;
    delete next.relay_balance_snapshot;
  } else if (snapshot) {
    // A query inside the drawer can be newer than its original config text.
    next.relay_balance_snapshot = snapshot;
  }
  return next;
}

/// Client-side mirror of `RelayBalanceConfig::validate`, so a bad custom setup
/// is caught before the round trip and can point at the offending tab.
export function relayBalanceFormError(form: RelayBalanceFormState): string | null {
  if (form.provider !== "custom") {
    return null;
  }
  const endpoint = form.endpoint.trim();
  if (!endpoint) {
    return "自定义余额查询需要填写请求 URL";
  }
  if (!endpoint.startsWith("http://") && !endpoint.startsWith("https://")) {
    return "自定义余额查询的请求 URL 必须以 http:// 或 https:// 开头";
  }
  if (!form.remainingPath.trim()) {
    return "自定义余额查询需要填写剩余额度的取值路径";
  }
  for (const path of [form.remainingPath, form.usedPath, form.limitPath, form.planPath]) {
    const trimmed = path.trim();
    if (trimmed && trimmed.split(".").some((segment) => !segment.trim())) {
      return `取值路径 ${trimmed} 不合法：用点号分隔字段名，例如 data.total_available`;
    }
  }
  const divisor = form.divisor.trim();
  if (divisor && (!Number.isFinite(Number(divisor)) || Number(divisor) <= 0)) {
    return "额度换算除数必须是大于 0 的数字";
  }
  return null;
}

export function relayBalanceSnapshotFromConfig(
  config: Record<string, unknown>,
): RelayBalanceSnapshot | null {
  const raw = config.relay_balance_snapshot;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return null;
  }
  return raw as RelayBalanceSnapshot;
}
