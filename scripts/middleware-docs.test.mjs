import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";

const doc = readFileSync(new URL("../docs/plugins/middleware.md", import.meta.url), "utf8");
const example = JSON.parse(
  readFileSync(new URL("../examples/middleware/failure-rules.json", import.meta.url), "utf8"),
);

test("middleware doc covers the three stages and forbidden effects", () => {
  for (const stage of ["request.transform", "response.transform", "recovery.decide"]) {
    assert.ok(doc.includes(stage), `doc must describe ${stage}`);
  }
  assert.ok(doc.includes("credentials.*"));
  assert.ok(doc.includes("packages/tauri-plugin-runtime"));
});

test("example rules use only documented actions", () => {
  const allowed = new Set(["retry", "cooldown", "failover", "continue"]);
  assert.ok(example.length > 0);
  for (const rule of example) {
    assert.ok(allowed.has(rule.action), `unexpected action: ${rule.action}`);
    assert.equal(typeof rule.enabled, "boolean");
  }
});
