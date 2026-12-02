import { useState } from "react";
import { agentClientInfo } from "../../lib/agentClients";

export type AgentSetupItem = {
  key: string;
  capability: "available" | "manual" | "unavailable";
  detail: string;
  targetKey?: string;
};

type Props = {
  items: AgentSetupItem[];
  onConfigure?: (item: AgentSetupItem) => void;
};

export function AgentSetupPanel({ items, onConfigure }: Props) {
  const [selected, setSelected] = useState<string | null>(null);
  const current = items.find((item) => item.key === selected) ?? null;

  return (
    <div aria-label="智能体接入列表" className="space-y-2">
      {items.map((item) => {
        const info = agentClientInfo(item.key);
        const expanded = selected === item.key;
        return (
          <div className="rounded-xl border border-stone-200 bg-white p-2" key={item.key}>
            <button
              aria-expanded={expanded}
              aria-label={`展开 ${info.label}`}
              className="flex w-full items-center gap-2 rounded-lg text-left text-[13px] font-semibold"
              onClick={() => setSelected(expanded ? null : item.key)}
              type="button"
            >
              <span className="h-2 w-2 rounded-full" style={{ background: info.color }} />
              <span className="min-w-0 flex-1 truncate">{info.label}</span>
              <span className="shrink-0 text-[11px] font-normal text-stone-500">
                {item.capability === "available" ? "可配置" : item.capability === "manual" ? "手动 BYOK" : "当前宿主不支持"}
              </span>
            </button>
            {expanded ? (
              <div className="mt-2 space-y-2 text-[12px] text-stone-600">
                <p>{item.detail}</p>
                <button
                  aria-label={`复制 ${info.label} 接入信息`}
                  className="rounded-lg border border-stone-200 px-2 py-1"
                  onClick={() => {
                    void navigator.clipboard?.writeText(item.detail);
                  }}
                  type="button"
                >
                  复制信息
                </button>
                <button
                  aria-label={`配置 ${info.label}`}
                  className="rounded-lg bg-stone-900 px-2 py-1 text-white disabled:opacity-50"
                  disabled={item.capability !== "available" || !onConfigure}
                  onClick={() => onConfigure?.(item)}
                  type="button"
                >
                  配置
                </button>
              </div>
            ) : null}
          </div>
        );
      })}
      {current ? null : <p className="text-[12px] text-stone-400">未选择智能体。</p>}
    </div>
  );
}

/** Default catalog: Gemini stays unavailable until E5, Cursor is manual BYOK. */
export function defaultAgentSetupItems(): AgentSetupItem[] {
  return [
    { key: "codex", capability: "available", detail: "Codex CLI 使用本机官方登录或路由配置。" },
    { key: "claude_code", capability: "available", detail: "Claude Code 支持官方登录与 API 槽位。" },
    { key: "opencode", capability: "manual", detail: "OpenCode 需按客户端文档手动填写网关地址与 Key。" },
    { key: "gemini_cli", capability: "unavailable", detail: "Gemini 网关尚未接入，请先完成后端适配。" },
    { key: "cursor", capability: "manual", detail: "Cursor IDE 为手动 BYOK；请在 Settings > Models 填写网关地址。" },
  ];
}
