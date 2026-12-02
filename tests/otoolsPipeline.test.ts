import { describe, expect, it } from "vitest";
import {
  createDefaultPipeline,
  defaultFailurePolicy,
  failurePolicyFromPipeline,
  migratePipeline,
  resolvePipeline,
  writePipelineToConfig,
} from "../src/lib/pipeline";
import type { PipelineConfig } from "../src/lib/api/types";

function legacyConfig(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    request_brotli_compression: true,
    failure_policy: { retry_count: 4, cooldown_enabled: true },
    headers: { "User-Agent": "fixture", "X-Future": "keep" },
    unrelated_future_key: "keep-me",
    ...overrides,
  };
}

describe("pipeline contract", () => {
  it("legacy_config_round_trip_preserves_unknown_keys", () => {
    const config = legacyConfig();
    const pipeline = resolvePipeline(JSON.stringify(config));
    writePipelineToConfig(config, pipeline);
    expect(config.unrelated_future_key).toBe("keep-me");
    expect(config.pipeline).toBe(pipeline);
    expect(config.failure_policy).toBeDefined();
    const parsed = JSON.parse(JSON.stringify(config));
    expect(resolvePipeline(JSON.stringify(parsed)).request.chain.length)
      .toBe(pipeline.request.chain.length);
  });

  it("disabled_instances_keep_order_and_id", () => {
    const raw: PipelineConfig = {
      version: 1,
      request: {
        mode: "process",
        chain: [
          { id: "a", enabled: false, config: { x: 1 } },
          { id: "builtin.schedule.retry", enabled: true, config: { retry_count: 9 } },
          { id: "b", enabled: true, config: {} },
          { id: "a", enabled: false, config: { x: 2 } },
        ],
      },
      response: { mode: "process", chain: [] },
    };
    const migrated = migratePipeline(raw);
    const ids = migrated.request.chain.map((item) => [item.id, item.enabled]);
    expect(ids).toContainEqual(["a", false]);
    expect(ids).toContainEqual(["b", true]);
    const firstDisabled = ids.findIndex((item) => item[0] === "a" && item[1] === false);
    const firstEnabled = ids.findIndex((item) => item[0] === "b" && item[1] === true);
    expect(firstDisabled).toBeLessThan(firstEnabled);
    expect(migrated.request.chain.find((item) => item.id === "a")?.config.x).toBe(1);
    expect(migrated.recovery?.chain[0].config.retry_count).toBe(9);
  });

  it("passthrough_directions_remain_distinct", () => {
    const pipeline = resolvePipeline(JSON.stringify({
      pipeline: {
        version: 2,
        request: { mode: "passthrough", chain: [{ id: "keep", enabled: false, config: {} }] },
        response: { mode: "process", chain: [] },
        recovery: { mode: "passthrough", chain: [] },
      },
    }));
    expect(pipeline.request.mode).toBe("passthrough");
    expect(pipeline.response.mode).toBe("process");
    expect(pipeline.recovery?.mode).toBe("passthrough");
    const policy = failurePolicyFromPipeline(pipeline, defaultFailurePolicy());
    expect(policy.retry_count).toBe(0);
    expect(policy.failover_enabled).toBe(false);
  });

  it("migration_is_idempotent", () => {
    const raw: PipelineConfig = {
      version: 1,
      request: { mode: "process", chain: [] },
      response: { mode: "process", chain: [] },
    };
    const once = migratePipeline(raw);
    const twice = migratePipeline(once);
    expect(twice.version).toBe(2);
    expect(JSON.stringify(twice)).toBe(JSON.stringify(once));
  });

  it("corrupt_json_never_becomes_an_empty_saved_config", () => {
    const pipeline = resolvePipeline("not json");
    expect(pipeline.version).toBe(2);
    expect(pipeline.request.chain.length).toBe(0);
    expect(failurePolicyFromPipeline(pipeline, defaultFailurePolicy()).retry_count).toBe(2);
  });

  it("legacy_failure_switches_map_to_the_same_policy", () => {
    const pipeline = createDefaultPipeline("https://api.anthropic.com");
    const legacy: PipelineConfig = {
      version: 1,
      request: {
        mode: "process",
        chain: [
          { id: "builtin.schedule.retry", enabled: true, config: { retry_count: 3 } },
          { id: "builtin.schedule.cooldown", enabled: true, config: { seconds: 42 } },
          { id: "builtin.schedule.failover", enabled: true, config: {} },
        ],
      },
      response: { mode: "process", chain: [] },
    };
    const policy = failurePolicyFromPipeline(legacy, defaultFailurePolicy());
    expect(policy.retry_count).toBe(3);
    expect(policy.cooldown_enabled).toBe(true);
    expect(policy.cooldown_seconds).toBe(42);
    expect(policy.failover_enabled).toBe(true);
  });
});
