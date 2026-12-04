import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronDown, ChevronRight, HelpCircle, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { EndpointRow } from "../components/accounts/EndpointRow";
import { AgentSetupPanel, defaultAgentSetupItems } from "../components/accounts/AgentSetupPanel";
import { GeminiClientsPanel } from "../components/accounts/GeminiClientsPanel";
import { ClaudeSlotSettingsDialog } from "../components/accounts/ClaudeSlotSettingsDialog";
import {
  configureGeminiClient,
  getClaudeSlotPlan,
  getCodexLoginState,
  getClientDirectModes,
  getRoutePool,
  getRouteProxyKey,
  getRouteProxyStatus,
  getSettings,
  listConfigWriteClients,
  listRouteCredentials,
  listRouteProxyModels,
  restoreNativeConfig,
  rollbackConfigSnapshot,
  routeConfigWriteIsStale,
  saveSettings,
  setRoutePoolModelMode,
  updateClaudeAccountSlotMappings,
  writeRouteProxyConfigs,
} from "../lib/api/client";
import type {
  ConfigWriteClientStatus,
  ConfigWriteOutcome,
  RouteCredential,
  RoutePoolModelMode,
} from "../lib/api/types";
import {
  CLAUDE_CODE_CLIENT_KEY,
  ClientIcon,
  DEFAULT_AGENT_PLATFORM,
  MESSAGES_AGENT_PLATFORM,
  clientSetupPlatforms,
  clientConfigWriteHint,
  defaultAgentInterfaceFormat,
  interfaceFormatForClient,
  interfaceFormatHints,
  interfaceFormatLabels,
  type AgentInterfaceFormat,
} from "../lib/clientSetup";
import { poolImageModels as poolImageModelsOf } from "../lib/imageCapability";
import {
  capabilityReason,
  findPlatformCapability,
  operationEnabled,
} from "../lib/platformCapabilities";
import { usePlatformCapabilities } from "../lib/query/platformCapabilities";
import { imageGenerationEndpoint, routeProxyEndpointForPlatform } from "../lib/routeProxyEndpoint";
import { isDesktop } from "../lib/transport";

const fileStatusLabels: Record<string, string> = {
  missing: "未建立",
  managed: "已接管",
  unmanaged: "未接管",
  invalid: "无法解析",
  error: "无法读取",
};

const fileStatusTones: Record<string, string> = {
  managed: "bg-emerald-50 text-emerald-800",
  missing: "bg-stone-100 text-stone-600",
  unmanaged: "bg-amber-50 text-amber-800",
  invalid: "bg-red-50 text-red-700",
  error: "bg-red-50 text-red-700",
};

/**
 * A fresh page preselects only the primary first-party CLI, matching the old
 * Codex tab's default. Claude Code is opt-in: it has its own settings file and
 * fixed `/model` slots, so writing it without an explicit choice would surprise
 * users who only wanted their Codex CLI configured.
 */
function defaultSelectedClientKeys(clients: ConfigWriteClientStatus[]): string[] {
  const firstNative = clients.find(
    (client) => client.native && client.platform === DEFAULT_AGENT_PLATFORM,
  );
  return firstNative ? [firstNative.client_key] : [];
}

/**
 * Chinese copy for config-write failures whose backend message does not convey
 * the consequence. Keyed by error code so the wording stays with the reason.
 */
const configWriteErrorMessages: Record<string, string> = {
  "validation.route_config_existing_invalid":
    "现有配置文件无法解析，已拒绝覆盖以免丢失你的 provider 配置。请先修复该文件再重试。",
  "config.concurrent_modification": "配置文件在写入期间被其他程序修改，未做改动。请重试。",
  "config.pool_models_empty": "算力池中没有可用模型，请先向池中加入账号。",
  "config.client_unavailable": "所选客户端不支持当前接口格式。",
  "config.codex_default_model_unavailable": "所选 Codex 默认模型已不可用，请重新选择模型后重试。",
  "config.codex_login_missing":
    "已开启「保持 Codex 登录态」，但未找到 Codex 登录文件。请先在 Codex 中登录后再写入。",
  "config.codex_login_not_chatgpt":
    "已开启「保持 Codex 登录态」，但当前 Codex 只有 API Key 登录、没有 ChatGPT 登录态。请先执行 codex login 登录，或关闭该开关。",
  "config.codex_login_unreadable":
    "Codex 登录文件无法读取，已拒绝写入以免配置无法鉴权。请检查该文件后重试。",
};

function formatApiError(error: unknown, fallback: string): string {
  const code = (error as { code?: unknown } | null)?.code;
  const details = (error as { details?: unknown } | null)?.details;
  const message =
    typeof (error as { message?: unknown } | null)?.message === "string"
      ? (error as { message: string }).message
      : "";
  const detailText =
    typeof details === "string" && details.trim() && details !== message ? `（${details}）` : "";
  if (typeof code === "string" && code) return `${fallback}[${code}]${detailText}`;
  return message ? `${message}${detailText}` : fallback;
}

function configWriteErrorCode(error: unknown): string {
  if (!error || typeof error !== "object") return "";
  const outer = (error as { code?: unknown }).code;
  const code = typeof outer === "string" ? outer : "";
  if (code && configWriteErrorMessages[code]) return code;

  const details = (error as { details?: unknown }).details;
  let parsed: unknown = details;
  if (typeof details === "string") {
    try {
      parsed = JSON.parse(details) as unknown;
    } catch {
      parsed = null;
    }
  }
  if (parsed && typeof parsed === "object") {
    const record = parsed as { cause_code?: unknown; targets?: unknown };
    if (typeof record.cause_code === "string" && configWriteErrorMessages[record.cause_code]) {
      return record.cause_code;
    }
    if (Array.isArray(record.targets)) {
      for (const target of record.targets) {
        const targetCode =
          target && typeof target === "object"
            ? (target as { error_code?: unknown }).error_code
            : null;
        if (typeof targetCode === "string" && configWriteErrorMessages[targetCode]) {
          return targetCode;
        }
      }
    }
  }
  return code;
}

function formatConfigWriteError(error: unknown): string {
  const code = configWriteErrorCode(error);
  return configWriteErrorMessages[code] ?? formatApiError(error, "配置写入失败。");
}

/** A client plus the wire format the gateway writes into its config file. */
type UnifiedClient = ConfigWriteClientStatus & {
  interface_format: AgentInterfaceFormat;
};

type WriteGroup = { platform: string; clientKeys: string[] };

/** Group writes by each discovered client's real adapter platform. Interface
 * format is display-only and cannot distinguish clients that share a protocol.
 */
function groupsForClients(clients: UnifiedClient[], keys: string[] | null): WriteGroup[] {
  const byKey = new Map(clients.map((client) => [client.client_key, client]));
  const chosen = keys ?? defaultSelectedClientKeys(clients);
  const groups = new Map<string, string[]>();
  for (const key of chosen) {
    const client = byKey.get(key);
    if (!client) continue;
    const platform = client.platform;
    groups.set(platform, [...(groups.get(platform) ?? []), key]);
  }
  return [...groups].map(([platform, clientKeys]) => ({ platform, clientKeys }));
}

/**
 * Aggregate versus precise, above the client cards because it decides the model
 * list everywhere: what gets written into a client config, what a client that
 * discovers models over `/v1/models` sees, and which ids the Claude slot dialog
 * may offer. Routing (precise) mode is first and is the fresh-install default.
 */
const modelModeOptions: { mode: RoutePoolModelMode; label: string; hint: string }[] = [
  {
    mode: "precise",
    label: "路由模式",
    hint: "每个 API 账号各出「账号/模型」，请求钉在该账号；订阅账号按厂商合并为「openai/ claude/ grok/ 模型」继续轮换。",
  },
  {
    mode: "aggregate",
    label: "聚合模式",
    hint: "同名模型合并成一条，请求在池内轮换。",
  },
];

function ModelModePicker({
  mode,
  disabled,
  onChange,
  onHelp,
}: {
  mode: RoutePoolModelMode;
  disabled: boolean;
  onChange: (mode: RoutePoolModelMode) => void;
  onHelp: () => void;
}) {
  return (
    <div className="flex shrink-0 items-center gap-2.5">
      <span className="hidden text-[11px] font-medium text-stone-400 sm:inline">模型清单</span>
      <div
        aria-label="模型清单模式"
        className="flex rounded-[9px] bg-stone-100 p-[3px]"
        role="radiogroup"
      >
        {modelModeOptions.map((option) => (
          <button
            key={option.mode}
            aria-checked={mode === option.mode}
            className={`whitespace-nowrap rounded-[7px] px-3 py-1.5 text-[12px] font-medium motion-control focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:cursor-not-allowed disabled:opacity-60 ${
              mode === option.mode ? "bg-white font-semibold text-stone-900 shadow-sm" : "text-stone-500 hover:text-stone-900"
            }`}
            disabled={disabled}
            onClick={() => {
              if (mode !== option.mode) onChange(option.mode);
            }}
            role="radio"
            type="button"
          >
            {option.label}
          </button>
        ))}
      </div>
      <button
        aria-label="查看模式区别"
        aria-haspopup="dialog"
        className="grid h-6 w-6 shrink-0 place-items-center rounded-full text-stone-400 motion-control hover:bg-stone-100 hover:text-stone-700 focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        onClick={onHelp}
        title="模式区别"
        type="button"
      >
        <HelpCircle aria-hidden="true" className="h-[18px] w-[18px]" />
      </button>
    </div>
  );
}

function ModelModeHelpDialog({
  mode,
  onClose,
}: {
  mode: RoutePoolModelMode;
  onClose: () => void;
}) {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 z-50 grid place-items-center bg-stone-950/35 p-4 backdrop-blur-[2px]"
      onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}
      role="presentation"
    >
      <section
        aria-labelledby="model-mode-help-title"
        aria-modal="true"
        className="max-h-[min(90vh,760px)] w-full max-w-[600px] overflow-y-auto rounded-2xl bg-white p-5 shadow-2xl sm:p-6"
        role="dialog"
      >
        <header className="flex items-start justify-between gap-4">
          <div>
            <h2 className="text-base font-bold text-stone-900" id="model-mode-help-title">路由模式 / 聚合模式有什么区别？</h2>
            <p className="mt-1 text-[12px] text-stone-400">决定写入客户端时，模型清单以什么形态呈现</p>
          </div>
          <button aria-label="关闭" autoFocus className="grid h-7 w-7 shrink-0 place-items-center rounded-full text-stone-400 hover:bg-stone-100 hover:text-stone-700" onClick={onClose} type="button">
            <X aria-hidden="true" className="h-4 w-4" />
          </button>
        </header>
        <div className="my-4 h-px bg-stone-100" />
        <div className="grid gap-3 sm:grid-cols-2">
          <ModeExplanationCard active={mode === "precise"} mode="precise" />
          <ModeExplanationCard active={mode === "aggregate"} mode="aggregate" />
        </div>
        <p className="mt-4 flex items-start gap-2 rounded-lg bg-amber-50 px-3 py-2.5 text-[11px] leading-5 text-amber-900">
          <span aria-hidden="true" className="mt-1 h-2 w-2 shrink-0 rounded-full bg-amber-500" />
          切换模式后需重新「一键写入」才会生效；已写入的客户端配置不会自动变更。
        </p>
        <footer className="mt-4 flex items-center justify-between gap-3">
          <span className="text-[10px] text-stone-400">可在「手动接入参数」中预览最终写入内容</span>
          <button className="rounded-lg bg-stone-900 px-4 py-2 text-[11px] font-semibold text-white motion-control hover:bg-stone-700" onClick={onClose} type="button">知道了</button>
        </footer>
      </section>
    </div>
  );
}

function TraeManualSetupDialog({
  onClose,
  onOpenManualParams,
}: {
  onClose: () => void;
  onOpenManualParams: () => void;
}) {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 z-50 grid place-items-center bg-stone-950/35 p-4 backdrop-blur-[2px]"
      onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}
      role="presentation"
    >
      <section
        aria-labelledby="trae-manual-setup-title"
        aria-modal="true"
        className="w-full max-w-[440px] rounded-2xl bg-white p-5 shadow-2xl sm:p-6"
        role="dialog"
      >
        <header className="flex items-start justify-between gap-4">
          <div>
            <h2 className="text-base font-bold text-stone-900" id="trae-manual-setup-title">
              Trae IDE 需要手动配置
            </h2>
            <p className="mt-1 text-[12px] text-stone-500">此勾选只打开指引，不会执行自动配置。</p>
          </div>
          <button
            aria-label="关闭"
            autoFocus
            className="grid h-8 w-8 shrink-0 place-items-center rounded-full text-stone-400 hover:bg-stone-100 hover:text-stone-700 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
            onClick={onClose}
            type="button"
          >
            <X aria-hidden="true" className="h-4 w-4" />
          </button>
        </header>
        <p className="mt-4 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-[12px] leading-5 text-amber-950">
          AI Switch 目前无法自动配置 Trae 的自定义模型。请在 Trae IDE 的「设置 → 模型 → 添加模型 → 自定义模型」中手动填写兼容 API 地址、Key 和模型；此勾选不会写入配置或标记为已配置。
        </p>
        <footer className="mt-5 flex flex-wrap justify-end gap-2">
          <button
            className="rounded-lg border border-stone-200 bg-white px-3.5 py-2 text-[12px] font-semibold text-stone-700 hover:bg-stone-50 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
            onClick={onClose}
            type="button"
          >
            关闭
          </button>
          <button
            className="rounded-lg bg-stone-900 px-3.5 py-2 text-[12px] font-semibold text-white hover:bg-stone-700 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
            onClick={onOpenManualParams}
            type="button"
          >
            查看 Trae 手动配置参数
          </button>
        </footer>
      </section>
    </div>
  );
}

function ModeExplanationCard({ active, mode }: { active: boolean; mode: RoutePoolModelMode }) {
  const routing = mode === "precise";
  return (
    <article className={`flex min-w-0 flex-col gap-2.5 rounded-xl border p-3.5 ${routing ? "border-emerald-200 bg-emerald-50/40" : "border-stone-200 bg-stone-50/70"}`}>
      <h3 className="flex items-center gap-2 text-[13px] font-semibold text-stone-800">
        <span className={`h-2 w-2 rounded-full ${routing ? "bg-emerald-600" : "bg-blue-500"}`} />
        {routing ? "路由模式" : "聚合模式"}
        {active ? <span className="rounded bg-emerald-100 px-1.5 py-0.5 text-[10px] font-medium text-emerald-800">当前</span> : null}
      </h3>
      {routing ? <RoutingDiagram /> : <AggregateDiagram />}
      <p className="text-[10px] text-stone-400">{routing ? "一个入口 → 按模型分成多条路由" : "多个模型 → 合并为一个统一入口"}</p>
      <p className="text-[11px] leading-[18px] text-stone-700">{routing ? "模型清单逐条列出，每个模型保留各自的供应商与路由目标。" : "多个模型合并为单一入口，客户端只看到一个模型名与一个地址。"}</p>
      <p className="text-[11px] leading-[18px] text-stone-500">{routing ? "适合按模型分别指定供应商、账号或降级策略。" : "适合客户端不支持多模型配置、只想填一个固定地址。"}</p>
    </article>
  );
}

function RoutingDiagram() {
  return (
    <svg aria-label="一个入口按模型分成多条路由" className="h-auto w-full" role="img" viewBox="0 0 248 96">
      <rect x="2" y="35" width="52" height="26" rx="7" fill="#1F2126" /><circle cx="16" cy="48" r="4" fill="#FFFFFF" /><rect x="26" y="44" width="20" height="3" rx="1.5" fill="#8A9099" /><rect x="26" y="51" width="13" height="3" rx="1.5" fill="#5B616B" />
      <path d="M54 48 H82 M82 48 H104 V20 H132 M82 48 H132 M82 48 H104 V76 H132" fill="none" stroke="#1F8A70" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.5" />
      <DiagramModel x={132} y={8} color="#1F8A70" />
      <DiagramModel x={132} y={36} color="#4A7BD0" />
      <DiagramModel x={132} y={64} color="#D08A3E" />
    </svg>
  );
}

function AggregateDiagram() {
  return (
    <svg aria-label="多个模型合并为一个统一入口" className="h-auto w-full" role="img" viewBox="0 0 248 96">
      <DiagramModel x={2} y={8} color="#1F8A70" />
      <DiagramModel x={2} y={36} color="#4A7BD0" />
      <DiagramModel x={2} y={64} color="#D08A3E" />
      <path d="M114 20 H140 V48 H160 M114 48 H160 M114 76 H140 V48 H160 M160 48 H184" fill="none" stroke="#4A7BD0" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.5" />
      <rect x="184" y="35" width="62" height="26" rx="7" fill="#1F2126" /><circle cx="198" cy="48" r="4" fill="#FFFFFF" /><rect x="208" y="44" width="26" height="3" rx="1.5" fill="#8A9099" /><rect x="208" y="51" width="18" height="3" rx="1.5" fill="#5B616B" />
    </svg>
  );
}

function DiagramModel({ x, y, color }: { x: number; y: number; color: string }) {
  return (
    <g>
      <rect x={x} y={y} width="112" height="24" rx="6" fill="#F2F8F5" stroke="#CDE8DE" />
      <circle cx={x + 14} cy={y + 12} r="4" fill={color} />
      <rect x={x + 24} y={y + 9} width="54" height="3" rx="1.5" fill="#B9D9CD" />
      <rect x={x + 24} y={y + 15} width="38" height="3" rx="1.5" fill="#D6EAE2" />
    </g>
  );
}

export type ClientSetupFocus = {
  /** Legacy deep-link field: the page no longer has platform tabs. */
  platform?: string | null;
  clientKey?: string | null;
};

type ClientSetupScreenProps = {
  focus?: ClientSetupFocus | null;
  onFocusConsumed?: () => void;
  /** Claude Code 槽位弹窗的「去调整映射」：跳到账号页并按来源筛选。 */
  onOpenAccounts?: (provider: string) => void;
};

export function ClientSetupScreen({
  focus = null,
  onFocusConsumed,
  onOpenAccounts,
}: ClientSetupScreenProps) {
  const queryClient = useQueryClient();
  const desktop = isDesktop();
  // `null` until the user picks, so the page defaults to the first-party CLIs.
  const [selection, setSelection] = useState<string[] | null>(null);
  const [focusClientKey, setFocusClientKey] = useState<string | null>(focus?.clientKey ?? null);
  const [deepSeekHarnessPathOverride, setDeepSeekHarnessPathOverride] = useState<string | null>(null);
  const [slotDialogOpen, setSlotDialogOpen] = useState(false);
  const [modelModeHelpOpen, setModelModeHelpOpen] = useState(false);
  const [traeManualDialogOpen, setTraeManualDialogOpen] = useState(false);
  const manualParamsRef = useRef<HTMLDetailsElement>(null);
  // The design shows Codex CLI expanded: it owns the one per-client setting.
  const [expandedClients, setExpandedClients] = useState<string[]>(["codex"]);
  const [slotSettingsError, setSlotSettingsError] = useState<string | null>(null);
  const [writeError, setWriteError] = useState<string | null>(null);
  const [outcomes, setOutcomes] = useState<ConfigWriteOutcome[]>([]);
  const [codexDefaultModel, setCodexDefaultModel] = useState<string | null>(null);
  const [cursorModel, setCursorModel] = useState("");
  const [traeModel, setTraeModel] = useState("");

  // 深链：外部入口指定客户端时，只应用一次，之后由用户自由切换。
  useEffect(() => {
    if (!focus) return;
    setFocusClientKey(focus.clientKey ?? null);
    onFocusConsumed?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- focus 对象由 App 每次 new，依赖它即可。
  }, [focus]);

  const capabilitiesQuery = usePlatformCapabilities();
  const configWriteRule = findPlatformCapability(
    capabilitiesQuery.data,
    DEFAULT_AGENT_PLATFORM,
  )?.operations.config_write;
  const configWriteEnabled =
    capabilitiesQuery.isSuccess && Boolean(configWriteRule) && operationEnabled(configWriteRule);
  const configWriteReason = capabilityReason(configWriteRule);
  const capabilityDisabledReason = configWriteEnabled ? null : configWriteReason;

  const settingsQuery = useQuery({ queryKey: ["settings"], queryFn: getSettings });
  /** Discover every supported adapter platform, then merge into one client list. */
  const clientsQuery = useQuery<UnifiedClient[]>({
    queryKey: ["config-write-clients-unified"],
    queryFn: async () => {
      const platformClients = await Promise.all(
        clientSetupPlatforms.map((platform) => listConfigWriteClients(platform)),
      );
      const codex = platformClients[clientSetupPlatforms.indexOf("codex")] ?? [];
      const claude = platformClients[clientSetupPlatforms.indexOf("claude")] ?? [];
      const claudeCode =
        claude.find((client) => client.client_key === CLAUDE_CODE_CLIENT_KEY) ??
        claude.find((client) => client.client_key === "claude") ??
        claude.find((client) => client.native);
      const merged = [...codex];
      if (claudeCode && !merged.some((client) => client.client_key === claudeCode.client_key)) {
        merged.push(claudeCode);
      }
      for (const platform of clientSetupPlatforms.filter((value) => value !== "codex" && value !== "claude")) {
        const clientsForPlatform = platformClients[clientSetupPlatforms.indexOf(platform)] ?? [];
        for (const client of clientsForPlatform) {
          if (!merged.some((existing) => existing.client_key === client.client_key)) {
            merged.push(client);
          }
        }
      }
      return merged.map((client) => ({
        ...client,
        interface_format: interfaceFormatForClient(client.client_key, client.platform),
      }));
    },
  });
  const routeProxyQuery = useQuery({
    queryKey: ["route-proxy-status"],
    queryFn: getRouteProxyStatus,
    refetchInterval: 10_000,
  });
  const routeServiceReady =
    Boolean(routeProxyQuery.data?.route_access_enabled) && Boolean(routeProxyQuery.data?.running);
  // 主接入 Key（Codex / Chat 协议）。Gemini 与 Messages 客户端的 Key 由各自写入流程处理。
  const routeProxyKeyQuery = useQuery({
    queryKey: ["route-proxy-key", DEFAULT_AGENT_PLATFORM],
    queryFn: () => getRouteProxyKey(DEFAULT_AGENT_PLATFORM),
    enabled: routeServiceReady,
  });
  const directModesQuery = useQuery({
    queryKey: ["client-direct-modes"],
    queryFn: getClientDirectModes,
    enabled: desktop,
    staleTime: 10_000,
    refetchOnWindowFocus: true,
  });
  const routePoolQuery = useQuery({
    queryKey: ["route-pool", DEFAULT_AGENT_PLATFORM, "active"],
    queryFn: () => getRoutePool(DEFAULT_AGENT_PLATFORM),
    placeholderData: keepPreviousData,
  });
  // 生图没有自己的平台：能否出图只能从账号映射里读出来。
  const allCredentialsQuery = useQuery<RouteCredential[]>({
    queryKey: ["route-credentials-all", DEFAULT_AGENT_PLATFORM],
    queryFn: () => listRouteCredentials(DEFAULT_AGENT_PLATFORM),
    staleTime: 0,
    refetchOnMount: "always",
  });
  const poolImageModels = useMemo(
    () => poolImageModelsOf(allCredentialsQuery.data ?? []),
    [allCredentialsQuery.data],
  );
  const cursorModelsQuery = useQuery({
    queryKey: ["route-proxy-models", DEFAULT_AGENT_PLATFORM],
    queryFn: () => listRouteProxyModels(DEFAULT_AGENT_PLATFORM),
  });
  const cursorModels = cursorModelsQuery.data?.map((model) => model.id) ?? [];
  const claudeSlotPlanQuery = useQuery({
    queryKey: ["claude-slot-plan", routePoolQuery.data?.model_mode ?? "precise"],
    queryFn: getClaudeSlotPlan,
    enabled: slotDialogOpen,
  });

  const clients = clientsQuery.data ?? [];
  // Login diagnostics belong beside the write option. A failed probe must not
  // block configuration writes; the backend still validates the actual login.
  const codexLoginQuery = useQuery({
    queryKey: ["codex-login-state"],
    queryFn: getCodexLoginState,
    enabled: desktop && clients.some((client) => client.client_key === "codex"),
    retry: false,
  });
  const loginState = codexLoginQuery.data;
  const codexLoginWarnings: Record<string, string> = {
    missing: "未找到 Codex 登录态。请先执行 codex login 登录，否则开启该开关后写入配置会被拒绝。",
    not_chatgpt: "当前 Codex 只有 API Key 登录，没有可保留的 ChatGPT 登录态。请先执行 codex login，或关闭该开关。",
    unreadable: "Codex 登录文件无法读取。开启该开关后写入配置会被拒绝，请先检查该文件。",
  };
  const codexLoginWarning = loginState && !loginState.usable
    ? codexLoginWarnings[loginState.state]
    : null;
  const clientByTargetKey = useMemo(() => {
    const map = new Map<string, ConfigWriteClientStatus>();
    for (const client of clients) map.set(client.target_key, client);
    return map;
  }, [clients]);

  const storedClientSelection = useMemo<string[] | null>(() => {
    const raw = settingsQuery.data?.config_write_clients_json;
    if (!raw) return null;
    try {
      const parsed = JSON.parse(raw) as Record<string, string[]>;
      const keys = clientSetupPlatforms.flatMap((platform) =>
        Array.isArray(parsed[platform]) ? parsed[platform] : [],
      );
      return keys.length ? [...new Set(keys)] : null;
    } catch {
      return null;
    }
  }, [settingsQuery.data?.config_write_clients_json]);

  const initialSelection = focusClientKey ? [focusClientKey] : storedClientSelection;
  const selected = selection ?? initialSelection ?? defaultSelectedClientKeys(clients);

  const directClientKeys = useMemo(
    () => (directModesQuery.data ?? []).map((item) => item.client_key),
    [directModesQuery.data],
  );

  const httpEndpoint =
    routeProxyEndpointForPlatform(routeProxyQuery.data?.base_url ?? "", DEFAULT_AGENT_PLATFORM) ||
    null;
  const httpsEndpoint =
    routeProxyEndpointForPlatform(routeProxyQuery.data?.https_base_url ?? "", DEFAULT_AGENT_PLATFORM) ||
    null;
  const imageEndpoint = poolImageModels.length
    ? imageGenerationEndpoint(routeProxyQuery.data?.base_url ?? "", DEFAULT_AGENT_PLATFORM)
    : "";
  const directSelectedClients = clients.filter(
    (client) => selected.includes(client.client_key) && directClientKeys.includes(client.client_key),
  );
  const deepSeekHarnessSelected = selected.some((clientKey) =>
    clientKey.startsWith("deepseek_harness"),
  );
  const deepSeekHarnessPath =
    deepSeekHarnessPathOverride ?? settingsQuery.data?.deepseek_harness_config_path ?? "";

  const toggle = (clientKey: string) => {
    setSelection((current) => {
      const base = current ?? initialSelection ?? defaultSelectedClientKeys(clients);
      return base.includes(clientKey)
        ? base.filter((key) => key !== clientKey)
        : [...base, clientKey];
    });
  };

  const toggleClientDetails = (clientKey: string) => {
    setExpandedClients((current) =>
      current.includes(clientKey)
        ? current.filter((key) => key !== clientKey)
        : [...current, clientKey],
    );
  };

  const setModelModeMutation = useMutation({
    mutationFn: (mode: RoutePoolModelMode) =>
      setRoutePoolModelMode({ platform: DEFAULT_AGENT_PLATFORM, mode }),
    onSuccess: (state) => {
      queryClient.setQueryData(["route-pool", DEFAULT_AGENT_PLATFORM, "active"], state);
      void queryClient.invalidateQueries({ queryKey: ["route-config-stale"] });
      void queryClient.invalidateQueries({ queryKey: ["claude-slot-plan"] });
    },
    onError: (error) => setWriteError(formatApiError(error, "切换模型清单模式失败。")),
  });

  const saveSlotSettingsMutation = useMutation({
    mutationFn: async (payload: {
      overridesJson: string;
      clientConfigJson: string | null;
      accountSlotMappings?: Array<{ accountId: string; mappingsJson: string }> | null;
    }) => {
      const settings = settingsQuery.data;
      if (!settings) throw new Error("设置尚未加载完成。");
      // Save each touched account's role mappings first (single source of truth),
      // then the slot overrides/client config. All must succeed together.
      for (const mapping of payload.accountSlotMappings ?? []) {
        await updateClaudeAccountSlotMappings(mapping.accountId, mapping.mappingsJson);
      }
      return saveSettings({
        ...settings,
        claude_slot_overrides_json: payload.overridesJson,
        claude_client_config_json: payload.clientConfigJson,
      });
    },
    onSuccess: (settings) => {
      queryClient.setQueryData(["settings"], settings);
      setSlotSettingsError(null);
      setSlotDialogOpen(false);
      void queryClient.invalidateQueries({ queryKey: ["route-config-stale"] });
      void queryClient.invalidateQueries({ queryKey: ["claude-slot-plan"] });
      void queryClient.invalidateQueries({ queryKey: ["route-credentials"] });
    },
    onError: (error) => setSlotSettingsError(formatApiError(error, "保存槽位设置失败。")),
  });

  // Keep the existing persisted preference, with a single entry on the Codex
  // card. Missing settings keep the opt-in off until loading finishes.
  const codexKeepLoginState = settingsQuery.data?.codex_keep_login_state ?? false;
  const saveCodexLoginMutation = useMutation({
    mutationFn: async (enabled: boolean) => {
      const settings = settingsQuery.data;
      if (!settings) throw new Error("设置尚未加载完成。");
      return saveSettings({ ...settings, codex_keep_login_state: enabled });
    },
    onSuccess: (settings) => {
      queryClient.setQueryData(["settings"], settings);
      void queryClient.invalidateQueries({ queryKey: ["route-config-stale"] });
    },
    onError: (error) => setWriteError(formatApiError(error, "保存 Codex 登录态设置失败。")),
  });

  const writeConfigsMutation = useMutation({
    mutationFn: async ({
      clientKeys,
      deepSeekHarnessConfigPath,
    }: {
      clientKeys: string[];
      deepSeekHarnessConfigPath: string | null;
    }) => {
      if (!configWriteEnabled) throw new Error(configWriteReason);
      let settings = settingsQuery.data;
      if (
        deepSeekHarnessConfigPath !== (settings?.deepseek_harness_config_path ?? null) &&
        (settings || deepSeekHarnessConfigPath !== null)
      ) {
        if (!settings) throw new Error("设置尚未加载，无法保存 DSH 配置路径。");
        const pathUpdated = await saveSettings({
          ...settings,
          deepseek_harness_config_path: deepSeekHarnessConfigPath,
        });
        queryClient.setQueryData(["settings"], pathUpdated);
        settings = pathUpdated;
      }

      const groups = groupsForClients(clients, clientKeys);
      const writeOutcomes: ConfigWriteOutcome[] = [];
      for (const group of groups) {
        const results = group.clientKeys.includes("codex") && codexDefaultModel !== null
          ? await writeRouteProxyConfigs(
              routeProxyQuery.data?.base_url ?? null,
              group.platform,
              group.clientKeys,
              codexDefaultModel,
            )
          : await writeRouteProxyConfigs(
              routeProxyQuery.data?.base_url ?? null,
              group.platform,
              group.clientKeys,
            );
        writeOutcomes.push(...results);
      }

      if (settings) {
        let existing: Record<string, string[]> = {};
        try {
          existing = settings.config_write_clients_json
            ? (JSON.parse(settings.config_write_clients_json) as Record<string, string[]>)
            : {};
        } catch {
          existing = {};
        }
        const byPlatform = new Map(groups.map((group) => [group.platform, group.clientKeys]));
        const updated = await saveSettings({
          ...settings,
          config_write_clients_json: JSON.stringify({
            ...existing,
            ...Object.fromEntries(
              clientSetupPlatforms.map((platform) => [platform, byPlatform.get(platform) ?? []]),
            ),
          }),
        });
        queryClient.setQueryData(["settings"], updated);
      }
      return writeOutcomes;
    },
    onMutate: () => setWriteError(null),
    onSuccess: (writeOutcomes) => {
      setOutcomes(writeOutcomes);
      setFocusClientKey(null);
      const failed = writeOutcomes.filter((outcome) => outcome.status !== "succeeded");
      if (failed.length > 0) {
        const names = failed.map((outcome) => {
          const label =
            clientByTargetKey.get(outcome.target_key)?.display_name ?? outcome.target_key;
          return outcome.error_code ? `${label}（${outcome.error_code}）` : label;
        });
        setWriteError(`以下客户端没有写入成功：${names.join("、")}`);
      }
      void queryClient.invalidateQueries({ queryKey: ["client-direct-modes"] });
      void queryClient.invalidateQueries({ queryKey: ["route-config-stale"] });
      void queryClient.invalidateQueries({ queryKey: ["config-write-clients-unified"] });
    },
    onError: (error) => {
      setWriteError(formatConfigWriteError(error));
      void queryClient.invalidateQueries({ queryKey: ["client-direct-modes"] });
    },
  });

  const refreshClientState = () => {
    void queryClient.invalidateQueries({ queryKey: ["route-config-stale"] });
    void queryClient.invalidateQueries({ queryKey: ["config-write-clients-unified"] });
  };

  const rollbackMutation = useMutation({
    mutationFn: rollbackConfigSnapshot,
    onMutate: () => setWriteError(null),
    onSuccess: (outcome) => {
      setOutcomes((current) => [...current, outcome]);
      refreshClientState();
    },
    onError: (error) => setWriteError(formatApiError(error, "回滚配置失败。")),
  });

  const restoreNativeMutation = useMutation({
    mutationFn: restoreNativeConfig,
    onMutate: () => setWriteError(null),
    onSuccess: (outcome) => {
      setOutcomes((current) => [...current, outcome]);
      refreshClientState();
    },
    onError: (error) => setWriteError(formatApiError(error, "还原原生配置失败。")),
  });

  const configWriteStaleQuery = useQuery({
    queryKey: [
      "route-config-stale",
      routeProxyQuery.data?.base_url ?? null,
      allCredentialsQuery.dataUpdatedAt,
      settingsQuery.data?.claude_client_config_json ?? null,
      settingsQuery.data?.claude_slot_overrides_json ?? null,
      storedClientSelection,
      codexDefaultModel,
      routePoolQuery.data?.model_mode ?? null,
    ],
    queryFn: async () => {
      const groups = groupsForClients(clients, storedClientSelection);
      const results = await Promise.all(
        groups.map((group) =>
          group.clientKeys.includes("codex") && codexDefaultModel !== null
            ? routeConfigWriteIsStale(
                routeProxyQuery.data?.base_url ?? null,
                group.platform,
                group.clientKeys,
                codexDefaultModel,
              )
            : routeConfigWriteIsStale(
                routeProxyQuery.data?.base_url ?? null,
                group.platform,
                group.clientKeys,
              ),
        ),
      );
      return results.some(Boolean);
    },
    enabled: routeServiceReady && configWriteEnabled,
    staleTime: 0,
  });
  const configWriteStale = configWriteStaleQuery.data === true;

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!configWriteEnabled || writeConfigsMutation.isPending || saveCodexLoginMutation.isPending || selected.length === 0) return;
    const customDeepSeekHarnessPath = deepSeekHarnessPath.trim();
    writeConfigsMutation.mutate({
      clientKeys: clients
        .map((client) => client.client_key)
        .filter((clientKey) => selected.includes(clientKey)),
      deepSeekHarnessConfigPath: customDeepSeekHarnessPath ? customDeepSeekHarnessPath : null,
    });
  };

  const writing = writeConfigsMutation.isPending;

  const openTraeManualParams = () => {
    setTraeManualDialogOpen(false);
    const details = manualParamsRef.current;
    if (!details) return;
    details.open = true;
    details.scrollIntoView?.({ behavior: "smooth", block: "nearest" });
  };

  const renderTraeManualCard = (): ReactNode => (
    <li className="border-t border-stone-100 bg-stone-50/50" data-testid="client-card-trae">
      <div className="flex items-center gap-3 px-4 py-3">
        <input
          aria-label="Trae IDE（手动配置）"
          checked={false}
          className="h-4 w-4 shrink-0 accent-stone-900"
          onChange={() => setTraeManualDialogOpen(true)}
          type="checkbox"
        />
        <ClientIcon className="h-9 w-9 shrink-0" clientKey="trae" />
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate text-[13px] font-semibold text-stone-800">Trae IDE</span>
            <span className="shrink-0 rounded-md bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800">手动配置</span>
          </div>
          <p className="mt-0.5 text-[11px] text-stone-400">需要在 Trae 中添加自定义模型；不会进入一键写入。</p>
        </div>
      </div>
    </li>
  );

  const renderClientCard = (client: UnifiedClient): ReactNode => {
    const checked = selected.includes(client.client_key);
    const direct = directClientKeys.includes(client.client_key);
    const expanded = expandedClients.includes(client.client_key);
    const isClaudeCode =
      client.interface_format === "messages" &&
      (client.client_key === CLAUDE_CODE_CLIENT_KEY || client.client_key === "claude");
    const statusLabel = fileStatusLabels[client.file_status] ?? client.file_status;
    const statusTone = fileStatusTones[client.file_status] ?? "bg-stone-100 text-stone-600";
    const formatLabel = interfaceFormatLabels[client.interface_format];
    const formatHint = interfaceFormatHints[client.interface_format];
    return (
      <li
        className={`border-b border-stone-100 last:border-b-0 motion-control ${
          checked ? "bg-white" : "bg-white hover:bg-stone-50/50"
        }`}
        data-testid={`client-card-${client.client_key}`}
        key={client.client_key}
      >
        <div className="flex items-center gap-3 px-4 py-3">
          <input
            aria-label={`写入 ${client.display_name}`}
            checked={checked}
            className="h-4 w-4 shrink-0 accent-stone-900"
            disabled={Boolean(capabilityDisabledReason) || writing}
            onChange={() => toggle(client.client_key)}
            type="checkbox"
          />
          <ClientIcon className="h-9 w-9 shrink-0" clientKey={client.client_key} />
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="truncate text-[13px] font-semibold text-stone-900">
                {client.display_name}
              </span>
              {client.client_key === "codex" ? (
                <span
                  aria-label="Codex CLI、ChatGPT 桌面版、VS Code 扩展、Codeg 等都会读取这个官方路径的配置，通常只需配置这一个。"
                  className="inline-flex shrink-0"
                  title="Codex CLI、ChatGPT 桌面版、VS Code 扩展、Codeg 等都会读取这个官方路径的配置，通常只需配置这一个。"
                >
                  <HelpCircle aria-hidden="true" className="h-3.5 w-3.5 text-stone-400" />
                </span>
              ) : null}
              {client.native ? (
                <span className="shrink-0 rounded bg-stone-100 px-1.5 py-0.5 text-[10px] font-medium text-stone-500">
                  内置
                </span>
              ) : null}
            </div>
            <div className="mt-1 min-w-0">
              <span
                className="block truncate font-mono text-[11px] text-stone-400"
                title={client.config_path ?? undefined}
              >
                {client.config_path || "未找到配置文件"}
              </span>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <span
              aria-label={`接口格式 ${formatLabel}`}
              className="hidden text-[11px] text-stone-400 sm:inline"
              title={formatHint}
            >
              {formatLabel}
            </span>
            <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${statusTone}`}>
              {statusLabel}
            </span>
            {direct ? (
              <span className="rounded-full bg-violet-50 px-2 py-0.5 text-[10px] font-semibold text-violet-800">
                直连中
              </span>
            ) : null}
            {isClaudeCode ? (
              <button
                aria-label="设置 Claude Code 槽位映射"
                className="rounded-md border border-stone-200 bg-white px-2.5 py-1.5 text-[12px] font-semibold text-stone-700 motion-control hover:bg-stone-100 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
                onClick={() => {
                  setSlotSettingsError(null);
                  setSlotDialogOpen(true);
                }}
                type="button"
              >
                设置
              </button>
            ) : null}
            <button
              aria-expanded={expanded}
              aria-label={`${expanded ? "收起" : "展开"} ${client.display_name} 详情`}
              className="grid h-7 w-7 shrink-0 place-items-center rounded-lg text-stone-400 motion-control hover:bg-stone-100 hover:text-stone-700 focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
              onClick={() => toggleClientDetails(client.client_key)}
              type="button"
            >
              {expanded ? (
                <ChevronDown aria-hidden="true" className="h-4 w-4" />
              ) : (
                <ChevronRight aria-hidden="true" className="h-4 w-4" />
              )}
            </button>
          </div>
        </div>
        {expanded ? (
          <div className="relative border-t border-stone-100 bg-stone-50/80">
            <span aria-hidden="true" className="absolute inset-y-0 left-0 w-[3px] bg-emerald-600" />
            <div className="py-3 pl-5 pr-4">
              <p className="text-[11px] leading-5 text-stone-500">
                <span className="font-semibold text-stone-700">接口格式：</span>
                {formatLabel} · {formatHint}
              </p>
              {client.error_code ? (
                <p className="mt-1 font-mono text-[11px] text-red-700">{client.error_code}</p>
              ) : null}
              {client.client_key === "codex" ? (
                <>
                  <div className="mt-2.5 grid gap-1.5 border-t border-stone-200 pt-2.5">
                    <label
                      className="text-[12px] font-semibold text-stone-700"
                      htmlFor="codex-default-model-picker"
                    >
                      Codex 默认模型
                    </label>
                    <select
                      aria-label="Codex 默认模型"
                      className="h-8 w-full max-w-sm rounded-md border border-stone-200 bg-white px-2.5 font-mono text-[11px] font-normal text-stone-800 outline-none focus:border-blue-400 focus-visible:ring-2 focus-visible:ring-blue-500 disabled:cursor-not-allowed disabled:opacity-60"
                      disabled={Boolean(capabilityDisabledReason) || writing}
                      id="codex-default-model-picker"
                      onChange={(event) => setCodexDefaultModel(event.target.value || null)}
                      value={codexDefaultModel ?? ""}
                    >
                      <option value="">不覆盖（沿用当前配置）</option>
                      {cursorModelsQuery.isPending ? (
                        <option disabled value="__loading">正在加载可用模型…</option>
                      ) : null}
                      {cursorModels.map((model) => (
                        <option key={model} value={model}>{model}</option>
                      ))}
                      {codexDefaultModel !== null && !cursorModels.includes(codexDefaultModel) ? (
                        <option disabled value={codexDefaultModel}>
                          {codexDefaultModel}（已不可用，请重新选择）
                        </option>
                      ) : null}
                    </select>
                    <p className="text-[11px] leading-5 text-stone-500">
                      仅在点击“写入配置”时应用；选择“不覆盖”会沿用现有 Codex 配置逻辑。
                    </p>
                  </div>
                  <div className="mt-2.5 border-t border-stone-200 pt-2.5">
                    <label
                      className="inline-flex cursor-pointer items-center gap-2 text-[12px] font-semibold text-stone-700"
                      title="写入配置时让 Codex 继续使用自己的 ChatGPT 登录，保留联网搜索等仅登录可用的功能；需要 Codex 已登录。"
                    >
                      <input
                        aria-label="保持 Codex 登录态"
                        checked={codexKeepLoginState}
                        className="h-3.5 w-3.5 shrink-0 accent-stone-900"
                        disabled={!settingsQuery.data || writing || saveCodexLoginMutation.isPending}
                        onChange={(event) => saveCodexLoginMutation.mutate(event.target.checked)}
                        type="checkbox"
                      />
                      保持 Codex 登录态
                      <span className="font-normal text-stone-400">（保留联网搜索，默认关闭）</span>
                    </label>
                    {codexLoginWarning ? (
                      <p
                        className="mt-2 rounded-lg border border-amber-200 bg-amber-50/70 px-2.5 py-1.5 text-[11px] leading-4 text-amber-900"
                        role="status"
                      >
                        {codexLoginWarning}
                      </p>
                    ) : null}
                  </div>
                </>
              ) : null}
              {clientConfigWriteHint(client.client_key) ? (
                <p className="mt-2 text-[11px] leading-5 text-stone-500">
                  {clientConfigWriteHint(client.client_key)}
                </p>
              ) : null}
              {isClaudeCode ? (
                <p className="mt-2 text-[11px] leading-5 text-stone-500">
                  使用 Anthropic Messages 协议；模型槽位映射可单独设置。
                </p>
              ) : null}
              {direct ? (
                <p className="mt-2 text-[11px] leading-5 text-violet-700">
                  当前为直连模式，写入后将切回算力池。
                </p>
              ) : null}
            </div>
          </div>
        ) : null}
      </li>
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden">
      <form className="flex min-h-0 flex-1 flex-col" onSubmit={submit}>
        <div
          className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
          data-testid="client-setup-scroll-region"
        >
          <div className="mx-auto w-full max-w-5xl px-5 py-5 sm:px-6">
            {configWriteStale ? (
              <p
                className="mb-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-[12px] font-semibold text-amber-900"
                role="status"
              >
                <span aria-hidden="true" className="mr-2 inline-block h-2 w-2 rounded-full bg-amber-500" />
                配置已变更，需重新写入才会生效。
              </p>
            ) : null}

            <header className="flex flex-wrap items-center justify-between gap-4 border-b border-stone-200 bg-white px-4 py-4 sm:gap-6 sm:px-5">
              <div className="min-w-0 flex-1">
                <h1 className="text-lg font-bold tracking-tight text-stone-900">接入目标</h1>
                <p className="mt-1 text-[12px] text-stone-400">接口格式仅供参考；配置写入按客户端平台选择适配器与密钥</p>
              </div>
              <ModelModePicker
                disabled={writing || setModelModeMutation.isPending}
                mode={routePoolQuery.data?.model_mode ?? "precise"}
                onChange={(mode) => setModelModeMutation.mutate(mode)}
                onHelp={() => setModelModeHelpOpen(true)}
              />
            </header>

            {writeError ? (
              <div
                className="mt-3 flex items-start justify-between gap-3 rounded-xl border border-red-200 bg-red-50 px-3 py-2 text-[12px] font-semibold text-red-700"
                role="alert"
              >
                <p>{writeError}</p>
                <button
                  aria-label="关闭配置写入错误"
                  className="text-red-400 motion-control hover:text-red-700"
                  onClick={() => setWriteError(null)}
                  type="button"
                >
                  ✕
                </button>
              </div>
            ) : null}

            {outcomes.length > 0 ? (
              <details className="mt-3 rounded-xl border border-stone-200 bg-stone-50 px-3 py-2">
                <summary className="flex cursor-pointer items-center justify-between gap-3 text-[12px] font-semibold text-stone-700">
                  <span>配置写入结果</span>
                  <button
                    aria-label="关闭配置写入结果"
                    className="text-stone-400 motion-control hover:text-stone-700"
                    onClick={(event) => {
                      event.preventDefault();
                      event.stopPropagation();
                      setOutcomes([]);
                    }}
                    type="button"
                  >
                    ✕
                  </button>
                </summary>
                <div className="mt-2 space-y-1 text-[12px] text-stone-600">
                  {outcomes.map((outcome) => (
                    <div
                      className="rounded-lg border border-stone-200 bg-white px-2.5 py-2"
                      key={`${outcome.operation_id}:${outcome.target_key}:${outcome.snapshot_id ?? "none"}`}
                    >
                      <p>
                        {clientByTargetKey.get(outcome.target_key)?.display_name ?? outcome.target_key} ·{" "}
                        {outcome.platform}: {outcome.path || "未解析路径"} ({outcome.status})
                      </p>
                      <p className="mt-1 font-mono text-[11px] text-stone-500">
                        operation {outcome.operation_id} · snapshot {outcome.snapshot_id ?? "none"}
                      </p>
                      {outcome.error_code ? (
                        <p className="mt-1 font-mono text-[11px] text-red-600">{outcome.error_code}</p>
                      ) : null}
                      {outcome.status === "succeeded" && outcome.snapshot_id ? (
                        <button
                          aria-label={`回滚此次写入 ${outcome.target_key}`}
                          className="mt-2 rounded-lg border border-stone-300 bg-white px-2 py-1 text-[11px] font-semibold text-stone-700 motion-control hover:bg-stone-50 disabled:opacity-40"
                          disabled={rollbackMutation.isPending}
                          onClick={() => rollbackMutation.mutate(outcome.snapshot_id as string)}
                          type="button"
                        >
                          回滚此次写入
                        </button>
                      ) : null}
                    </div>
                  ))}
                  <div className="flex flex-wrap items-center gap-2 border-t border-stone-200 pt-2">
                    <span className="text-[11px] font-semibold text-stone-500">还原原生配置：</span>
                    {selected.map((clientKey) => {
                      const targetKey = clientByTargetKey.get(clientKey)?.target_key;
                      if (!targetKey) return null;
                      return (
                        <button
                          aria-label={`还原 ${clientKey} 的原生配置`}
                          className="rounded-lg border border-stone-300 bg-white px-2 py-1 text-[11px] font-semibold text-stone-700 motion-control hover:bg-stone-50 disabled:opacity-40"
                          disabled={restoreNativeMutation.isPending}
                          key={clientKey}
                          onClick={() => restoreNativeMutation.mutate(targetKey)}
                          type="button"
                        >
                          {clientByTargetKey.get(clientKey)?.display_name ?? clientKey}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </details>
            ) : null}

            <section className="mt-4 overflow-hidden rounded-xl border border-stone-200 bg-white">
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-stone-100 bg-white px-4 py-3">
                <div className="min-w-0">
                  <h2 className="text-[14px] font-semibold text-stone-900">智能体</h2>
                  <p className="mt-0.5 text-[11px] text-stone-400">选择需要接入算力池的客户端</p>
                </div>
                <div className="flex shrink-0 items-center gap-2 text-[11px] text-stone-500">
                  <span className={`h-1.5 w-1.5 rounded-full ${routeServiceReady ? "bg-emerald-500" : "bg-stone-400"}`} />
                  <span>{routeServiceReady ? "网关就绪" : "网关未启动"}</span>
                  <span aria-hidden="true" className="mx-1 h-3.5 w-px bg-stone-200" />
                  <span>{clients.length} 个自动写入</span>
                  <span className="rounded bg-amber-50 px-1.5 py-0.5 font-medium text-amber-700">Trae 手动配置</span>
                </div>
              </div>

              {capabilityDisabledReason ? (
                <p className="mx-4 mt-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-[11px] leading-5 text-amber-950" role="alert">
                  {capabilityDisabledReason}
                </p>
              ) : null}

              {clientsQuery.isLoading ? (
                <p className="px-4 py-4 text-[12px] text-stone-500">读取客户端列表中...</p>
              ) : (
                <>
                  {clients.length === 0 ? (
                    <p className="m-4 rounded-lg bg-stone-50 px-3.5 py-3 text-xs leading-5 text-stone-600">暂无可自动写入的客户端。</p>
                  ) : null}
                  <ul className="list-none divide-y divide-stone-100 overflow-hidden bg-white">
                    {clients.map(renderClientCard)}
                    {renderTraeManualCard()}
                  </ul>
                </>
              )}

              {directSelectedClients.length > 0 ? (
                <p className="mx-4 mb-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-[11px] leading-5 text-amber-950" role="note">
                  写入后将结束 {directSelectedClients.map((client) => client.display_name).join("、")} 的直连模式，切回算力池。
                </p>
              ) : null}

              {deepSeekHarnessSelected ? (
                <details className="mx-4 mb-3 rounded-lg border border-stone-200 bg-stone-50 px-3 py-2">
                  <summary className="cursor-pointer text-[11px] font-semibold text-stone-600">高级：DeepSeek Harness 配置路径</summary>
                  <input
                    aria-label="DSH 配置文件路径"
                    className="mt-2 h-8 w-full rounded-md border border-stone-200 bg-white px-2.5 font-mono text-[11px] text-stone-800 outline-none placeholder:font-sans placeholder:text-stone-400 focus:border-blue-400"
                    disabled={Boolean(capabilityDisabledReason) || writing}
                    onChange={(event) => setDeepSeekHarnessPathOverride(event.target.value)}
                    placeholder={selected.includes("deepseek_harness_desktop") ? "留空使用 ~/.dsh/profiles/desktop/cordis.patch.yml" : "留空使用 ~/.dsh/settings.yaml"}
                    type="text"
                    value={deepSeekHarnessPath}
                  />
                </details>
              ) : null}
            </section>

            <AgentSetupPanel
              items={defaultAgentSetupItems()}
              onConfigure={(item) => setFocusClientKey(item.targetKey ?? item.key)}
            />
            <GeminiClientsPanel
              clientTagKey=""
              gatewayUrl={httpEndpoint ?? ""}
              onWrite={async () => {
                const key = routeProxyKeyQuery.data;
                if (!key) throw new Error("网关尚未就绪，无法写入 Gemini CLI 配置。");
                await configureGeminiClient(httpEndpoint ?? "", key);
              }}
            />

            <details className="mt-3 rounded-xl border border-stone-200 bg-white px-4 py-3" ref={manualParamsRef}>
              <summary className="cursor-pointer text-[12px] font-semibold text-stone-700">手动接入参数</summary>
              <div className="mt-3 grid gap-2.5">
                <EndpointRow label="Base URL" value={httpEndpoint} />
                {httpsEndpoint ? <EndpointRow label="HTTPS Base URL" value={httpsEndpoint} /> : null}
                <EndpointRow label="API Key" secret value={routeServiceReady ? routeProxyKeyQuery.data ?? null : null} />
                {imageEndpoint ? <EndpointRow label="图片端点" value={imageEndpoint} /> : null}
                {httpsEndpoint ? <p className="text-[11px] leading-5 text-stone-500">HTTPS 端点仅在需要 TLS 时使用，客户端必须信任本地根证书。</p> : null}
                {imageEndpoint ? (
                  <details className="rounded-lg border border-stone-100 bg-stone-50 px-2.5 py-2">
                    <summary className="cursor-pointer text-[11px] font-semibold text-stone-600">可用生图模型</summary>
                    <p className="mt-1 text-[11px] leading-5 text-stone-500">图片端点走同一个池、同一张 key。可用的生图模型：{poolImageModels.join("、")}。</p>
                  </details>
                ) : null}
                <p className="text-[11px] leading-5 text-stone-500">内置支持之外的 Agent 可手动填写这些参数；主 Key 覆盖 Codex / Chat 协议族。</p>
                <section aria-labelledby="trae-connection-title" className="grid gap-2 rounded-lg border border-stone-100 bg-stone-50 px-3 py-2.5">
                  <div>
                    <h3 className="text-[11px] font-semibold text-stone-700" id="trae-connection-title">Trae IDE 自定义模型参数</h3>
                    <p className="mt-0.5 text-[11px] leading-5 text-stone-500">在 Trae 中选择 OpenAI-compatible / Chat Completions 格式，再手动填写以下参数。</p>
                  </div>
                  <EndpointRow label="Trae Base URL" value={httpEndpoint} />
                  <EndpointRow label="Trae API Key" secret value={routeServiceReady ? routeProxyKeyQuery.data ?? null : null} />
                  <label className="grid gap-1 text-[11px] font-semibold text-stone-600" htmlFor="trae-model-picker">
                    Trae 模型（手动选择）
                    <select
                      className="h-8 rounded-md border border-stone-200 bg-white px-2.5 font-mono text-[11px] font-normal text-stone-800 outline-none focus:border-blue-400 focus-visible:ring-2 focus-visible:ring-blue-500"
                      aria-label="Trae 模型（手动选择）"
                      id="trae-model-picker"
                      onChange={(event) => setTraeModel(event.target.value)}
                      value={traeModel || cursorModels[0] || ""}
                    >
                      {cursorModels.length ? cursorModels.map((model) => <option key={model} value={model}>{model}</option>) : (
                        <option value="">网关暂未返回可选模型</option>
                      )}
                    </select>
                  </label>
                </section>
                <p className="text-[11px] leading-5 text-stone-500">Kiro 暂未提供经过验证的自定义网关配置写入器；不会猜测设置键名或修改其内部数据库。</p>
              </div>
            </details>

            <section
              aria-labelledby="cursor-manual-setup-title"
              className="mt-3 rounded-xl border border-stone-200 bg-white px-4 py-3"
            >
              <div>
                <h2 className="text-[12px] font-semibold text-stone-800" id="cursor-manual-setup-title">
                  Cursor IDE（手动配置）
                </h2>
                <p className="mt-1 text-[11px] leading-5 text-stone-500">
                  在 Cursor 的 Settings &gt; Models 中手动填写 OpenAI-compatible 参数。不会写入 Cursor 的本地设置，也不会把复制参数标记为已配置。
                </p>
              </div>
              <div className="mt-3 grid gap-2.5">
                <EndpointRow label="Cursor Base URL" value={httpEndpoint} />
                {httpsEndpoint ? <EndpointRow label="Cursor HTTPS Base URL" value={httpsEndpoint} /> : null}
                <EndpointRow
                  label="Cursor API Key"
                  secret
                  value={routeServiceReady ? routeProxyKeyQuery.data ?? null : null}
                />
                <label className="grid gap-1 text-[11px] font-semibold text-stone-600" htmlFor="cursor-model-picker">
                  Cursor 模型（手动选择）
                  <select
                    className="h-8 rounded-md border border-stone-200 bg-white px-2.5 font-mono text-[11px] font-normal text-stone-800 outline-none focus:border-blue-400"
                    aria-label="Cursor 模型"
                    id="cursor-model-picker"
                    onChange={(event) => setCursorModel(event.target.value)}
                    value={cursorModel || cursorModels[0] || ""}
                  >
                    {cursorModels.length ? cursorModels.map((model) => <option key={model} value={model}>{model}</option>) : (
                      <option value="">网关暂未返回可选模型</option>
                    )}
                  </select>
                </label>
                <p className="text-[11px] leading-5 text-stone-500">
                  远程 Cursor 或非本机运行环境无法访问 127.0.0.1；HTTPS 连接需要在客户端信任本地根证书。模型选择仅供手动填写，不会修改 Cursor 设置。
                </p>
              </div>
            </section>
          </div>
        </div>

        <footer className="shrink-0 border-t border-stone-200 bg-stone-100">
          <div
            aria-label="配置写入操作"
            className="mx-auto flex w-full max-w-5xl shrink-0 items-center justify-between gap-3 px-5 py-3 sm:px-6"
            role="group"
          >
            <div className="flex min-w-0 items-center gap-2">
              <span className="shrink-0 text-[11px] font-semibold text-stone-600">
                已勾选 {selected.length} / {clients.length}
              </span>
              <span className="truncate text-[11px] text-stone-400">
                其他客户端的配置文件不会被改动。
              </span>
            </div>
            <button
              className="h-10 shrink-0 rounded-xl bg-stone-900 px-5 text-sm font-semibold text-white shadow-sm motion-control hover:bg-stone-800 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500 disabled:cursor-not-allowed disabled:opacity-60"
              aria-label="一键写入"
              disabled={Boolean(capabilityDisabledReason) || writing || saveCodexLoginMutation.isPending || selected.length === 0}
              type="submit"
            >
              {writing ? "写入中..." : `一键写入${selected.length ? ` (${selected.length})` : ""}`}
            </button>
          </div>
        </footer>
      </form>

      {traeManualDialogOpen ? (
        <TraeManualSetupDialog
          onClose={() => setTraeManualDialogOpen(false)}
          onOpenManualParams={openTraeManualParams}
        />
      ) : null}

      {modelModeHelpOpen ? (
        <ModelModeHelpDialog
          mode={routePoolQuery.data?.model_mode ?? "precise"}
          onClose={() => setModelModeHelpOpen(false)}
        />
      ) : null}

      {slotDialogOpen ? (
        <ClaudeSlotSettingsDialog
          clientConfigJson={settingsQuery.data?.claude_client_config_json}
          error={slotSettingsError}
          onClose={() => setSlotDialogOpen(false)}
          onOpenAccounts={() => onOpenAccounts?.("claude")}
          onSave={(payload) => saveSlotSettingsMutation.mutate(payload)}
          overridesJson={settingsQuery.data?.claude_slot_overrides_json}
          plan={claudeSlotPlanQuery.data}
          saving={saveSlotSettingsMutation.isPending}
        />
      ) : null}
    </div>
  );
}
