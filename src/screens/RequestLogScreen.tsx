import { RequestLogPanel } from "../components/accounts/RequestLogPanel";

/** Standalone request log page: per-call inspection, no aggregate statistics. */
export function RequestLogScreen() {
  return (
    <section className="space-y-3 px-1 py-1">
      <div>
        <p className="text-[11px] font-semibold uppercase tracking-wide text-stone-400">Request Log</p>
        <h1 className="mt-0.5 text-lg font-semibold text-stone-950">请求日志</h1>
        <p className="mt-1 text-[12px] text-stone-500">
          逐条查看请求的首字时间、输出速度、Token、费用与响应状态；周期汇总请到「统计」页面。
        </p>
      </div>
      <RequestLogPanel />
    </section>
  );
}
