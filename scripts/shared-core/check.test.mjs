import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkLocal, checkPair } from './check.mjs';
import { readSnapshot } from './snapshot.mjs';

const roles = ['standalone', 'plugin'];
const paths = { standalone: 'desktop/src/core/mod.rs', plugin: 'native/src/core/mod.rs' };
const content = 'pub const VALUE: u8 = 1;\n';
const digest = text => createHash('sha256').update(text).digest('hex');
const config = 'config/shared-core.json';

function put(root, path, text) {
  const file = join(root, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
}

function git(root, ...args) {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true }).trim();
}

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'shared pair '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const roots = Object.fromEntries(roles.map(role => [role, join(dir, role)]));
  const manifest = { version: 1, coverage: {}, entries: [], boundaries: {}, baselineEvidence: { validation: 'README.md' } };
  for (const role of roles) {
    const root = roots[role];
    put(root, paths[role], role === 'plugin' ? content.replaceAll('\n', '\r\n') : content);
    put(root, 'tests/core.rs', '');
    put(root, 'README.md', 'fixture\n');
    git(root, 'init', '-q');
    git(root, '-c', 'core.autocrlf=false', 'add', '--', paths[role], 'tests/core.rs', 'README.md');
    git(root, '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', '-c', 'commit.gpgsign=false', 'commit', '-qm', 'fixture');
    manifest.coverage[role] = { directories: [dirname(paths[role]).replaceAll('\\', '/')], files: [] };
    manifest.boundaries[role] = { ts: { roots: [], forbiddenPaths: [], forbiddenPackages: [], ports: [] }, rust: { roots: [], forbiddenModules: [] } };
    manifest.baselineEvidence[role] = { head: git(root, 'rev-parse', 'HEAD'), dirty: false, files: { [paths[role]]: digest(content) } };
  }
  manifest.entries.push({ id: 'core', kind: 'shared', paths, sha256: digest(content), tests: roles.map(role => `${role}:tests/core.rs`) });
  for (const role of roles) put(roots[role], config, JSON.stringify({ ...manifest, localRole: role }));
  return { root: roots.standalone, peer: roots.plugin, dir };
}

const has = (result, code) => result.issues.some(issue => issue.code === code);

function updateConfig(root, edit) {
  const value = JSON.parse(readFileSync(join(root, config), 'utf8'));
  edit(value);
  put(root, config, JSON.stringify(value));
}

test('compares native paths in both directions and distinguishes a local baseline from the pair', async t => {
  const { root, peer } = fixture(t);
  const local = await checkLocal({ root });
  assert.equal(local.status, 'local-baseline-ok', JSON.stringify(local.issues));
  assert.equal(local.peerChecked, false);
  assert.equal(local.observed.standalone.dirty, false);
  for (const [first, second] of [[root, peer], [peer, root]]) {
    const pair = await checkPair({ root: first, peer: second });
    assert.equal(pair.status, 'pair-ok', JSON.stringify(pair.issues));
    assert.equal(pair.peerChecked, true);
    assert.equal(pair.counts.shared, 1);
    assert.equal(pair.observed.plugin.dirty, false);
  }
});

test('reports host adapters and pending entries separately without requiring identical content', async t => {
  const { root, peer } = fixture(t);
  const entries = [
    { id: 'host', kind: 'host-adapter', reason: 'Native host-specific code', contract: 'Fixture API', paths: { standalone: 'host.rs', plugin: 'host.rs' } },
    { id: 'feature', kind: 'pending', reason: 'Equivalent behavior not verified', nextTask: 'Compare both flows', paths: { standalone: 'feature.rs', plugin: 'feature.rs' } },
  ];
  for (const [role, directory] of [['standalone', root], ['plugin', peer]]) {
    for (const entry of entries) put(directory, entry.paths[role], role);
    updateConfig(directory, value => {
      for (const entry of entries) {
        value.entries.push({ ...entry, tests: roles.map(name => `${name}:tests/core.rs`) });
        for (const name of roles) {
          value.coverage[name].files.push(entry.paths[name]);
          value.baselineEvidence[name].files[entry.paths[name]] = digest(name);
        }
      }
    });
  }
  const pair = await checkPair({ root, peer });
  assert.equal(pair.status, 'pair-ok', JSON.stringify(pair.issues));
  assert.deepEqual(pair.counts, { shared: 1, adapters: 1, pending: 1 });
  assert.deepEqual(pair.classifications.adapters.map(entry => entry.id), ['host']);
  assert.deepEqual(pair.classifications.pending.map(entry => entry.id), ['feature']);
});

test('detects working-tree drift even with an unchanged HEAD, without repairing either repo', async t => {
  const { root, peer } = fixture(t);
  const changed = 'pub const VALUE: u8 = 2;\n';
  put(peer, paths.plugin, changed);
  const pair = await checkPair({ root, peer });
  assert.equal(pair.status, 'failed');
  assert(has(pair, 'shared-drift'));
  assert(has(pair, 'peer-drift'));
  assert.equal(pair.observed.plugin.dirty, true);
  assert.equal(readFileSync(join(peer, paths.plugin), 'utf8'), changed);
});

test('does not let a unilateral rebaseline establish pair parity', async t => {
  const { root, peer } = fixture(t);
  const changed = content + '\n';
  put(root, paths.standalone, changed);
  updateConfig(root, value => {
    value.entries[0].sha256 = digest(changed);
    for (const role of roles) value.baselineEvidence[role].files[paths[role]] = digest(changed);
  });
  assert.equal((await checkLocal({ root })).status, 'local-baseline-ok');
  const pair = await checkPair({ root, peer });
  assert.equal(pair.status, 'failed');
  assert(has(pair, 'manifest-mismatch'));
});

test('requires a distinct peer of the opposite role', async t => {
  const { root, peer, dir } = fixture(t);
  const missing = await checkPair({ root, peer: join(dir, 'absent') });
  assert.equal(missing.status, 'failed');
  assert.equal(missing.peerChecked, false);
  assert(has(missing, 'peer-missing'));
  assert(has(await checkPair({ root, peer: join(root, '.') }), 'same-root'));
  updateConfig(peer, value => { value.localRole = 'standalone'; });
  assert(has(await checkPair({ root, peer }), 'same-role'));
});

test('refuses missing and unclassified files within managed coverage', async t => {
  const { root } = fixture(t);
  put(root, 'desktop/src/core/unclassified.rs', '');
  assert(has(await checkLocal({ root }), 'unclassified-file'));
  rmSync(join(root, 'desktop/src/core/unclassified.rs'));
  rmSync(join(root, paths.standalone));
  assert(has(await checkLocal({ root }), 'missing-file'));
});

test('rejects linked directories and does not treat a linked peer alias as a second checkout', async t => {
  const { root, peer, dir } = fixture(t);
  symlinkSync(root, join(dir, 'alias'), 'junction');
  assert(has(await checkPair({ root, peer: join(dir, 'alias') }), 'same-root'));
  symlinkSync(join(peer, 'native/src/core'), join(root, 'desktop/src/core/linked'), 'junction');
  assert(has(await checkLocal({ root }), 'linked-path'));
});

test('invalidates evidence when an input changes during inspection', async t => {
  const { root } = fixture(t);
  let reads = 0;
  const local = await checkLocal({ root }, (directory, manifest) => {
    if (++reads === 2) put(root, paths.standalone, content + '\n');
    return readSnapshot(directory, manifest);
  });
  assert.equal(local.status, 'failed');
  assert(has(local, 'input-changed'));
});

test('rejects excluded checkout paths before reading their manifest', async t => {
  const { root, dir } = fixture(t);
  const excluded = join(dir, '.ZcOdE', 'checkout');
  put(excluded, config, 'invalid manifest');
  const alias = join(dir, 'other-checkout');
  symlinkSync(excluded, alias, 'junction');
  for (const result of [await checkLocal({ root: excluded }), await checkPair({ root, peer: alias })]) {
    assert.equal(result.status, 'failed');
    assert(has(result, 'excluded-root'));
    assert(!has(result, 'invalid-manifest'));
  }
});

for (const [file, updated] of [
  ['src/lib/value.ts', 'export const value = 2;'],
  ['tsconfig.json', '{"compilerOptions":{"strict":true}}'],
]) {
  test(`invalidates a boundary result when ${file} changes during inspection`, async t => {
    const { root } = fixture(t);
    const view = 'export { value } from "../lib/value";';
    put(root, 'src/app/view.ts', view);
    put(root, 'src/lib/value.ts', 'export const value = 1;');
    put(root, 'tsconfig.json', '{}');
    updateConfig(root, manifest => {
      const inputs = { standalone: 'src/app/view.ts', plugin: 'src/app/view.ts' };
      manifest.entries.push({ id: 'view', kind: 'shared', paths: inputs, sha256: digest(view), tests: roles.map(role => `${role}:tests/core.rs`) });
      for (const role of roles) {
        manifest.coverage[role].files.push(inputs[role]);
        manifest.baselineEvidence[role].files[inputs[role]] = digest(view);
        manifest.boundaries[role].ts.roots.push(inputs[role]);
      }
    });
    let reads = 0;
    const result = await checkLocal({ root }, (directory, manifest) => {
      if (++reads === 2) put(directory, file, updated);
      return readSnapshot(directory, manifest);
    });
    assert.equal(result.status, 'failed');
    assert(has(result, 'input-changed'));
  });
}

test('CLI produces only JSON in JSON mode and rejects missing peer and unknown options', t => {
  const { root, peer } = fixture(t);
  const cli = fileURLToPath(new URL('./cli.mjs', import.meta.url));
  const run = (...args) => spawnSync(process.execPath, [cli, '--root', root, '--format', 'json', ...args], { encoding: 'utf8' });
  const paired = run('--mode', 'pair', '--peer', peer);
  assert.equal(paired.status, 0, paired.stderr || paired.stdout);
  assert.equal(JSON.parse(paired.stdout).status, 'pair-ok');
  const badValue = spawnSync(process.execPath, [cli, '--mode', 'pair', '--root', root, '--peer', '', '--format', 'json'], { encoding: 'utf8' });
  assert.equal(badValue.status, 1);
  assert.equal(JSON.parse(badValue.stdout).status, 'failed');
  for (const args of [['--mode', 'pair'], ['--mode', 'local', '--peer', peer], ['--mode', 'local', '--fix']]) {
    const failed = run(...args);
    assert.equal(failed.status, 1, JSON.stringify(args));
    assert.equal(JSON.parse(failed.stdout).status, 'failed');
  }
});
