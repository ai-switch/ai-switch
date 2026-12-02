import type { QuotaOverview } from "../../lib/api/types";
import { formatExactCount } from "../../lib/usageFormat";

type Props = {
  overview: QuotaOverview | null;
};

export function AccountStatsPopover({ overview }: Props) {
  if (!overview) {
    return <p className="text-[12px] text-stone-500">正在读取额度概览…</p>;
  }
  return (
    <div aria-label="账号额度概览" className="space-y-2 text-[12px]">
      <p className="text-stone-500">
        官方账号 {formatExactCount(overview.official_account_count)} 个，其中有额度数据{" "}
        {formatExactCount(overview.with_quota_count)} 个。
      </p>
      {overview.reminders.length > 0 ? (
        <ul className="space-y-1">
          {overview.reminders.map((reminder) => (
            <li className="rounded-lg bg-amber-50 px-2 py-1 text-amber-800" key={`${reminder.credential_id}-${reminder.window}`}>
              {reminder.message}
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-stone-400">没有即将续期且仍有余额的窗口。</p>
      )}
      <ul className="max-h-48 space-y-1 overflow-y-auto">
        {overview.rows.map((row) => (
          <li className="flex justify-between gap-2 border-b border-stone-100 pb-1" key={row.id}>
            <span className="truncate">{row.display_name}</span>
            <span className="shrink-0 text-stone-500">
              {row.primary_remain ?? "—"} / {row.weekly_remain ?? "—"}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}
