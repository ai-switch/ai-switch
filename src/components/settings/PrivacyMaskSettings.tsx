import { useEffect, useState } from "react";
import { getPrivacyMaskInsights } from "../../lib/api/client";
import type { PrivacyMaskAuditRow } from "../../lib/api/types";

export function PrivacyMaskSettings() {
  const [rows, setRows] = useState<PrivacyMaskAuditRow[] | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    getPrivacyMaskInsights(50)
      .then((value) => {
        if (active) setRows(value);
      })
      .catch((error: unknown) => {
        if (active) setNotice(error instanceof Error ? error.message : String(error));
      });
    return () => {
      active = false;
    };
  }, []);

  return (
    <section aria-label="脱敏审计" className="space-y-2 rounded-2xl border border-stone-200 bg-white/82 p-4 shadow-sm">
      <h2 className="text-[15px] font-semibold text-stone-950">脱敏审计</h2>
      <p className="text-[12px] text-stone-500">
        只记录占位符与元数据，不保存原始令牌、邮箱或请求正文。
      </p>
      {notice ? (
        <p className="text-[11px] text-red-600" role="alert">
          {notice}
        </p>
      ) : null}
      {rows && rows.length === 0 ? (
        <p className="text-[12px] text-stone-400" role="status">
          窗口内没有脱敏记录。
        </p>
      ) : null}
      {rows && rows.length > 0 ? (
        <ul className="max-h-48 space-y-1 overflow-y-auto text-[11px]">
          {rows.map((row, index) => (
            <li className="flex justify-between gap-2 border-b border-stone-100 pb-1" key={`${row.placeholder}-${index}`}>
              <span className="truncate font-mono">{row.placeholder}</span>
              <span className="shrink-0 text-stone-500">
                {row.rule_kind} · {row.direction} · {row.char_length}
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
