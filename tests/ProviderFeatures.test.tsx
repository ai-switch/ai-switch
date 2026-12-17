import { I18nProvider } from "../src/lib/i18n";
import { useState } from "react";
import { fireEvent, render as renderReact, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { ProviderFeatures } from "../src/components/accounts/ProviderFeatures";
import { describeFeatures, editFeature, type FeatureRecipe } from "../src/lib/providerFeatures";
import { templateInput } from "../src/lib/providerDraft";
import type { BuiltinPluginDescriptor, PipelineConfig, RegisteredProvider } from "../src/lib/api/types";

const dual: BuiltinPluginDescriptor = {
  id: "pack:dual", name: "双向转换", lane: "both", kind: "transform", description: "转换两个方向",
  defaults: { level: 3 }, config_fields: [{ key: "level", label: "级别", kind: "number" }],
};
const retry: BuiltinPluginDescriptor = {
  id: "builtin.recovery.retry", name: "失败重试", lane: "recovery", kind: "schedule", description: "失败后重试",
  defaults: { retry_count: 2, retry_interval_ms: 200 }, config_fields: [
    { key: "retry_count", label: "额外重试次数", kind: "number" },
    { key: "retry_interval_ms", label: "重试间隔", kind: "number" },
    { key: "max_retry_elapsed_seconds", label: "总时限", kind: "number" },
  ],
};
const recipe: FeatureRecipe = {
  id: "convert", label: "协议互转", help: "收发双向转换", targets: [
    { lane: "request", plugin_id: dual.id, fields: ["level"] },
    { lane: "response", plugin_id: dual.id, fields: [] },
  ],
};
const provider: RegisteredProvider = {
  id: "dual:main", label: "Dual", available: true, kind: "api", pack_id: "dual", hosts: [], presets: [], template_version: 1,
  features: [{ ...recipe, kind: "pipeline", enabled_by_default: false },
    { id: "wallet", kind: "balance", drivers: ["new_api"], recommended: "new_api", enabled_by_default: false }],
};
function fixture(): PipelineConfig {
  return {
    version: 2, catalog_revision: 1,
    request: { mode: "process", chain: [{ id: "pack:gone", enabled: true, config: { keep: 1 } }] },
    response: { mode: "process", chain: [{ id: dual.id, enabled: false, config: { private_field: 42 } }] },
    recovery: { mode: "process", chain: [{ id: retry.id, enabled: true, config: { rules: [{ id: "custom" }], retry_count: 4 } }] },
  };
}
function Harness() {
  const [pipeline, setPipeline] = useState(fixture);
  return <><ProviderFeatures catalog={[dual, retry]} pipeline={pipeline} onChange={setPipeline} provider={provider} />
    <output data-testid="saved">{JSON.stringify(pipeline)}</output></>;
}
const saved = (): PipelineConfig => JSON.parse(screen.getByTestId("saved").textContent!);

describe("per-account feature projection", () => {
  it("writes the supported basic field types into one pipeline instance", async () => {
    const descriptor: BuiltinPluginDescriptor = {
      ...dual, id: "pack:options", name: "适配", lane: "request", config_fields: [
        { key: "enabled", label: "选项", kind: "bool" },
        { key: "policy", label: "策略", kind: "select" },
        { key: "count", label: "次数", kind: "number", min: 1, max: 8 },
        { key: "note", label: "备注", kind: "textarea" },
        { key: "agent", label: "标识", kind: "userAgent" },
        { key: "headers", label: "请求头", kind: "headers" },
      ],
    };
    function Options() {
      const [pipeline, setPipeline] = useState(fixture);
      return <><ProviderFeatures pipeline={pipeline} catalog={[descriptor]} onChange={setPipeline} />
        <output data-testid="saved">{JSON.stringify(pipeline)}</output></>;
    }
    render(<Options />);
    await userEvent.click(screen.getByRole("switch", { name: /适配/ }));
    await userEvent.click(screen.getByLabelText("适配 选项"));
    await userEvent.selectOptions(screen.getByLabelText("适配 策略"), "off");
    const count = screen.getByLabelText("适配 次数");
    expect(count).toHaveAttribute("min", "1");
    expect(count).toHaveAttribute("max", "8");
    fireEvent.change(count, { target: { value: "6" } });
    fireEvent.change(screen.getByLabelText("适配 备注"), { target: { value: "a\nb" } });
    fireEvent.change(screen.getByLabelText("适配 标识"), { target: { value: "Example" } });
    await userEvent.click(screen.getByRole("button", { name: "添加请求头" }));
    fireEvent.change(screen.getByLabelText("适配 请求头 1 名称"), { target: { value: "X-Example" } });
    expect(saved().request.chain[1].config).toMatchObject({ enabled: true, policy: "off", count: 6,
      note: "a\nb", agent: "Example", headers: [{ name: "X-Example", operation: "fill" }] });
  });
  it("never displays a new V2 default as enabled on an existing pipeline item", async () => {
    const descriptor: BuiltinPluginDescriptor = { ...dual, lane: "request", defaults: { rewrite: true },
      config_fields: [{ key: "rewrite", kind: "bool", label: "改写", default: true }] };
    const p = fixture();
    p.request.chain = [{ id: dual.id, enabled: true, config: { level: 2 } }];
    p.response.chain = [];
    const owner: RegisteredProvider = { ...provider, features: [{ ...recipe, kind: "pipeline", enabled_by_default: false,
      targets: [{ lane: "request", plugin_id: dual.id, fields: ["rewrite"] }] }] };
    render(<ProviderFeatures pipeline={p} catalog={[descriptor]} provider={owner} onChange={() => {}} />);
    expect(screen.getByLabelText("双向转换 改写")).not.toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "高级模式" }));
    await userEvent.click(screen.getByRole("button", { name: "配置 双向转换" }));
    expect(screen.getByLabelText("双向转换 改写")).not.toBeChecked();
    expect(p.request.chain[0].config).toEqual({ level: 2 });
  });
  it("copies V2 defaults when adding a new direction, not when re-enabling an old one", async () => {
    const descriptor = { ...dual, defaults: { level: 4, rewrite: true } };
    function Editor() {
      const [pipeline, setPipeline] = useState(fixture);
      return <><ProviderFeatures pipeline={pipeline} catalog={[descriptor]} provider={provider} onChange={setPipeline} />
        <output data-testid="saved">{JSON.stringify(pipeline)}</output></>;
    }
    render(<Editor />);
    await userEvent.click(screen.getByRole("button", { name: "高级模式" }));
    await userEvent.click(screen.getByRole("button", { name: "添加中间件" }));
    await userEvent.click(screen.getByRole("button", { name: "添加 双向转换" }));
    expect(saved().request.chain.at(-1)?.config).toEqual(descriptor.defaults);
    await userEvent.click(screen.getByRole("button", { name: "普通模式" }));
    await userEvent.click(screen.getByRole("switch", { name: /协议互转/ }));
    expect(saved().response.chain[0]).toEqual({ id: dual.id, enabled: true, config: { private_field: 42 } });
  });
  it("two_lanes_one_switch", async () => {
    render(<Harness />);
    expect(screen.queryByRole("tab", { name: "请求方向" })).toBeNull();
    expect(screen.getAllByRole("switch", { name: /协议互转/ })).toHaveLength(1);
    expect(screen.queryByRole("switch", { name: /双向转换/ })).toBeNull();
    expect(screen.getByRole("switch", { name: /pack:gone/ })).toBeDisabled();
    const toggle = screen.getByRole("switch", { name: /协议互转/ });
    for (let n = 0; n < 3; n++) await userEvent.click(toggle);
    const after = saved();
    expect(after.request.chain.map(p => p.id)).toEqual(["pack:gone", dual.id]);
    expect(after.request.chain[1].config.level).toBe(3);
    expect(after.response.chain).toEqual([{ id: dual.id, enabled: true, config: { private_field: 42 } }]);
    expect(after.recovery).toEqual(fixture().recovery);
  });
  it("basic_advanced_basic_roundtrip", async () => {
    render(<Harness />);
    expect(screen.getByText("失败重试与换号")).toBeVisible();
    expect(screen.queryByLabelText("失败重试 总时限")).toBeNull();
    fireEvent.change(screen.getByLabelText("失败重试 额外重试次数"), { target: { value: "6" } });
    await userEvent.click(screen.getByRole("button", { name: "高级模式" }));
    await userEvent.click(screen.getByRole("tab", { name: "响应与异常" }));
    await userEvent.click(screen.getByRole("button", { name: "配置 失败重试" }));
    expect(screen.getByLabelText("失败重试 额外重试次数")).toHaveValue(6);
    fireEvent.change(screen.getByLabelText("失败重试 总时限"), { target: { value: "44" } });
    await userEvent.click(screen.getByRole("button", { name: "普通模式" }));
    await userEvent.click(screen.getByRole("switch", { name: /失败重试/ }));
    await userEvent.click(screen.getByRole("switch", { name: /失败重试/ }));
    expect(saved().recovery?.chain[0].config).toEqual({ rules: [{ id: "custom" }], retry_count: 6, max_retry_elapsed_seconds: 44 });
    expect(saved().request).toEqual(fixture().request);
    expect(saved().response).toEqual(fixture().response);
  });
  it("reports partial, bypassed, missing and overlapping targets without touching other lanes", () => {
    const p = fixture();
    p.response.chain[0].enabled = true;
    const [view] = describeFeatures(p, [dual], [recipe]);
    expect(view.state).toBe("mixed");
    const both = editFeature(p, view, { enabled: true });
    const edited = editFeature(both, view, { lane: "request", plugin_id: dual.id, field: "level", value: 9 });
    expect(edited.response).toBe(p.response);
    expect(edited.recovery).toBe(p.recovery);
    expect(edited.request.chain[1].config.level).toBe(9);
    expect(dual.defaults?.level).toBe(3);
    expect(describeFeatures(p, [], [recipe])[0].state).toBe("unavailable");
    const conflicts = describeFeatures(p, [dual], [recipe, { ...recipe, id: "other" }]);
    expect(conflicts.every(v => v.conflict && v.state === "unavailable")).toBe(true);
    expect(editFeature(p, conflicts[0], { enabled: true })).toBe(p);
    p.request.mode = "passthrough";
    const [blocked] = describeFeatures(p, [dual], [recipe]);
    expect(blocked.state).toBe("bypassed");
    expect(editFeature(p, blocked, { enabled: true })).toBe(p);
  });
  it("copies only recommended processing on creation, opt-in for existing accounts", () => {
    const p: RegisteredProvider = { ...provider, features: [...provider.features, {
      id: "compat", kind: "pipeline", enabled_by_default: true,
      targets: [{ lane: "request", plugin_id: "builtin.request.customToolCompat", fields: [] }],
    }] };
    expect(templateInput(p, "https://example.test", false).changes).toEqual([{ id: "compat", enabled: true }]);
    expect(templateInput(p, "https://example.test", false, "old").changes).toEqual([]);
    expect(templateInput(p, "https://example.test", true, "old", ["convert"]).changes).toEqual([{ id: "convert", enabled: true }]);
  });
});

// Standalone defaults to English outside its host. Run these OT scenarios in their declared locale.
function render(ui: React.ReactElement) {
  return renderReact(ui, { wrapper: ({ children }) => <I18nProvider initialLanguage="zh-CN">{children}</I18nProvider> });
}
