import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useState } from "react";
import { getUsageOverview } from "../../lib/api/client";
import { AGENT_CLIENT_FILTER_KEYS, agentClientInfo } from "../../lib/agentClients";
import { formatCompactCount, formatCostMicros, formatExactCount } from "../../lib/usageFormat";
import { decodeStoredBody, parseUsageMetadata, prettyJsonOrText } from "../../lib/usageMetadata";
import {
  errorMessage,
  formatTime,
  periodSince,
  periods,
  sourceLabels,
  usagePageSize as pageSize,
  usageRefreshMs as refreshMs,
  type Period,
} from "../../lib/usageView";
import type { UsageOverviewRow } from "../../lib/api/types";

/**
 * The log page owns the per-request rows. The Stats page keeps only aggregate
 * numbers, so the same request can be inspected here without making the
 * dashboard scroll through every individual call.
 */

const providerStyles: Record<string, string> = {
  gemini: "bg-emerald-500 text-white",
  claude: "bg-amber-500 text-white",
  openai: "bg-sky-500 text-white",
  grok: "bg-violet-500 text-white",
};

/** Mirrors the backend's synthetic key for requests with no owning credential. */
const UNASSIGNED_ACCOUNT_KEY = "__unassigned__";

const providerTags: Record<string, string> = {
  gemini: "Gm",
  claude: "Cl",
  openai: "Oa",
  grok: "Gr",
};

function providerTag(provider: string) {
  const value = provider.trim().toLowerCase();
  if (!value) return "??";
  return providerTags[value] ?? value.slice(0, 2).replace(/^./, (c) => c.toUpperCase());
}

function hostFor(row: UsageOverviewRow, targetUrl: string | null) {
  if (targetUrl) {
    try {
      return new URL(targetUrl).host;
    } catch {
      return targetUrl;
    }
  }
  return row.source_label || row.account_name || "本机会话";
}

function seconds(milli: number | null | undefined) {
  if (milli == null || milli < 0) return null;
  if (milli < 1000) return `${(milli / 1000).toFixed(1)} 秒`;
  return `${Math.round(milli / 1000)} 秒`;
}

/**
 * The client path and the upstream path are two different dialects: a Codex
 * turn always arrives as /v1/responses whatever it is translated into. The
 * proxy records both, so the log can name the conversion instead of showing a
 * meaningless "matched" tag.
 */
function protocolFromPath(path: string | null | undefined) {
  if (!path) return null;
  const value = path.toLowerCase();
  if (value.includes("/v1/responses")) return "Responses";
  if (value.includes("/v1/messages")) return "Messages";
  if (value.includes("/v1/chat/completions")) return "Chat";
  if (value.includes(":generatecontent") || value.includes("/v1beta/models")) return "Gemini";
  if (value.includes("/v1/models")) return "Models";
  return null;
}

function conversionLabel(row: UsageOverviewRow, upstreamPath: string | null) {
  const client = protocolFromPath(row.path);
  const upstream =
    protocolFromPath(upstreamPath) ??
    (() => {
      const provider = row.provider.toLowerCase();
      if (provider.includes("gemini") || provider.includes("google")) return "Gemini";
      if (provider.includes("claude") || provider.includes("anthropic")) return "Claude";
      if (provider.includes("openai") || provider === "codex") return "OpenAI";
      if (provider.includes("grok") || provider.includes("xai")) return "Grok";
      return null;
    })();
  if (!client && !upstream) return null;
  if (!client) return `CLI → ${upstream}`;
  if (!upstream || upstream === client) return client;
  return `${client} → ${upstream}`;
}

/** Whether the request reached its upstream through this gateway or directly. */
function accessLabel(row: UsageOverviewRow) {
  return row.source === "session_only" ? "直连" : "AI Switch";
}

/** Cache reads over all prompt tokens; output tokens are not part of a prompt. */
function cacheRate(row: UsageOverviewRow) {
  const prompt = row.input_tokens + row.cache_write_tokens + row.cache_read_tokens;
  return prompt > 0 ? row.cache_read_tokens / prompt : null;
}

/** TPS uses the generation window only — TTFT is latency, not output speed. */
function rowTps(row: UsageOverviewRow) {
  const duration = row.duration_ms;
  const ttft = row.ttft_ms;
  if (duration == null || ttft == null || duration <= ttft || row.output_tokens <= 0) {
    return null;
  }
  return (row.output_tokens * 1000) / (duration - ttft);
}

function detailId(rowId: string) {
  return `request-log-detail-${rowId}`;
}

function DetailField({
  label,
  value,
  mono,
}: {
  label: string;
  value: string;
  mono?: boolean;
}) {
  return (
    <div>
      <p className="text-[11px] font-medium text-stone-500">{label}</p>
      <p
        className={
          mono
            ? "mt-0.5 break-all font-mono text-[11px] text-stone-700"
            : "mt-0.5 break-all text-stone-800"
        }
      >
        {value}
      </p>
    </div>
  );
}

function DetailBlock({ label, body }: { label: string; body: string }) {
  return (
    <div className="mt-3">
      <p className="text-[11px] font-medium text-stone-500">{label}</p>
      <pre className="mt-1 max-h-56 overflow-auto rounded-lg border border-stone-200 bg-white p-2 font-mono text-[11px] leading-relaxed text-stone-700">
        {body}
      </pre>
    </div>
  );
}

/**
 * Everything known about one request, including the raw proxy metadata.
 * Session-only rows come from a CLI transcript that never touched this proxy,
 * so they have no metadata to show; saying that outright beats an empty panel
 * that reads like a loading failure.
 */
function RequestDetail({ row }: { row: UsageOverviewRow }) {
  const metadata = row.metadata_json ? parseUsageMetadata(row.metadata_json) : null;
  const [responseBody, setResponseBody] = useState<string | null>(null);
  const encodedBody = metadata?.responseBody ?? null;
  useEffect(() => {
    if (!encodedBody) {
      setResponseBody(null);
      return;
    }
    let active = true;
    void decodeStoredBody(encodedBody).then((decoded) => {
      if (active) setResponseBody(decoded);
    });
    return () => {
      active = false;
    };
  }, [encodedBody]);
  const mapping =
    metadata?.requestedModel &&
    metadata.upstreamModel &&
    metadata.requestedModel !== metadata.upstreamModel
      ? `${metadata.requestedModel} → ${metadata.upstreamModel}`
      : null;
  const outcome = row.success ? "成功" : "失败";
  return (
    <div
      aria-label={`请求 ${row.id} 详情`}
      className="border-t border-stone-100 bg-stone-50 px-3 py-3"
      id={detailId(row.id)}
    >
      <div className="flex items-center justify-between gap-2">
        <p className="text-[12px] font-semibold text-stone-800">请求详情</p>
        <p className="break-all font-mono text-[11px] text-stone-500">{row.id}</p>
      </div>
      <div className="mt-3 grid gap-2 text-[12px] sm:grid-cols-2 lg:grid-cols-3">
        <DetailField label="时间" value={formatTime(row.occurred_at)} />
        <DetailField
          label="来源"
          value={
            row.source_label
              ? `${sourceLabels[row.source]} · ${row.source_label}`
              : sourceLabels[row.source]
          }
        />
        <DetailField label="平台" value={row.provider} />
        <DetailField label="客户端" value={metadata?.clientKey ?? "unknown"} />
        <DetailField
          label="协议转换"
          value={conversionLabel(row, metadata?.upstreamPath ?? null) ?? "—"}
        />
        <DetailField label="模型" value={row.model} />
        {mapping ? <DetailField label="模型映射" value={mapping} /> : null}
        <DetailField label="账号" value={row.account_name ?? "未经代理"} />
        <DetailField label="账号 ID" mono value={row.account_id ?? "-"} />
        <DetailField label="请求路径" mono value={row.path ?? "-"} />
        <DetailField label="上游路径" mono value={metadata?.upstreamPath ?? "-"} />
        <DetailField label="状态" value={row.status ? `${row.status} · ${outcome}` : outcome} />
        <DetailField label="输入 Token" value={formatExactCount(row.input_tokens)} />
        <DetailField label="输出 Token" value={formatExactCount(row.output_tokens)} />
        <DetailField label="缓存写入 Token" value={formatExactCount(row.cache_write_tokens)} />
        <DetailField label="缓存读取 Token" value={formatExactCount(row.cache_read_tokens)} />
        <DetailField
          label="缓存命中率"
          value={
            cacheRate(row) == null
              ? "—"
              : `${((cacheRate(row) as number) * 100).toFixed(1)}%`
          }
        />
        <DetailField
          label="费用"
          value={
            row.price_source
              ? `${formatCostMicros(row.cost_micros)}（${row.price_source === "upstream" ? "上游价格" : "本地价格表估算"}）`
              : "无价格"
          }
        />
        <DetailField label="总耗时" value={row.duration_ms == null ? "—" : `${row.duration_ms} ms`} />
        <DetailField
          label="首字时间 (TTFT)"
          value={row.ttft_ms == null ? "—" : `${row.ttft_ms} ms`}
        />
        <DetailField
          label="输出 TPS"
          value={rowTps(row) == null ? "—" : `${(rowTps(row) as number).toFixed(1)} tok/s`}
        />
        <DetailField label="上游响应 ID" mono value={row.upstream_response_id ?? "-"} />
        {metadata?.targetUrl ? (
          <DetailField label="上游地址" mono value={metadata.targetUrl} />
        ) : null}
        {metadata?.traceId ? <DetailField label="追踪 ID" mono value={metadata.traceId} /> : null}
      </div>
      {metadata?.errorMessage ? (
        <DetailBlock body={metadata.errorMessage} label="错误信息" />
      ) : null}
      {responseBody ? (
        <DetailBlock body={prettyJsonOrText(responseBody)} label="上游原始响应" />
      ) : null}
      {metadata ? (
        <DetailBlock
          body={metadata.formatted}
          label={metadata.valid ? "metadata_json" : "metadata_json 无法解析，显示原始内容。"}
        />
      ) : (
        <p className="mt-3 text-[11px] text-stone-500">
          这条记录只来自本机 CLI 会话文件，没有经过本代理，因此没有代理元数据可展示。
        </p>
      )}
    </div>
  );
}

/** One dense log row, laid out like a request trace: identity → model → volume → speed → result. */
function RequestLogRow({
  row,
  expanded,
  onToggle,
}: {
  row: UsageOverviewRow;
  expanded: boolean;
  onToggle: () => void;
}) {
  const metadata = row.metadata_json ? parseUsageMetadata(row.metadata_json) : null;
  const host = hostFor(row, metadata?.targetUrl ?? null);
  const duration = seconds(row.duration_ms);
  const ttft = seconds(row.ttft_ms);
  const tps = rowTps(row);
  const conversion = conversionLabel(row, metadata?.upstreamPath ?? null);
  const hitRate = cacheRate(row);
  const tag = providerTag(row.provider);
  return (
    <div className="bg-white" data-request-log-row data-testid="request-log-row">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2.5 text-[12px] text-stone-600 lg:grid lg:grid-cols-[minmax(160px,1.2fr)_76px_minmax(110px,1fr)_92px_82px_104px_96px_66px_56px] lg:items-center lg:gap-2">
        <div className="order-1 flex min-w-0 items-center gap-2 lg:order-none">
          <span
            aria-hidden="true"
            className={`grid h-6 w-6 shrink-0 place-items-center rounded text-[10px] font-bold ${
              providerStyles[row.provider.toLowerCase()] ?? "bg-stone-400 text-white"
            }`}
          >
            {tag}
          </span>
          <span className="flex min-w-0 flex-col gap-0.5">
            <span className="truncate text-[11px] font-medium text-stone-700" title={`${row.provider} · ${host}`}>
              {row.provider} · {host}
            </span>
            <span className="flex flex-wrap items-center gap-1">
              {row.source !== "session_only" ? (
                <span className="rounded bg-blue-50 px-1.5 py-px text-[10px] font-semibold text-blue-700 ring-1 ring-blue-200">
                  API
                </span>
              ) : null}
              {conversion ? (
                <span
                  className="rounded bg-stone-100 px-1.5 py-px text-[10px] font-medium text-stone-600 ring-1 ring-stone-200"
                  title={`请求路径 ${row.path ?? "客户端会话"}；上游路径 ${metadata?.upstreamPath ?? row.provider}`}
                >
                  {conversion}
                </span>
              ) : null}
            </span>
          </span>
        </div>
        <span className="order-2 shrink-0 lg:order-none">
          <span className="mr-1 text-[10px] text-stone-400 lg:hidden">接入</span>
          <span
            className={`rounded px-1.5 py-px text-[10px] font-semibold ring-1 ${
              row.source === "session_only"
                ? "bg-amber-50 text-amber-700 ring-amber-200"
                : "bg-emerald-50 text-emerald-700 ring-emerald-200"
            }`}
            title={row.source === "session_only" ? "本机 CLI 直接访问上游，未经过网关" : "请求经过 AI Switch 网关转发"}
          >
            {accessLabel(row)}
          </span>
        </span>
        <span className="order-3 min-w-0 truncate font-medium text-stone-800 lg:order-none" title={row.model}>
          <span className="mr-1 text-[10px] text-stone-400 lg:hidden">模型</span>
          {row.model}
        </span>
        <span className="order-4 flex shrink-0 flex-col lg:order-none">
          <span title={`输入 ${formatExactCount(row.input_tokens)}；输出 ${formatExactCount(row.output_tokens)}`}>
            <span className="mr-1 text-[10px] text-stone-400 lg:hidden">Token</span>
            <span className="font-mono text-stone-700">{formatCompactCount(row.input_tokens)}</span>
            <span className="mx-1 text-stone-300">/</span>
            <span className="font-mono text-stone-700">{formatCompactCount(row.output_tokens)}</span>
          </span>
          <span
            className="text-[10px] text-stone-400"
            title="缓存读取 ÷ (输入 + 缓存写入 + 缓存读取)，不含输出"
          >
            缓存 {hitRate == null ? "—" : `${Math.round(hitRate * 100)}%`}
          </span>
        </span>
        <span
          className={`order-5 shrink-0 font-semibold text-emerald-600 lg:order-none ${
            row.price_source === "estimated" ? "opacity-70" : ""
          }`}
          title={row.price_source === "estimated" ? "按本地价格表估算" : row.price_source === "upstream" ? "上游价格" : undefined}
        >
          <span className="mr-1 text-[10px] text-stone-400 lg:hidden">费用</span>
          {row.price_source ? formatCostMicros(row.cost_micros) : "无价格"}
        </span>
        <span className="order-6 flex shrink-0 flex-col lg:order-none">
          <span className={`font-semibold ${row.success ? "text-red-600" : "text-red-700"}`}>
            {duration ?? "—"}
          </span>
          <span className="text-[10px] text-stone-400" title="首字时间 (TTFT)">
            首字 {ttft ?? "—"}
          </span>
        </span>
        <span
          className="order-7 shrink-0 text-stone-700 lg:order-none"
          title="输出 token ÷ (总耗时 − 首字时间)"
        >
          <span className="mr-1 text-[10px] text-stone-400 lg:hidden">速度</span>
          {tps == null ? "—" : `≥${Math.floor(tps)} token/秒`}
        </span>
        <span className="order-8 flex shrink-0 items-center gap-1.5 lg:order-none">
          <span
            aria-hidden="true"
            className={`h-2 w-2 shrink-0 rounded-full ${row.success ? "bg-emerald-500" : "bg-red-500"}`}
          />
          <span className={row.success ? "text-stone-700" : "font-semibold text-red-700"}>
            {row.status ?? (row.success ? "成功" : "失败")}
          </span>
        </span>
        <button
          aria-controls={detailId(row.id)}
          aria-expanded={expanded}
          aria-label={`${expanded ? "隐藏" : "查看"}请求 ${row.id} 详情`}
          className="order-9 shrink-0 rounded-lg border border-stone-200 bg-white px-2.5 py-1 text-[12px] font-semibold text-stone-700 motion-control hover:bg-stone-50 lg:order-none lg:justify-self-end"
          onClick={onToggle}
          type="button"
        >
          详情
        </button>
      </div>
      {expanded ? <RequestDetail row={row} /> : null}
    </div>
  );
}

export function RequestLogPanel() {
  const [period, setPeriod] = useState<Period>("today");
  const [page, setPage] = useState(1);
  const [showDirect, setShowDirect] = useState(false);
  const [clientKey, setClientKey] = useState("");
  const [accountKey, setAccountKey] = useState("");
  const [expandedRowId, setExpandedRowId] = useState<string | null>(null);
  const [customSince, setCustomSince] = useState("");
  const [customUntil, setCustomUntil] = useState("");
  const customBounds = period === "custom" ? `${customSince}|${customUntil}` : null;
  const customValid = period !== "custom" || (Boolean(customSince) && Boolean(customUntil)
    && new Date(customSince).getTime() < new Date(customUntil).getTime());
  const query = useQuery({
    queryKey: [
      "request-log",
      period,
      page,
      pageSize,
      customBounds,
      showDirect,
      clientKey,
      accountKey,
    ],
    queryFn: () =>
      getUsageOverview(
        periodSince(period, customSince),
        page,
        pageSize,
        period === "custom" && customUntil ? new Date(customUntil).toISOString() : null,
        showDirect,
        clientKey || null,
        accountKey || null,
      ),
    enabled: customValid,
    placeholderData: keepPreviousData,
    refetchInterval: refreshMs,
  });
  const overview = query.data;
  const accountOptions = overview?.account_options ?? [];
  const rowCount = overview?.row_count ?? 0;
  const pageCount = Math.max(1, Math.ceil(rowCount / pageSize));
  const selectPeriod = (next: Period) => {
    setPeriod(next);
    setPage(1);
    setExpandedRowId(null);
  };
  const toggleDirect = (next: boolean) => {
    setShowDirect(next);
    setPage(1);
    setExpandedRowId(null);
  };
  const selectClient = (next: string) => {
    setClientKey(next);
    setPage(1);
    setExpandedRowId(null);
  };
  const selectAccount = (next: string) => {
    setAccountKey(next);
    setPage(1);
    setExpandedRowId(null);
  };
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-stone-200 bg-white px-3 py-2">
        <span className="shrink-0 text-[11px] font-semibold text-stone-500">时间范围</span>
        <div className="flex min-w-0 flex-1 gap-1 overflow-x-auto">
          {periods.map((item) => (
            <button
              className={`shrink-0 rounded-lg px-2 py-1 text-[11px] font-semibold motion-control ${
                period === item.key
                  ? "bg-stone-900 text-white shadow-sm"
                  : "text-stone-500 hover:bg-stone-100 hover:text-stone-900"
              }`}
              key={item.key}
              onClick={() => selectPeriod(item.key)}
              type="button"
            >
              {item.label}
            </button>
          ))}
        </div>
        <label className="flex shrink-0 items-center gap-1.5 border-l border-stone-200 pl-2 text-[11px] font-medium text-stone-600">
          <span className="shrink-0">智能体</span>
          <select
            aria-label="智能体筛选"
            className="max-w-[150px] rounded-lg border border-stone-200 bg-white px-2 py-1 text-[11px] font-medium text-stone-700 outline-none focus:border-blue-400"
            onChange={(event) => selectClient(event.target.value)}
            value={clientKey}
          >
            <option value="">全部</option>
            {AGENT_CLIENT_FILTER_KEYS.map((key) => (
              <option key={key} value={key}>
                {agentClientInfo(key).label}
              </option>
            ))}
          </select>
        </label>
        <label className="flex shrink-0 items-center gap-1.5 border-l border-stone-200 pl-2 text-[11px] font-medium text-stone-600">
          <span className="shrink-0">账号</span>
          <select
            aria-label="账号筛选"
            className="max-w-[190px] rounded-lg border border-stone-200 bg-white px-2 py-1 text-[11px] font-medium text-stone-700 outline-none focus:border-blue-400"
            onChange={(event) => selectAccount(event.target.value)}
            value={accountKey}
          >
            <option value="">全部</option>
            {accountKey && !accountOptions.some((option) => option.key === accountKey) ? (
              <option value={accountKey}>
                {accountKey === UNASSIGNED_ACCOUNT_KEY ? "未经代理" : accountKey}
              </option>
            ) : null}
            {accountOptions.map((option) => (
              <option key={option.key} title={option.label} value={option.key}>
                {option.label} · {option.request_count}
              </option>
            ))}
          </select>
        </label>
        <label
          className="flex shrink-0 cursor-pointer items-center gap-1.5 border-l border-stone-200 pl-2 text-[11px] font-medium text-stone-600"
          title="本机会话请求没有经过网关，默认不显示"
        >
          <input
            aria-label="显示直连会话请求"
            checked={showDirect}
            className="h-3.5 w-3.5 accent-stone-900"
            onChange={(event) => toggleDirect(event.target.checked)}
            type="checkbox"
          />
          显示直连
        </label>
      </div>
      {period === "custom" ? (
        <div className="flex flex-wrap items-center gap-2 rounded-xl border border-stone-200 bg-white px-3 py-2 text-[12px] text-stone-600">
          <label className="flex items-center gap-2">
            从
            <input aria-label="日志开始时间" className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[12px] outline-none focus:border-blue-400"
              onChange={(event) => setCustomSince(event.target.value)} type="datetime-local" value={customSince} />
          </label>
          <label className="flex items-center gap-2">
            到
            <input aria-label="日志结束时间" className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[12px] outline-none focus:border-blue-400"
              onChange={(event) => setCustomUntil(event.target.value)} type="datetime-local" value={customUntil} />
          </label>
          {!customValid ? <span className="text-[11px] text-red-600">开始时间必须早于结束时间</span> : null}
        </div>
      ) : null}
      {query.isError ? (
        <p className="rounded-lg bg-red-50 px-3 py-2 text-[12px] text-red-700" role="alert">
          {errorMessage(query.error)}
        </p>
      ) : !customValid ? (
        <p className="text-[12px] text-stone-500" role="status">请选择有效的开始与结束时间。</p>
      ) : !overview ? (
        <p className="text-[12px] text-stone-500" role="status">
          正在读取本机会话记录…首次扫描较慢，之后会走缓存。
        </p>
      ) : (
        <div className="overflow-hidden rounded-xl border border-stone-200 bg-white">
          <div className="flex items-center justify-between gap-2 border-b border-stone-100 bg-stone-50 px-3 py-2">
            <p className="text-[12px] font-semibold text-stone-700">请求日志</p>
            <p className="text-[11px] font-medium text-stone-500">
              {formatExactCount(rowCount)} 条 · 第 {page} / {pageCount} 页
            </p>
          </div>
          <div
            className="hidden lg:grid lg:grid-cols-[minmax(160px,1.2fr)_76px_minmax(110px,1fr)_92px_82px_104px_96px_66px_56px] lg:gap-2 border-b border-stone-100 bg-white px-3 py-2 text-[11px] font-medium text-stone-500"
            data-testid="request-log-header"
          >
            <span>来源</span>
            <span>接入</span>
            <span>模型</span>
            <span>输入/输出 · 缓存</span>
            <span>费用</span>
            <span>耗时 / 首字</span>
            <span>输出速度</span>
            <span>状态</span>
            <span />
          </div>
          {overview.rows.length === 0 ? (
            <p className="px-3 py-4 text-[12px] text-stone-500">当前筛选范围内暂无请求。</p>
          ) : (
            <div className="divide-y divide-stone-100">
              {overview.rows.map((row) => (
                <RequestLogRow
                  expanded={expandedRowId === row.id}
                  key={row.id}
                  onToggle={() =>
                    setExpandedRowId((current) => (current === row.id ? null : row.id))
                  }
                  row={row}
                />
              ))}
            </div>
          )}
          {overview.rows.length > 0 ? (
            <div className="flex items-center justify-between gap-2 border-t border-stone-100 bg-stone-50 px-3 py-2">
              <p className="text-[11px] font-medium text-stone-500">
                第 {page} / {pageCount} 页
              </p>
              <div className="flex items-center gap-1.5">
                <button
                  aria-label="上一页"
                  className="grid h-6 w-6 place-items-center rounded-md border border-stone-300 bg-white text-stone-700 motion-control hover:bg-stone-100 disabled:cursor-not-allowed disabled:opacity-40"
                  disabled={page <= 1}
                  onClick={() => setPage((current) => Math.max(1, current - 1))}
                  type="button"
                >
                  <ChevronLeft aria-hidden="true" className="h-3.5 w-3.5" />
                </button>
                <span className="whitespace-nowrap font-mono text-[11px] text-stone-600">
                  {page}/{pageCount}
                </span>
                <button
                  aria-label="下一页"
                  className="grid h-6 w-6 place-items-center rounded-md border border-stone-300 bg-white text-stone-700 motion-control hover:bg-stone-100 disabled:cursor-not-allowed disabled:opacity-40"
                  disabled={page >= pageCount}
                  onClick={() => setPage((current) => Math.min(pageCount, current + 1))}
                  type="button"
                >
                  <ChevronRight aria-hidden="true" className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}
