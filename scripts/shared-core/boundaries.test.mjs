import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { checkBoundaries } from './boundaries.mjs';

function fixture(t, files, ports = [], setup = () => {}) {
  const root = mkdtempSync(join(tmpdir(), 'shared-boundary-'));
  t.after(() => rmSync(root, { force: true, recursive: true }));
  const config = JSON.stringify({ compilerOptions: { baseUrl: '.', paths: { '@/*': ['src/*'] } } });
  for (const [name, text] of Object.entries({ 'tsconfig.json': config, ...files })) {
    const path = join(root, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  }
  setup(root);
  return checkBoundaries(root, {
    ts: { roots: ['src/app'], forbiddenPaths: ['src/host', 'src/saas', 'vendor/otools-plugin-sdk'], forbiddenPackages: ['otools-plugin-sdk', '@tauri-apps/api', '@tauri-apps/plugin-*'], ports },
    rust: { roots: 'native/src/services/core_runtime/mod.rs' in files ? ['native/src/services/core_runtime'] : [], forbiddenModules: ['crate::app_state', 'crate::services::web_service', 'tauri'] },
  });
}

test('follows re-exports, aliases and type imports to the forbidden host with the dependency chain', t => {
  const issues = fixture(t, {
    'src/app/view.ts': 'export type State = import("../lib/barrel").State;',
    'src/lib/barrel.ts': 'export * from "@/host/state";',
    'src/host/state.ts': 'export type State = string;',
  });
  const match = issues.find(issue => issue.code === 'forbidden-dependency');
  assert(match);
  assert.match(match.message, /src\/app\/view\.ts -> src\/lib\/barrel\.ts -> src\/host\/state\.ts/);
});

test('rejects literal dynamic SDK subpaths and computed dynamic imports', t => {
  const issues = fixture(t, {
    'src/app/view.ts': 'export const a = () => import(`@tauri-apps/plugin-dialog/window`); export const b = (name: string) => import(name);',
  });
  assert(issues.some(issue => issue.code === 'forbidden-dependency' && issue.message.includes('@tauri-apps/plugin-dialog/window')));
  assert(issues.some(issue => issue.code === 'unsupported-dynamic-import'));
});

test('rejects unresolved project dependencies rather than treating them as packages', t => {
  const issues = fixture(t, { 'src/app/view.ts': 'export { x } from "@/lib/missing";' });
  assert(issues.some(issue => issue.code === 'unresolved-dependency'));
});

test('resolves tsconfig aliases even when they shadow a Node builtin', t => {
  const issues = fixture(t, {
    'tsconfig.json': '{"compilerOptions":{"baseUrl":".","paths":{"path":["src/host/state.ts"]}}}',
    'src/app/view.ts': 'export { state } from "path";',
    'src/host/state.ts': 'export const state = 1;',
  });
  assert(issues.some(issue => issue.code === 'forbidden-dependency' && issue.message.includes('src/host/state.ts')));
});

test('checks the local runtime module when TypeScript resolves a different file', t => {
  const issues = fixture(t, {
    'src/app/view.ts': 'import "../lib/feature"; import "../lib/explicit.js"; import "../lib/folder";',
    'src/lib/feature.tsx': 'export const view = 1;',
    'src/lib/feature.js': 'import "../host/state";',
    'src/lib/explicit.ts': 'export const view = 1;',
    'src/lib/explicit.js': 'import "../host/state";',
    'src/lib/folder/index.tsx': 'export const view = 1;',
    'src/lib/folder/index.js': 'import "../../host/state";',
    'src/host/state.ts': '',
  });
  for (const path of ['src/lib/feature.js', 'src/lib/explicit.js', 'src/lib/folder/index.js']) {
    assert(issues.some(issue => issue.code === 'forbidden-dependency' && issue.message.includes(`${path} -> src/host/state.ts`)), path);
  }
});

test('resolves only existing relative stylesheets and still checks their location', t => {
  const issues = fixture(t, {
    'src/app/view.ts': 'import "./view.css"; import "./missing.css"; import "../host/host.css";',
    'src/app/view.css': 'main { display: grid; }',
    'src/host/host.css': '',
  });
  assert.deepEqual(issues.map(issue => [issue.code, issue.message.split(' -> ').at(-1)]), [
    ['missing-file', 'src/app/missing.css'],
    ['forbidden-dependency', 'src/host/host.css'],
  ]);
});

test('stops only at the declared port, and requires its contract test', t => {
  const files = {
    'src/app/view.ts': 'export { open } from "../lib/nativeUi";',
    'src/lib/nativeUi.ts': 'export { open } from "@tauri-apps/plugin-dialog";',
    'tests/host/nativeUi.test.ts': '',
  };
  const port = { path: 'src/lib/nativeUi.ts', reason: 'File dialog adapter', contractTest: 'tests/host/nativeUi.test.ts' };
  assert.deepEqual(fixture(t, files, [port]), []);
  assert(fixture(t, files).some(issue => issue.code === 'forbidden-dependency'));
  assert(fixture(t, files, [{ ...port, contractTest: 'tests/absent.test.ts' }]).some(issue => issue.code === 'invalid-port'));
});

test('resolves package metadata through pnpm junctions contained in node_modules', t => {
  const store = 'node_modules/.pnpm/fixture-view/node_modules/fixture-view';
  const issues = fixture(t, {
    'src/app/view.ts': 'export { View } from "fixture-view";',
    [`${store}/package.json`]: '{"name":"fixture-view","version":"1.0.0","types":"./api.d.ts"}',
    [`${store}/api.d.ts`]: 'export class View {}',
  }, [], root => symlinkSync(join(root, store), join(root, 'node_modules/fixture-view'), 'junction'));
  assert.deepEqual(issues, []);
});

test('does not treat a package junction into project source as an external dependency', t => {
  const issues = fixture(t, {
    'src/app/view.ts': 'export { View } from "fixture-view";',
    'src/host/package.json': '{"name":"fixture-view","version":"1.0.0","types":"./api.d.ts"}',
    'src/host/api.d.ts': 'export class View {}',
  }, [], root => {
    mkdirSync(join(root, 'node_modules'));
    symlinkSync(join(root, 'src/host'), join(root, 'node_modules/fixture-view'), 'junction');
  });
  assert(issues.some(issue => issue.code === 'linked-path' || issue.code === 'outside-node-modules'));
});

test('Rust scan ignores comments and strings, but finds grouped imports and external crate paths', t => {
  const base = {
    'src/app/empty.ts': '',
    'native/src/services/core_runtime/mod.rs': '/* use tauri; /* use crate::app_state; */ */\n// use tauri;\nconst INFO: &str = r#"use crate::services::web_service;"#;\nconst LABEL: &str = "tauri::Manager";\nfn f<\'a>(_: &\'a str) {}',
  };
  assert.deepEqual(fixture(t, base), []);
  const issues = fixture(t, {
    ...base,
    'native/src/services/core_runtime/mod.rs': base['native/src/services/core_runtime/mod.rs'] + '\nuse crate::{services::{web_service as listener}, app_state::AppState};\nfn bad() { let _ = ::tauri::VERSION; }',
  });
  for (const module of ['crate::services::web_service', 'crate::app_state', 'tauri']) {
    assert(issues.some(issue => issue.code === 'forbidden-dependency' && issue.message.includes(module)), module);
  }
});

test('checks Rust parent paths in module files and inline modules', t => {
  const core = 'native/src/services/core_runtime';
  const issues = fixture(t, {
    'src/app/empty.ts': '',
    [`${core}/mod.rs`]: 'use super::{web_service, super::app_state::AppState}; mod tasks;',
    [`${core}/tasks.rs`]: 'use super::CoreRuntime; mod inner { use super::super::super::web_service; }',
  });
  assert.deepEqual(issues.map(issue => [issue.path, issue.message.split(' -> ')[1].split(': shared')[0]]), [
    [`${core}/mod.rs`, 'crate::services::web_service'],
    [`${core}/mod.rs`, 'crate::app_state'],
    [`${core}/tasks.rs`, 'crate::services::web_service'],
  ]);
});
