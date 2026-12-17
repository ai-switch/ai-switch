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

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

test("documents desktop package installation and the Web boundary", () => {
  assert.doesNotMatch(doc, /不加载插件包中的/);
  for (const file of [doc, read("../docs/plugins/provider-api.md")]) {
    for (const marker of ["桌面", "Web", "本地文件夹", "默认停用", "plugin.json", "middleware.js"]) {
      assert.ok(file.includes(marker), marker);
    }
    assert.doesNotMatch(file, /native\/Cargo.toml|host-api\.md|pnpm test:middleware-docs/);
  }
});

test("documented middleware folders contain runnable local manifests and working links", () => {
  for (const id of ["request-header", "response-transform", "retry-on-custom-error", "account-health"]) {
    const folder = `../examples/middleware/${id}/`;
    assert.ok(doc.includes(folder.slice(3)), id);
    const manifest = JSON.parse(read(folder + "plugin.json"));
    assert.equal(manifest.contributes.middleware.file, "middleware.js");
    const script = read(folder + "middleware.js");
    for (const hook of manifest.contributes.middleware.descriptor.hooks) {
      assert.ok(script.includes(`function ${hook}(`), `${id}: ${hook}`);
    }
    const instructions = read(folder + "README.md");
    assert.ok(instructions.includes("pnpm middleware:docs:test"));
    for (const [, link] of instructions.matchAll(/\]\(([^)#]+)(?:#[^)]*)?\)/g)) {
      assert.ok(read(folder + link).length, link);
    }
  }
});


test("ordinary account events document phase, grants and transactional isolation", () => {
  for (const term of ["onComplete", "account_event", "account_failure", "ctx.event_id",
    "account.read", "account.write", "state.read", "state.write", "host.state.increment",
    "host.accounts.recordSuccess", "32", "事务", "SaaS"]) {
    assert.ok(doc.includes(term), `missing account event contract: ${term}`);
  }
  assert.doesNotMatch(doc, /不提供通用 `onComplete`/);
  const provider = read("../docs/plugins/provider-api.md");
  assert.match(provider, /host\.state/);
  assert.doesNotMatch(provider, /不提供通用的跨调用状态/);
});
