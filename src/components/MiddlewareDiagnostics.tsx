type Row = {
  plugin_id: string;
  hook: string;
  action: string;
  allowed: boolean;
  reason: string;
};

export function MiddlewareDiagnostics({ rows }: { rows: Row[] }) {
  if (rows.length === 0) {
    return <p className="text-[12px] text-stone-400">没有中间件诊断记录。</p>;
  }
  return (
    <ul aria-label="中间件诊断" className="max-h-40 space-y-1 overflow-y-auto text-[11px]">
      {rows.map((row, index) => (
        <li className="flex justify-between gap-2 border-b border-stone-100 pb-1" key={`${row.plugin_id}-${index}`}>
          <span className="truncate">{row.plugin_id} · {row.hook}</span>
          <span className={row.allowed ? "text-stone-500" : "text-red-600"}>
            {row.action} · {row.allowed ? "允许" : row.reason}
          </span>
        </li>
      ))}
    </ul>
  );
}
