import assert from 'node:assert/strict';
import { test } from 'node:test';
import { normalizedSha256, validateManifest } from './schema.mjs';

function manifest() {
  const roles = ['standalone', 'plugin'];
  return {
    version: 1,
    localRole: 'standalone',
    coverage: Object.fromEntries(roles.map(role => [role, { directories: ['src'], files: [] }])),
    entries: [{
      id: 'view', kind: 'shared', paths: { standalone: 'src/View.ts', plugin: 'src/View.ts' },
      sha256: 'a'.repeat(64), tests: ['standalone:tests/view.test.ts', 'plugin:tests/view.test.ts'],
    }],
    boundaries: Object.fromEntries(roles.map(role => [role, {
      ts: { roots: ['src'], forbiddenPaths: ['src/host'], forbiddenPackages: ['@tauri-apps/api'], ports: [] },
      rust: { roots: [], forbiddenModules: [] },
    }])),
    baselineEvidence: {
      ...Object.fromEntries(roles.map(role => [role, { head: 'a'.repeat(40), dirty: false, files: { 'src/View.ts': 'a'.repeat(64) } }])),
      validation: 'README.md',
    },
  };
}

test('accepts an explicitly classified versioned mapping', () => {
  const value = manifest();
  assert.deepEqual(validateManifest(value), value);
});

for (const [name, mutate] of [
  ['unknown version', value => { value.version = 2; }],
  ['missing role', value => { delete value.localRole; }],
  ['missing peer side of a shared entry', value => { value.entries[0].paths.plugin = null; }],
  ['invalid expected hash', value => { value.entries[0].sha256 = 'not-a-hash'; }],
  ['inconsistent recorded baseline', value => { value.baselineEvidence.plugin.files['src/View.ts'] = 'c'.repeat(64); }],
  ['duplicate entry ID', value => { value.entries.push({ ...value.entries[0] }); }],
  ['case-folded directory collision', value => {
    value.entries.push({ ...value.entries[0], id: 'other', paths: { standalone: 'Src/Other.ts', plugin: 'src/Other.ts' } });
  }],
  ['adapter missing data about its boundary', value => {
    const entry = value.entries[0]; entry.kind = 'host-adapter'; delete entry.sha256;
  }],
  ['pending entry missing follow-up', value => {
    const entry = value.entries[0]; entry.kind = 'pending'; entry.reason = 'Different host contracts'; delete entry.sha256;
  }],
  ['adapter masquerading as an unchecked port', value => {
    value.boundaries.standalone.ts.ports.push({ path: 'src/View.ts', reason: 'fake port', contractTest: 'tests/view.test.ts' });
  }],
]) {
  test(`rejects ${name}`, () => {
    const value = manifest();
    mutate(value);
    assert.throws(() => validateManifest(value));
  });
}

for (const invalid of ['../peer.rs', 'src/../peer.rs', 'D:/peer.rs', '//host/share/x', 'src\\View.ts', 'src//View.ts', 'src/.ZcOdE/key', 'src/.gIt/config', 'src/NUL.ts']) {
  test(`rejects unmappable path ${invalid}`, () => {
    const value = manifest();
    value.entries[0].paths.plugin = invalid;
    assert.throws(() => validateManifest(value), /path|coverage/i);
  });
}

test('normalizes only CRLF, never trailing spaces, final newlines, BOMs or bare CR', () => {
  const hash = text => normalizedSha256(Buffer.from(text));
  assert.equal(hash('a\r\nb\r\n'), hash('a\nb\n'));
  assert.notEqual(hash('a \n'), hash('a\n'));
  assert.notEqual(hash('a'), hash('a\n'));
  assert.notEqual(hash('\uFEFFa\n'), hash('a\n'));
  assert.notEqual(hash('a\r'), hash('a\n'));
  assert.throws(() => normalizedSha256(Buffer.from([0xff])));
});
