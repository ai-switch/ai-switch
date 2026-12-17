import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const root = new URL('../examples/providers/', import.meta.url);
const file = name => readFileSync(new URL(name, root), 'utf8');
const json = name => JSON.parse(file(name));
const pack = id => json(`${id}/plugin.json`);

test('examples_use_public_contract_only', () => {
  for (const id of ['relay-demo', 'deepseek', 'aliyun-model-studio', 'xingchi']) {
    assert.ok(existsSync(new URL(`${id}/plugin.json`, root)), `missing local package: ${id}`);
    const pkg = pack(id);
    assert.equal(pkg.id, id);
    assert.equal(pkg.schema_version, 2);
    const def = pkg.contributes.providers[0];
    assert.equal(def.id, 'main');
    assert.equal(def.template_version, 1);
    assert.deepEqual(def.presets, pkg.contributes.provider_presets.map(p => p.id));
    for (const p of pkg.contributes.provider_presets) {
      assert.equal(p.interface_format, id === 'xingchi' ? 'openai-responses' : 'openai');
      assert.ok(def.hosts.some(h => h.hostname === new URL(p.base_url).hostname));
    }
    assert.equal(existsSync(new URL(`${id}/provider.js`, root)), id === 'deepseek' || id === 'xingchi');
    assert.ok(!existsSync(new URL(`${id}/package.json`, root)));
    assert.match(file(`${id}/README.md`), /逐账号|当前账号/);
    if (id === 'xingchi') assert.match(file(`${id}/README.md`), /2026-12-15[\s\S]*https:\/\/github\.com\/2228293026\/magpie-plugin-xingchi/);
    else if (id !== 'relay-demo') assert.match(file(`${id}/README.md`), /2026-12-14[\s\S]*https:\/\//);
  }
  const docs = file('../../docs/plugins/provider-api.md');
  for (const name of ['relay-demo', 'deepseek', 'aliyun-model-studio', 'xingchi', 'providerStep', 'response_fields', 'unknown', 'setting_choices']) assert.ok(docs.includes(name), name);
});

test('relay uses shipped drivers and Aliyun has region presets, not a billing approximation', () => {
  const relay = pack('relay-demo').contributes.providers[0];
  const fixture = json('fixtures/relay.json');
  assert.deepEqual(relay.features.find(f => f.kind === 'balance').drivers, fixture.drivers);
  assert.deepEqual(relay.features.find(f => f.kind === 'pipeline').targets, fixture.targets);
  const ali = pack('aliyun-model-studio').contributes;
  const regions = json('fixtures/aliyun-model-studio.json');
  assert.deepEqual(ali.provider_presets.map(p => p.base_url), regions.urls);
  assert.ok(ali.provider_presets.every(p => p.model_mappings.some(m => m.to === regions.model)));
  assert.ok(ali.providers[0].features.every(f => f.kind !== 'balance' && f.kind !== 'usage'));
});

test('DeepSeek rejects unavailable currencies, malformed amounts and empty responses; never adds currencies', () => {
  const source = file('deepseek/provider.js');
  const feature = pack('deepseek').contributes.providers[0].features[0];
  assert.deepEqual(feature.drivers, ['self']);
  assert.equal(feature.requests[0].origin + feature.requests[0].path, 'https://api.deepseek.com/user/balance');
  assert.equal(feature.requests[0].auth, 'api_key');
  assert.deepEqual(feature.requests[0].response_fields, ['balance_infos[].currency', 'balance_infos[].total_balance']);
  const step = event => JSON.parse(vm.runInNewContext(`${source}\nJSON.stringify(providerStep(event,ctx))`,
    { event, ctx: { handler: feature.handler } }, {timeout: 1000}));
  assert.deepEqual(step({type:'start', settings:{}}), {type:'request', template_id:'balance'});
  for (const {data, settings, expected} of json('fixtures/deepseek.json')) {
    const response = step({type:'response',template_id:'balance',data,settings});
    assert.deepEqual(response, expected);
  }
});

const xingchiBase = 'https://api.xingchiapi.com/v1';
const samples = json('fixtures/xingchi.json');
function xingchiScript(name, expression, args) {
  const path = `xingchi/${name}.js`;
  assert.ok(existsSync(new URL(path, root)), `missing script: ${path}`);
  return JSON.parse(vm.runInNewContext(`"use strict";\n${file(path)}\nJSON.stringify(${expression})`,
    structuredClone(args), { timeout: 1000, filename: path }));
}
const step = (handler, data, template_id = handler) => xingchiScript('provider', 'providerStep(event, ctx)', {
  ctx: { handler }, event: data === undefined ? { type: 'start', settings: {} }
    : { type: 'response', settings: {}, template_id, data },
});
const transform = (body, context = {}) => xingchiScript('middleware', 'onRequest(body, ctx)', {
  body, ctx: { base_url: xingchiBase, dialect: 'openai-responses', path: '/v1/responses',
    stage: 'postBridgeReminder', config: { auto_summary: true }, ...context },
});
const missing = { type: 'error', code: 'no_data' };

test('Xingchi: Responses preset, one opt-in request transform and two read-only grants', () => {
  assert.ok(existsSync(new URL('xingchi/plugin.json', root)), 'missing Xingchi manifest');
  const { providers, provider_presets: presets, middleware, provider_script } = pack('xingchi').contributes;
  assert.equal(providers.length, 1);
  assert.deepEqual(providers[0].hosts, [{ hostname: 'api.xingchiapi.com' }]);
  assert.equal(presets.length, 1);
  assert.equal(presets[0].base_url, xingchiBase);
  assert.equal(presets[0].platform, 'codex');
  assert.deepEqual(presets[0].model_mappings, []);
  assert.deepEqual(provider_script, { file: 'provider.js', api_version: 1 });
  const features = providers[0].features;
  assert.deepEqual(features.map(f => f.kind).sort(), ['balance', 'models', 'pipeline']);
  assert.ok(features.every(f => !f.enabled_by_default));
  assert.equal(middleware.file, 'middleware.js');
  const d = middleware.descriptor;
  assert.equal(d.stage, 'postBridgeReminder');
  assert.deepEqual(d.stages ?? [], []);
  assert.deepEqual(d.hooks, ['onRequest']);
  assert.deepEqual(d.capabilities, ['request.transform']);
  assert.deepEqual(d.defaults, { auto_summary: true });
  assert.deepEqual(features.find(f => f.kind === 'pipeline').targets,
    [{ lane: 'request', plugin_id: 'pack:xingchi', fields: ['auto_summary'] }]);
  assert.deepEqual(features.find(f => f.kind === 'balance').drivers, ['self']);
  for (const [kind, path] of [['balance', '/v1/usage'], ['models', '/v1/models']]) {
    const feature = features.find(f => f.kind === kind);
    assert.equal(feature.requests.length, 1);
    const [request] = feature.requests;
    assert.deepEqual([request.method, request.origin, request.path, request.auth],
      ['GET', 'https://api.xingchiapi.com', path, 'api_key']);
    assert.deepEqual(request.params ?? {}, {});
    assert.deepEqual(step(feature.handler), { type: 'request', template_id: request.id });
    assert.deepEqual(step(feature.handler, samples.wallet, 'other'), missing);
    if (kind === 'models') assert.deepEqual(request.response_fields, ['data[].id']);
  }
  assert.equal(step('other').type, 'error');
});

test('Xingchi: wallet and capped key are distinct; today uses actual cost, not a synthetic limit', () => {
  assert.deepEqual(step('wallet', samples.wallet), { type: 'done', value: {
    remaining: 23.4, account_level: true, unit: 'USD',
    notes: ['今日消费 1.25 USD · 17 次请求 · 2345 tokens', '累计消费 19.5 USD'],
  }});
  const capped = { type: 'done', value: { remaining: 0, used: 30, limit: 30, unit: 'USD',
    account_level: false, notes: ['今日消费 0 USD · 0 次请求'] } };
  assert.deepEqual(step('wallet', samples.capped), capped);
  assert.deepEqual(step('wallet', { ...samples.capped, mode: 'quota_limited', balance: 86 }), capped);
  assert.deepEqual(step('wallet', { balance: '0.00', unit: 'USD', mode: 'unrestricted' }),
    { type: 'done', value: { remaining: 0, unit: 'USD', account_level: true } });
  assert.deepEqual(step('wallet', { remaining: '8.25', unit: 'CNY', mode: 'quota_limited' }),
    { type: 'done', value: { remaining: 8.25, unit: 'CNY', account_level: false } });
});

test('Xingchi: errors, missing data and malformed amounts never turn into zero, unlimited or spending', () => {
  for (const data of [null, {}, { mode: 'unrestricted' }, { balance: 6 }, { remaining: 7, unit: 'USD\n' },
    { ...samples.wallet, isValid: false }, { ...samples.wallet, mode: 'quota_limited', remaining: null },
    { unit: 'USD', usage: { total: { cost: 32 } } }, { quota: { limit: 50, used: 22, unit: 'USD' } },
    ...[null, '', true, '0x10', '  ', 'NaN', 'Infinity', '1.3xx', [], {}].map(balance => ({ balance, unit: 'USD' }))]) {
    assert.deepEqual(step('wallet', data), missing, JSON.stringify(data));
  }
  assert.deepEqual(step('wallet', { balance: -1.5, unit: 'USD', usage: { today: { requests: -5 } } }),
    { type: 'done', value: { remaining: -1.5, unit: 'USD', account_level: true } });
});

test('Xingchi: never combines a remaining amount with a quota or spending in a different currency', () => {
  const mixed = { ...samples.wallet, ...samples.capped, unit: 'CNY' };
  assert.deepEqual(step('wallet', mixed), { type: 'done', value: {
    remaining: 0, account_level: false, unit: 'USD', used: 30, limit: 30,
  }});
  delete mixed.quota.remaining;
  assert.deepEqual(step('wallet', mixed), missing);
});

test('Xingchi: model discovery returns unique text identifiers only and never invents a fallback list', () => {
  assert.deepEqual(step('models', samples.models), { type: 'done', value: [{ id: 'gpt-fixture' }, { id: 'claude-fixture' }] });
  for (const data of [{}, { data: [] }, { data: [{ id: 'gpt-image-1' }, { id: 7 }, { id: 'a\nb' }, { id: 'x'.repeat(257) }] }]) {
    assert.deepEqual(step('models', data), missing);
  }
});

test('Xingchi: preserves tools, streaming options and existing instructions when replaying Responses', () => {
  const kept = [{ role: 'user', content: 'question' }, { type: 'function_call', call_id: 'x', arguments: '{}' },
    { type: 'function_call_output', call_id: 'x', output: 'result' }];
  const fields = { model: 'gpt-fixture', stream: true, service_tier: 'priority', tools: [{ type: 'function', name: 'lookup' }] };
  const input = [{ role: 'system', content: [{ type: 'input_text', text: 'sys' }, { text: 'next' }] },
    { role: 'developer', content: 'dev' }, ...kept];
  const output = transform({ ...fields, input, store: true, previous_response_id: 'old', instructions: 'existing',
    reasoning: { effort: 'ultra' } });
  assert.deepEqual(output, { ...fields, input: kept, store: false, instructions: 'existing\n\nsys\nnext\n\ndev',
    reasoning: { effort: 'max', summary: 'auto' } });
  assert.deepEqual(transform(output), output);
  assert.deepEqual(transform({ input: [{ role: 'system', content: 'only' }], instructions: 'keep' }),
    { store: false, instructions: 'keep', input: [{ role: 'user', content: [{ type: 'input_text', text: 'only' }] }] });
  const rich = [{ role: 'developer', content: [{ type: 'input_image', image_url: 'not-text' }, { text: 'keep' }] }];
  assert.deepEqual(transform({ input: rich }).input, rich);
  const simple = { input: 'hello', model: 'gpt-fixture', reasoning: { effort: 'high' } };
  for (const config of [{ auto_summary: false }, {}]) assert.deepEqual(transform(simple, { config }), { ...simple, store: false });
  assert.equal(transform({ ...simple, reasoning: { summary: 'detailed' } }).reasoning.summary, 'detailed');
  assert.deepEqual(transform({ ...simple, model: 'claude-fixture' }).reasoning, simple.reasoning);
});

test('Xingchi: system-only Chat after conversion needs input; do not turn an incremental request into a new one', () => {
  const bridged = { input: [], instructions: 'only' };
  const ctx = { path: '/v1/chat/completions' };
  assert.deepEqual(transform(bridged, ctx), { input: [{ role: 'user', content: [{ type: 'input_text', text: 'only' }] }], store: false });
  assert.equal(transform({ ...bridged, previous_response_id: 'existing' }, ctx), null);
  assert.equal(transform(bridged), null);
});

test('Xingchi: unrelated destinations, other formats and non-Responses bodies stay untouched', () => {
  for (const ctx of [{ base_url: xingchiBase + '/nested' }, { base_url: 'https://api.xingchiapi.com.example/v1' },
    { base_url: 'http://api.xingchiapi.com/v1' }, { base_url: 'https://proxy.example.test/v1' },
    { dialect: 'openai' }, { path: '/v1/embeddings' }, { path: '/v1/responses/compact' }]) {
    assert.equal(transform({ input: 'hello' }, ctx), null);
  }
  for (const body of [{ messages: [] }, { previous_response_id: 'only' }, { input: [] }, { input: null }, []]) {
    assert.equal(transform(body), null);
  }
  assert.deepEqual(transform({ input: 'hello' }, { path: '/chat/completions', base_url: xingchiBase + '/' }),
    { input: 'hello', store: false });
});
