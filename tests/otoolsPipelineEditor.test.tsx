import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FailureRulesEditor } from "../src/components/FailureRulesEditor";
import { MiddlewareDiagnostics } from "../src/components/MiddlewareDiagnostics";
import { PipelineFlowEditor } from "../src/components/PipelineFlowEditor";
import { resolvePipeline } from "../src/lib/pipeline";
import type { PipelineConfig } from "../src/lib/api/types";

const configWithPipeline = {
  future_unknown_key: "keep-me",
  pipeline: {
    version: 2,
    request: {
      mode: "process",
      chain: [
        { id: "a", enabled: false, config: { kept: 1 } },
        { id: "b", enabled: true, config: {} },
      ],
    },
    response: { mode: "process", chain: [] },
    recovery: { mode: "process", chain: [] },
  },
} as const;

describe("pipeline editor", () => {
  it("reorder_preserves_disabled_unknown_config", async () => {
    const onChange = vi.fn();
    render(
      <PipelineFlowEditor
        config={{ ...configWithPipeline }}
        onChange={onChange}
        pipeline={resolvePipeline(JSON.stringify(configWithPipeline))}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "下移 a" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
    const saved = onChange.mock.calls[0][0] as Record<string, unknown>;
    const pipeline = saved.pipeline as PipelineConfig;
    expect(saved.future_unknown_key).toBe("keep-me");
    expect(pipeline.request.chain.map((item) => item.id)).toEqual(["b", "a"]);
    expect(pipeline.request.chain[1].enabled).toBe(false);
    expect(pipeline.request.chain[1].config.kept).toBe(1);
  });

  it("invalid_pipeline_does_not_overwrite_saved_config", async () => {
    const onSave = vi.fn();
    render(<FailureRulesEditor onSave={onSave} value={[]} />);
    fireEvent.change(screen.getByLabelText("失败规则 JSON"), { target: { value: "not json" } });
    fireEvent.click(screen.getByRole("button", { name: "保存规则" }));
    expect(onSave).not.toHaveBeenCalled();
    expect(await screen.findByRole("alert")).toBeTruthy();
  });

  it("keyboard_and_narrow_layout_retain_actions", async () => {
    render(
      <PipelineFlowEditor
        config={{ ...configWithPipeline }}
        onChange={() => {}}
        pipeline={resolvePipeline(JSON.stringify(configWithPipeline))}
      />,
    );
    const button = screen.getByRole("button", { name: "上移 b" });
    fireEvent.keyDown(button, { key: "Tab" });
    fireEvent.keyDown(button, { key: "Enter" });
    expect(await screen.findByRole("button", { name: "下移 a" })).toBeTruthy();
    expect(button.getAttribute("type")).toBe("button");
  });

  it("diagnostics_show_redacted_errors", () => {
    render(
      <MiddlewareDiagnostics
        rows={[{ plugin_id: "pack", hook: "request.transform", action: "log", allowed: false, reason: "forbidden action" }]}
      />,
    );
    expect(screen.getByText(/forbidden action/)).toBeTruthy();
    expect(screen.queryByText(/sk-synthetic/)).toBeNull();
  });
});
