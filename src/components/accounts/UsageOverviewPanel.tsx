import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { BarChart3, Download, List, ScrollText, Settings2 } from "lucide-react";
import { useEffect, useState } from "react";
import { ModelPricingDialog } from "./ModelPricingDialog";
import { MotionNumber } from "../motion/MotionPrimitives";
import { UsageTrendChart } from "./UsageTrendChart";
import { AccountStatsPopover } from "./AccountStatsPopover";
import { SubscriptionLoginDialog } from "./SubscriptionLoginDialog";
import {
  exportUsageCsv,
  getQuotaOverview,
  getUsageOverview,
} from "../../lib/api/client";
import { formatCompactCount, formatCostMicros, formatExactCount } from "../../lib/usageFormat";
import {
  errorMessage,
  periodSince,
  periods,
  usagePageSize as pageSize,
  usageRefreshMs as refreshMs,
  type Period,
} from "../../lib/usageView";
import type { UsageOverviewGroupRow } from "../../lib/api/types";

const groupDimensions = [
  { key: "model", label: "模型", header: "模型", field: "by_model" },
  { key: "platform", label: "平台", header: "平台", field: "by_platform" },
  { key: "account", label: "账号", header: "账号", field: "by_account" },
  { key: "source", label: "来源", header: "来源", field: "by_source" },
] as const;

type GroupDimension = (typeof groupDimensions)[number]["key"];

/** The grouped numbers as a table, or the same numbers over time as bars. */
const groupViews = [
  { key: "list", label: "列表", Icon: List },
  { key: "chart", label: "图表", Icon: BarChart3 },
] as const;

type GroupView = (typeof groupViews)[number]["key"];

/** Rows shown in a grouping table before the rest are summarized away. */
const groupRowLimit = 12;

function SummaryCard({
  label,
  value,
  title,
}: {
  label: string;
  value: string;
  title: string;
}) {
  return (
    <div className="rounded-xl border border-stone-200 bg-stone-50 p-3">
      <p className="text-[11px] font-medium text-stone-500">{label}</p>
      <p className="mt-1 text-lg font-semibold text-stone-950" title={title}>
        <MotionNumber value={value} />
      </p>
    </div>
  );
}

function GroupTable({
  header,
  rows,
}: {
  header: string;
  rows: UsageOverviewGroupRow[];
}) {
  const shown = rows.slice(0, groupRowLimit);
  const hidden = rows.length - shown.length;
  return (
    <div className="overflow-hidden rounded-xl border border-stone-200">
      <div className="grid grid-cols-[1.6fr_0.6fr_0.8fr_0.8fr_0.8fr_0.8fr] gap-2 border-b border-stone-100 bg-stone-50 px-3 py-2 text-[11px] font-medium text-stone-500">
        <span>{header}</span>
        <span className="text-right">请求</span>
        <span className="text-right">输入</span>
        <span className="text-right">输出</span>
        <span className="text-right">缓存</span>
        <span className="text-right">费用</span>
      </div>
      {shown.length === 0 ? (
        <p className="px-3 py-3 text-[12px] text-stone-500">当前筛选范围内没有数据。</p>
      ) : (
        <div className="divide-y divide-stone-100">
          {shown.map((row) => (
            <div
              className="grid grid-cols-[1.6fr_0.6fr_0.8fr_0.8fr_0.8fr_0.8fr] gap-2 px-3 py-2 text-[12px]"
              key={row.key}
            >
              <span className="truncate text-stone-800" title={row.key}>
                {row.key}
              </span>
              <span className="text-right text-stone-600" title={formatExactCount(row.request_count)}>
                {formatCompactCount(row.request_count)}
              </span>
              <span className="text-right text-stone-600" title={formatExactCount(row.input_tokens)}>
                {formatCompactCount(row.input_tokens)}
              </span>
              <span className="text-right text-stone-600" title={formatExactCount(row.output_tokens)}>
                {formatCompactCount(row.output_tokens)}
              </span>
              <span
                className="text-right text-stone-600"
                title={`缓存读取 ${formatExactCount(row.cache_read_tokens)}；缓存写入 ${formatExactCount(row.cache_write_tokens)}`}
              >
                {formatCompactCount(row.cache_read_tokens + row.cache_write_tokens)}
              </span>
              <span className="text-right text-stone-800">{formatCostMicros(row.cost_micros)}</span>
            </div>
          ))}
        </div>
      )}
      {hidden > 0 ? (
        <p className="border-t border-stone-100 px-3 py-2 text-[11px] text-stone-500">
          另有 {hidden} 项未显示。
        </p>
      ) : null}
    </div>
  );
}

/**
 * `standalone` renders the panel as a top-level page instead of a section
 * hanging under the account workspace's filter bar.
 */
export function UsageOverviewPanel({
  standalone = false,
  onOpenLog,
}: { standalone?: boolean; onOpenLog?: () => void } = {}) {
  const [period, setPeriod] = useState<Period>("today");
  const [customSince, setCustomSince] = useState("");
  const [customUntil, setCustomUntil] = useState("");
  const customBounds = period === "custom" ? `${customSince}|${customUntil}` : null;
  const customValid = period !== "custom" || (Boolean(customSince) && Boolean(customUntil)
    && new Date(customSince).getTime() < new Date(customUntil).getTime());
  const [dimension, setDimension] = useState<GroupDimension | null>(null);
  const [groupView, setGroupView] = useState<GroupView>("list");
  const [pricingOpen, setPricingOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [exportNotice, setExportNotice] = useState<string | null>(null);
  const [statsOpen, setStatsOpen] = useState(false);
  const [subscriptionOpen, setSubscriptionOpen] = useState(false);
  const [quota, setQuota] = useState<Awaited<ReturnType<typeof getQuotaOverview>> | null>(null);

  const query = useQuery({
    // `since` is deliberately not part of the key. The rolling presets derive it
    // from `now`, so a key carrying it changes on every render, and each
    // settling fetch renders into the next one — an unbounded request loop where
    // every request is a full session-corpus scan. Recomputing rolling windows
    // inside `queryFn` keeps their key stable; explicit bounds belong in the key.
    queryKey: ["usage-overview", period, pageSize, customBounds],
    queryFn: () => getUsageOverview(
      periodSince(period, customSince),
      1,
      pageSize,
      period === "custom" && customUntil ? new Date(customUntil).toISOString() : null,
    ),
    enabled: customValid,
    placeholderData: keepPreviousData,
    refetchInterval: refreshMs,
  });

  const overview = query.data;
  const totals = overview?.totals;
  const cacheTotal = (totals?.cache_write_tokens ?? 0) + (totals?.cache_read_tokens ?? 0);
  const tokenTotal = (totals?.input_tokens ?? 0) + (totals?.output_tokens ?? 0) + cacheTotal;
  // Every prompt token is exactly one of three things — read from the cache, written
  // into it, or sent fresh — so their sum is the denominator, with no double counting.
  // Cache writes stay in it even though they are misses: a window spent building
  // caches genuinely is a poor hit rate. Output tokens are not part of a prompt and
  // are left out entirely, which would otherwise dilute the ratio with generation.
  const promptTokens =
    (totals?.input_tokens ?? 0) +
    (totals?.cache_write_tokens ?? 0) +
    (totals?.cache_read_tokens ?? 0);
  const cacheHitRate = promptTokens > 0 ? (totals?.cache_read_tokens ?? 0) / promptTokens : null;

  const selectPeriod = (next: Period) => {
    setPeriod(next);
  };

  const activeGroup = groupDimensions.find((item) => item.key === dimension);
  const groupRows = !overview || !activeGroup ? [] : overview.groups[activeGroup.field];
  const activeSeries = !overview || !activeGroup ? [] : overview.series[activeGroup.field];

  const integrityNotes = (() => {
    if (!overview) {
      return [];
    }
    const { integrity } = overview;
    const notes = [`已扫描 ${formatExactCount(integrity.scanned_file_count)} 个会话文件`];
    if (integrity.truncated) {
      notes.push("会话文件数量超过扫描上限，以下数字不完整");
    }
    if (integrity.unpriced_request_count > 0) {
      notes.push(
        `其中 ${formatExactCount(integrity.unpriced_request_count)} 个请求的模型没有价格数据，未计入费用`,
      );
    }
    if (integrity.estimated_price_request_count > 0) {
      notes.push(
        `${formatExactCount(integrity.estimated_price_request_count)} 个请求的费用按本地价格表估算`,
      );
    }
    if (integrity.unmatchable_proxy_row_count > 0) {
      notes.push(
        `${formatExactCount(integrity.unmatchable_proxy_row_count)} 条代理记录无法与会话记录匹配，对应请求可能被重复计入`,
      );
    }
    return notes;
  })();

  useEffect(() => {
    if (!statsOpen) return;
    let active = true;
    getQuotaOverview()
      .then((value) => {
        if (active) setQuota(value);
      })
      .catch(() => {
        if (active) setQuota(null);
      });
    return () => {
      active = false;
    };
  }, [statsOpen]);

  async function handleExport() {
    if (!customValid || exporting) return;
    setExporting(true);
    setExportNotice(null);
    try {
      const csv = await exportUsageCsv(
        periodSince(period, customSince),
        period === "custom" && customUntil ? new Date(customUntil).toISOString() : null,
      );
      const blob = new Blob([csv.content], { type: "text/csv;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `usage-${period}-${new Date().toISOString().slice(0, 10)}.csv`;
      link.click();
      URL.revokeObjectURL(url);
      setExportNotice(
        csv.truncated
          ? `已导出 ${formatExactCount(csv.row_count)} 条；结果已截断，请缩小时间范围。`
          : `已导出 ${formatExactCount(csv.row_count)} 条记录。`,
      );
    } catch (error) {
      setExportNotice(errorMessage(error));
    } finally {
      setExporting(false);
    }
  }

  return (
    <div
      className={`space-y-3 px-3 py-3 ${standalone ? "" : "border-t border-stone-200/80"}`}
    >
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <p className="text-[13px] font-semibold text-stone-950">用量总览</p>
          <p className="text-[12px] text-stone-500">
            合并本机 CLI 会话记录与代理请求，同一请求只计一次
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            aria-label="查看账号额度概览"
            className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[11px] font-semibold text-stone-500 motion-control hover:text-stone-900"
            onClick={() => setStatsOpen((value) => !value)}
            type="button"
          >
            额度概览
          </button>
          <button
            aria-label="从本机 CLI 导入订阅"
            className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[11px] font-semibold text-stone-500 motion-control hover:text-stone-900"
            onClick={() => setSubscriptionOpen(true)}
            type="button"
          >
            订阅登录
          </button>
          <button
            aria-label="导出现用量为 CSV"
            className="grid h-8 w-8 place-items-center rounded-lg border border-stone-200 bg-white text-stone-500 motion-control hover:bg-stone-50 hover:text-stone-900 disabled:opacity-50"
            disabled={exporting || !customValid}
            onClick={handleExport}
            title="导出现用量为 CSV"
            type="button"
          >
            <Download aria-hidden="true" className="h-4 w-4" />
          </button>
          <button
            aria-label="配置模型价格"
            className="grid h-8 w-8 place-items-center rounded-lg border border-stone-200 bg-white text-stone-500 motion-control hover:bg-stone-50 hover:text-stone-900"
            onClick={() => setPricingOpen(true)}
            title="配置模型价格"
            type="button"
          >
            <Settings2 aria-hidden="true" className="h-4 w-4" />
          </button>
          <div className="grid grid-cols-4 gap-1 rounded-xl bg-stone-100 p-1 sm:grid-cols-8">
          {periods.map((item) => (
            <button
              className={`rounded-lg px-2 py-1 text-[11px] font-semibold motion-control ${
                period === item.key
                  ? "bg-white text-stone-950 shadow-sm"
                  : "text-stone-500 hover:text-stone-900"
              }`}
              key={item.key}
              onClick={() => selectPeriod(item.key)}
              type="button"
            >
              {item.label}
            </button>
          ))}
          </div>
        </div>
      </div>

      {period === "custom" ? (
        <div className="flex flex-wrap items-center gap-2 rounded-xl border border-stone-200 bg-white px-3 py-2 text-[12px] text-stone-600">
          <label className="flex items-center gap-2">
            从
            <input aria-label="自定义开始时间" className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[12px] outline-none focus:border-blue-400"
              onChange={(event) => setCustomSince(event.target.value)} type="datetime-local" value={customSince} />
          </label>
          <label className="flex items-center gap-2">
            到
            <input aria-label="自定义结束时间" className="rounded-lg border border-stone-200 bg-white px-2 py-1 text-[12px] outline-none focus:border-blue-400"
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
        <>
          <div className="grid gap-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-7">
            <SummaryCard
              label="请求"
              title={formatExactCount(totals?.request_count ?? 0)}
              value={formatCompactCount(totals?.request_count ?? 0)}
            />
            <SummaryCard
              label="输入 Token"
              title={formatExactCount(totals?.input_tokens ?? 0)}
              value={formatCompactCount(totals?.input_tokens ?? 0)}
            />
            <SummaryCard
              label="输出 Token"
              title={formatExactCount(totals?.output_tokens ?? 0)}
              value={formatCompactCount(totals?.output_tokens ?? 0)}
            />
            <SummaryCard
              label="缓存 Token"
              title={`写入 ${formatExactCount(totals?.cache_write_tokens ?? 0)}；读取 ${formatExactCount(totals?.cache_read_tokens ?? 0)}`}
              value={formatCompactCount(cacheTotal)}
            />
            <SummaryCard
              label="缓存命中率"
              title={
                cacheHitRate === null
                  ? "窗口内没有提示 Token，无从计算命中率"
                  : `缓存读取 ${formatExactCount(totals?.cache_read_tokens ?? 0)} ÷ 提示 ${formatExactCount(promptTokens)}（输入 + 缓存写入 + 缓存读取，不含输出）`
              }
              value={cacheHitRate === null ? "—" : `${(cacheHitRate * 100).toFixed(1)}%`}
            />
            <SummaryCard
              label="总计 Token"
              title={`${formatExactCount(tokenTotal)}（输入 + 输出 + 缓存写入 + 缓存读取）`}
              value={formatCompactCount(tokenTotal)}
            />
            <SummaryCard
              label="费用（USD）"
              title={`${((totals?.cost_micros ?? 0) / 1_000_000).toFixed(6)} USD`}
              value={formatCostMicros(totals?.cost_micros ?? 0)}
            />
          </div>

          {exportNotice ? (
            <p className="text-[11px] text-stone-500" role="status">
              {exportNotice}
            </p>
          ) : null}
          {overview?.speed && overview.speed.tps_sample_count > 0 ? (
            <p className="text-[11px] text-stone-400">
              输出速度（代理样本 {formatExactCount(overview.speed.tps_sample_count)} 条）：
              P50 {((overview.speed.tps_p50_milli ?? 0) / 1000).toFixed(1)} tok/s，
              P95 {((overview.speed.tps_p95_milli ?? 0) / 1000).toFixed(1)} tok/s；
              首字延迟 P50 {formatExactCount(overview.speed.ttft_p50_ms ?? 0)} ms
            </p>
          ) : null}
          {integrityNotes.length > 0 ? (
            <p className="text-[11px] text-stone-400">{integrityNotes.join("；")}。</p>
          ) : null}

          <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[12px] font-semibold text-stone-600">分组统计</span>
              <div className="flex gap-1 rounded-xl bg-stone-100 p-1">
                {groupDimensions.map((item) => (
                  <button
                    aria-pressed={dimension === item.key}
                    className={`rounded-lg px-2.5 py-1 text-[12px] font-semibold motion-control ${
                      dimension === item.key
                        ? "bg-white text-stone-950 shadow-sm"
                        : "text-stone-500 hover:text-stone-900"
                    }`}
                    key={item.key}
                    onClick={() => setDimension(dimension === item.key ? null : item.key)}
                    type="button"
                  >
                    {item.label}
                  </button>
                ))}
              </div>
              {activeGroup ? (
                <div className="ml-auto flex gap-1 rounded-lg bg-stone-100 p-0.5">
                  {groupViews.map(({ key, label, Icon }) => (
                    <button
                      aria-label={label}
                      aria-pressed={groupView === key}
                      className={`grid h-7 w-7 place-items-center rounded-md motion-control ${
                        groupView === key
                          ? "bg-white text-stone-950 shadow-sm"
                          : "text-stone-500 hover:text-stone-900"
                      }`}
                      key={key}
                      onClick={() => setGroupView(key)}
                      title={label}
                      type="button"
                    >
                      <Icon aria-hidden="true" className="h-3.5 w-3.5" />
                    </button>
                  ))}
                </div>
              ) : null}
            </div>
            {activeGroup && groupView === "list" ? (
              <GroupTable header={activeGroup.header} rows={groupRows} />
            ) : null}
            {activeGroup && groupView === "chart" && overview ? (
              <UsageTrendChart
                buckets={overview.series.buckets}
                dimensionLabel={activeGroup.label}
                rows={activeSeries}
                stale={query.isFetching}
                undatedRequestCount={overview.series.undated_request_count}
                unit={overview.series.unit}
              />
            ) : null}
          </div>

          {onOpenLog ? (
            <button
              className="flex w-full items-center justify-between gap-3 rounded-xl border border-stone-200 bg-white px-3 py-3 text-left motion-control hover:border-stone-300 hover:bg-stone-50"
              onClick={onOpenLog}
              type="button"
            >
              <span className="flex min-w-0 items-center gap-2">
                <ScrollText aria-hidden="true" className="h-4 w-4 shrink-0 text-stone-400" />
                <span className="min-w-0">
                  <span className="block text-[12px] font-semibold text-stone-800">请求日志</span>
                  <span className="block truncate text-[11px] text-stone-500">
                    查看每条请求的首字时间、输出速度与响应状态
                  </span>
                </span>
              </span>
              <span className="shrink-0 text-[11px] font-semibold text-stone-500">
                {formatExactCount(overview.row_count)} 条 · 前往 →
              </span>
            </button>
          ) : null}
        </>
      )}
      {statsOpen ? (
        <div className="rounded-xl border border-stone-200 bg-white p-3">
          <AccountStatsPopover overview={quota} />
        </div>
      ) : null}
      {pricingOpen ? <ModelPricingDialog open onClose={() => setPricingOpen(false)} /> : null}
      <SubscriptionLoginDialog
        onClose={() => setSubscriptionOpen(false)}
        onImported={() => setSubscriptionOpen(false)}
        open={subscriptionOpen}
      />
    </div>
  );
}
