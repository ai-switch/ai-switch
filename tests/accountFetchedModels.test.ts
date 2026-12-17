import { describe, expect, it } from "vitest";
import {
  normalizeFetchedModels,
  modelsFromProviderOutput,
  parseFetchedModelsFromConfig,
  writeFetchedModelsToConfig,
} from "../src/lib/accountFetchedModels";

describe("accountFetchedModels", () => {
  it("adapts a provider models result to the existing model preview shape", () => {
    expect(modelsFromProviderOutput({ kind: "models", value: [
      { id: " model-a ", owned_by: " vendor ", supports_1m: true },
      { id: "" },
    ] })).toEqual([{ id: "model-a", owned_by: "vendor", supports_1m: true }]);
    expect(modelsFromProviderOutput({ kind: "usage", value: { metric: "billing" } })).toEqual([]);
  });

  it("parses valid models and ignores invalid cached entries", () => {
    const models = parseFetchedModelsFromConfig(
      JSON.stringify({
        fetched_models: [
          { id: " gpt-5 ", owned_by: " openai ", supports_1m: true },
          { id: "" },
          null,
        ],
      }),
    );

    expect(models).toEqual([
      { id: "gpt-5", owned_by: "openai", supports_1m: true },
    ]);
  });

  it("returns an empty list for missing or malformed cache data", () => {
    expect(parseFetchedModelsFromConfig("not-json")).toEqual([]);
    expect(parseFetchedModelsFromConfig(JSON.stringify({ fetched_models: {} }))).toEqual([]);
    expect(normalizeFetchedModels(undefined)).toEqual([]);
  });

  it("replaces fetched models while preserving unrelated config fields", () => {
    expect(
      writeFetchedModelsToConfig(
        { base_url: "https://api.example.com/v1", model_mappings: [] },
        [{ id: " gpt-5 ", owned_by: " openai " }],
      ),
    ).toEqual({
      base_url: "https://api.example.com/v1",
      model_mappings: [],
      fetched_models: [{ id: "gpt-5", owned_by: "openai" }],
    });
  });
});
