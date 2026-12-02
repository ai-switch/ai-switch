import type { PipelineConfig } from "../lib/api/types";
import { migratePipeline, writePipelineToConfig } from "../lib/pipeline";

type Props = {
  pipeline: PipelineConfig;
  config: Record<string, unknown>;
  onChange: (config: Record<string, unknown>) => void;
};

function move<T>(items: T[], from: number, to: number): T[] {
  const next = [...items];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

export function PipelineFlowEditor({ pipeline, config, onChange }: Props) {
  function apply(next: PipelineConfig) {
    const copy = { ...config };
    writePipelineToConfig(copy, migratePipeline(next));
    onChange(copy);
  }

  function toggle(index: number) {
    const chain = pipeline.request.chain.map((item, position) =>
      position === index ? { ...item, enabled: !item.enabled } : item,
    );
    apply({ ...pipeline, request: { ...pipeline.request, chain } });
  }

  function reorder(index: number, direction: -1 | 1) {
    const target = index + direction;
    if (target < 0 || target >= pipeline.request.chain.length) return;
    apply({
      ...pipeline,
      request: { ...pipeline.request, chain: move(pipeline.request.chain, index, target) },
    });
  }

  return (
    <div aria-label="流水线编辑器" className="space-y-1">
      {pipeline.request.chain.map((item, index) => (
        <div className="flex flex-wrap items-center gap-2 rounded-lg border border-stone-200 px-2 py-1" key={`${item.id}-${index}`}>
          <input
            aria-label={`启用 ${item.id}`}
            checked={item.enabled}
            onChange={() => toggle(index)}
            type="checkbox"
          />
          <span className="min-w-0 flex-1 truncate text-[12px]">{item.id}</span>
          <button
            aria-label={`上移 ${item.id}`}
            className="rounded border border-stone-200 px-2 py-0.5 text-[11px]"
            onClick={() => reorder(index, -1)}
            type="button"
          >
            上移
          </button>
          <button
            aria-label={`下移 ${item.id}`}
            className="rounded border border-stone-200 px-2 py-0.5 text-[11px]"
            onClick={() => reorder(index, 1)}
            type="button"
          >
            下移
          </button>
        </div>
      ))}
      {pipeline.request.chain.length === 0 ? (
        <p className="text-[12px] text-stone-400">当前没有 request 阶段实例。</p>
      ) : null}
    </div>
  );
}
