import { AgentLogo } from "../components/brand/AgentLogo";

/**
 * 客户端接入页现在是**一张统一列表**，没有平台 tab。
 *
 * 账号池只有一个（后端池身份恒为 codex），左侧导航也早就没有平台入口。
 * 但客户端侧仍然客观存在不同协议族：Codex CLI 读 config.toml 并声明
 * `wire_api="responses"`，Claude Code 读 settings.json 并自己拼 `/v1/messages`，
 * 其余第三方 Agent 走 OpenAI 兼容的 Chat Completions。所以「接口格式」是
 * 每个智能体自己的属性，用来决定写入时走哪一组适配器、哪一把接入 Key，
 * 而不是一个需要用户先选的平台层级。
 */
export type AgentInterfaceFormat = "responses" | "chat" | "messages";

export const interfaceFormatLabels: Record<AgentInterfaceFormat, string> = {
  responses: "Responses",
  chat: "Chat",
  messages: "Messages",
};

export const interfaceFormatHints: Record<AgentInterfaceFormat, string> = {
  responses: "OpenAI Responses 协议，写入 Codex 系配置文件",
  chat: "OpenAI 兼容 Chat Completions，第三方 Agent 默认",
  messages: "Anthropic Messages 协议，Claude Code 专用",
};

/**
 * 默认写入格式：Codex CLI 用 Responses，Claude Code 用 Messages，其余一律 Chat。
 * 个别第三方客户端（如 ZCode）自己的配置文件里会声明 Responses；卡片上的
 * 徽标表示网关按哪个协议族为它写配置，具体线格式仍由各自的适配器决定。
 */
export function defaultAgentInterfaceFormat(clientKey: string, _platform?: string): AgentInterfaceFormat {
  if (clientKey === "codex") return "responses";
  if (clientKey === "claude_code" || clientKey === "claude") return "messages";
  return "chat";
}

/** 写入时按接口格式落到后端的协议族；后端的 `platform` 只是协议族标识。 */
export const DEFAULT_AGENT_PLATFORM = "codex";
export const MESSAGES_AGENT_PLATFORM = "claude";

export function platformForInterfaceFormat(format: AgentInterfaceFormat): string {
  return format === "messages" ? MESSAGES_AGENT_PLATFORM : DEFAULT_AGENT_PLATFORM;
}

/**
 * 统一列表 = 原 Codex 组全部客户端 + Claude Code。
 * Claude 协议组下与第三方同名的客户端不重复出现：一个 Agent 只写一份配置。
 */
export const CLAUDE_CODE_CLIENT_KEY = "claude_code";

/** 兼容旧深链参数；现在页面只有一张列表，平台参数不再影响展示。 */
export const clientSetupPlatforms = ["codex", "claude", "gemini", "grok"] as const;
export type ClientSetupPlatform = (typeof clientSetupPlatforms)[number];

export const clientSetupPlatformLabels: Record<ClientSetupPlatform, string> = {
  codex: "Codex",
  claude: "Claude",
  gemini: "Gemini",
  grok: "Grok",
};

export function clientSetupPlatformOf(value: string | null | undefined): ClientSetupPlatform {
  return clientSetupPlatforms.includes((value ?? "") as ClientSetupPlatform)
    ? (value as ClientSetupPlatform)
    : "codex";
}

type ClientIconProps = {
  clientKey: string;
  className?: string;
};

/** Shared offline client artwork for setup cards and the live routing view. */
export function ClientIcon({ clientKey, className = "h-5 w-5" }: ClientIconProps) {
  return <AgentLogo clientKey={clientKey} className={className} />;
}

/** Alias used by the upstream plugin's client setup screen. */
export const interfaceFormatForClient = defaultAgentInterfaceFormat;

/** Extra activation steps are explicit; a config write must not imply they ran. */
export function clientConfigWriteHint(clientKey: string): string | null {
  switch (clientKey) {
    case "pi":
      return "写入后在 Pi 的 /model 中选择 ai-switch 下的模型；不会覆盖当前会话已选模型。";
    case "kimi_code":
      return "写入 Kimi Code 的供应商、模型和默认模型；保留其他供应商配置，兼容旧 config.json。";
    case "minimax_agent":
      return "面向 MiniMax 开源 Mini-Agent（~/.mini-agent/config/config.yaml），不是 MiniMax 网页或桌面产品。";
    case "agy":
      return "AGY 必须通过生成的启动脚本运行：Windows 使用 powershell -File ~/.gemini/antigravity-cli/ai-switch.ps1；macOS/Linux 使用 sh ~/.gemini/antigravity-cli/ai-switch.sh。脚本只为 CLI 进程注入 Key 和地址，不改全局环境变量；直接运行 agy 不会自动读取这些凭据。";
    case "trae":
      return "Trae IDE 没有经过验证的自动配置写入器。请在 Trae 的「设置 → 模型 → 添加模型 → 自定义模型」中手动填写网关地址、Key 与模型；本工具不会标记其为已配置。";
    case "kiro":
      return "Kiro 暂未提供经过验证的自定义网关配置写入器；不会猜测设置键名或修改其内部数据库。";
    default:
      return null;
  }
}
