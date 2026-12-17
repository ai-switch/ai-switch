/** Shared view helpers for the Stats page and the standalone request log page. */

import type { UsageRowSource } from "./api/types";

export const periods = [
  { key: "today", label: "当日" },
  { key: "24h", label: "24h" },
  { key: "week", label: "本周" },
  { key: "7d", label: "7d" },
  { key: "month", label: "本月" },
  { key: "30d", label: "30d" },
  { key: "all", label: "累计" },
  { key: "custom", label: "自定义" },
] as const;

export type Period = (typeof periods)[number]["key"];

/**
 * The transcript scan is the expensive half of this query. A warm scan of a
 * ~1400-file corpus measured 1.1s, so a 10s interval would keep a blocking
 * thread busy over a tenth of the time for numbers that only change when a CLI
 * writes a turn.
 */
export const usageRefreshMs = 30_000;

export const usagePageSize = 20;

export function periodSince(period: Period, customSince = "", now = new Date()) {
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  switch (period) {
    case "today": {
      return today.toISOString();
    }
    case "24h": {
      const ms = now.getTime() - 24 * 60 * 60 * 1000;
      return new Date(ms).toISOString();
    }
    case "week": {
      const day = now.getDay();
      const daysFromMonday = day === 0 ? 6 : day - 1;
      const monday = new Date(today);
      monday.setDate(today.getDate() - daysFromMonday);
      return monday.toISOString();
    }
    case "7d": {
      const ms = now.getTime() - 7 * 24 * 60 * 60 * 1000;
      return new Date(ms).toISOString();
    }
    case "month": {
      const firstOfMonth = new Date(now.getFullYear(), now.getMonth(), 1);
      return firstOfMonth.toISOString();
    }
    case "30d": {
      const ms = now.getTime() - 30 * 24 * 60 * 60 * 1000;
      return new Date(ms).toISOString();
    }
    case "all": {
      return null;
    }
    case "custom": {
      return customSince ? new Date(customSince).toISOString() : null;
    }
  }
}

export function formatTime(value: string | null | undefined) {
  if (!value) {
    return "-";
  }
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

/** TPS is stored as tok/s × 1000 to stay integer through IPC. */
export function formatTps(milli: number | null | undefined) {
  return milli == null ? "—" : `${(milli / 1000).toFixed(1)} tok/s`;
}

export const sourceLabels: Record<UsageRowSource, string> = {
  matched: "匹配",
  session_only: "仅会话",
  proxy_only: "仅代理",
};

export const sourceStyles: Record<UsageRowSource, string> = {
  matched: "bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200",
  session_only: "bg-blue-50 text-blue-800 ring-1 ring-blue-200",
  proxy_only: "bg-amber-50 text-amber-800 ring-1 ring-amber-200",
};

export function errorMessage(error: unknown) {
  if (error instanceof Error && error.message.trim()) {
    return error.message;
  }
  if (error && typeof error === "object") {
    const record = error as { message?: unknown; details?: unknown };
    for (const field of [record.message, record.details]) {
      if (typeof field === "string" && field.trim()) {
        return field.trim();
      }
    }
  }
  return "读取用量失败";
}
