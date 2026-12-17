import { createHash } from 'node:crypto';

export const roles = ['standalone', 'plugin'];
const sha256 = /^[a-f0-9]{64}$/;
const head = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/;
const kinds = ['shared', 'host-adapter', 'pending'];
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

export function normalizedSha256(bytes) {
  return createHash('sha256').update(decoder.decode(bytes).replaceAll('\r\n', '\n')).digest('hex');
}

function requireValue(ok, problem) {
  if (!ok) throw new Error(`Invalid manifest: ${problem}`);
}

function record(value, name, required, optional = []) {
  requireValue(value && typeof value === 'object' && !Array.isArray(value), name);
  requireValue(required.every(key => Object.hasOwn(value, key))
    && Object.keys(value).every(key => required.includes(key) || optional.includes(key)), `${name} fields`);
}

function text(value, name) {
  requireValue(typeof value === 'string' && value.trim().length > 0, name);
}

function list(value, name) {
  requireValue(Array.isArray(value), name);
  return value;
}

function matches(value, pattern, name) {
  requireValue(typeof value === 'string' && pattern.test(value), name);
}

export function assertRelativePath(path) {
  const invalid = /[<>:"\\|?*\u0000-\u001f\u007f]|[. ]$|^(?:\.git|\.zcode)$|^(?:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:\.|$)/iu;
  requireValue(typeof path === 'string' && path.split('/').every(part => part && !invalid.test(part)), `unsafe path ${JSON.stringify(path)}`);
}

export const within = (path, directory) => path === directory || path.startsWith(`${directory}/`);

export function validateManifest(value) {
  record(value, 'manifest', ['version', 'localRole', 'coverage', 'entries', 'boundaries', 'baselineEvidence']);
  requireValue(value.version === 1, 'version');
  requireValue(roles.includes(value.localRole), 'localRole');
  record(value.coverage, 'coverage', roles);
  record(value.boundaries, 'boundaries', roles);
  record(value.baselineEvidence, 'baselineEvidence', [...roles, 'validation']);
  assertRelativePath(value.baselineEvidence.validation);

  const ids = new Set();
  const byRole = Object.fromEntries(roles.map(role => [role, new Map()]));
  const casing = Object.fromEntries(roles.map(role => [role, new Map()]));

  function pathFor(role, path) {
    assertRelativePath(path);
    const parts = path.split('/');
    for (let i = 1; i <= parts.length; i++) {
      const prefix = parts.slice(0, i).join('/');
      const folded = prefix.toLowerCase();
      const last = casing[role].get(folded);
      requireValue(last === undefined || last === prefix, `path casing collision: ${last} / ${prefix}`);
      casing[role].set(folded, prefix);
    }
  }

  for (const entry of list(value.entries, 'entries')) {
    record(entry, 'entry', ['id', 'kind', 'paths', 'tests'], ['sha256', 'reason', 'contract', 'nextTask']);
    matches(entry.id, /^[a-z0-9][a-z0-9:._/-]*$/, 'entry id');
    requireValue(!ids.has(entry.id), `duplicate entry ${entry.id}`);
    ids.add(entry.id);
    requireValue(kinds.includes(entry.kind), `kind of ${entry.id}`);
    record(entry.paths, `paths of ${entry.id}`, roles);
    requireValue(roles.some(role => entry.paths[role] !== null), `missing paths of ${entry.id}`);
    if (entry.kind === 'shared') matches(entry.sha256, sha256, `sha256 of ${entry.id}`);
    else {
      requireValue(!Object.hasOwn(entry, 'sha256'), `non-shared hash of ${entry.id}`);
      text(entry.reason, `reason of ${entry.id}`);
      if (entry.kind === 'host-adapter') text(entry.contract, `contract of ${entry.id}`);
      if (entry.kind === 'pending') text(entry.nextTask, `nextTask of ${entry.id}`);
    }
    for (const role of roles) {
      const path = entry.paths[role];
      if (path === null && entry.kind === 'host-adapter') continue;
      pathFor(role, path);
      requireValue(!byRole[role].has(path), `duplicate path: ${role}:${path}`);
      byRole[role].set(path, entry);
    }
    const testRoles = new Set();
    for (const ref of list(entry.tests, `tests of ${entry.id}`)) {
      text(ref, `test reference of ${entry.id}`);
      const separator = ref.indexOf(':');
      const role = ref.slice(0, separator);
      requireValue(separator > 0 && roles.includes(role), `test role of ${entry.id}`);
      pathFor(role, ref.slice(separator + 1));
      testRoles.add(role);
    }
    requireValue(roles.every(role => entry.paths[role] === null || testRoles.has(role)), `missing regression reference for ${entry.id}`);
  }

  for (const role of roles) {
    const coverage = value.coverage[role];
    record(coverage, `${role} coverage`, ['directories', 'files']);
    for (const key of ['directories', 'files']) {
      const paths = list(coverage[key], `${role} coverage ${key}`);
      requireValue(new Set(paths).size === paths.length, `duplicate ${role} coverage ${key}`);
      for (const path of paths) pathFor(role, path);
    }
    for (const path of coverage.files) requireValue(byRole[role].has(path), `unclassified coverage path ${role}:${path}`);
    for (const path of byRole[role].keys()) {
      requireValue(coverage.files.includes(path) || coverage.directories.some(dir => within(path, dir) && path !== dir), `path outside coverage: ${role}:${path}`);
    }

    const baseline = value.baselineEvidence[role];
    record(baseline, `${role} baseline`, ['head', 'dirty', 'files']);
    matches(baseline.head, head, `${role} baseline HEAD`);
    requireValue(typeof baseline.dirty === 'boolean', `${role} baseline dirty`);
    record(baseline.files, `${role} baseline files`, [...byRole[role].keys()]);
    for (const [path, entry] of byRole[role]) {
      const hash = baseline.files[path];
      matches(hash, sha256, `baseline hash of ${role}:${path}`);
      if (entry.kind === 'shared') requireValue(hash === entry.sha256, `baseline hash mismatch: ${role}:${path}`);
    }

    const rules = value.boundaries[role];
    record(rules, `${role} boundaries`, ['ts', 'rust']);
    record(rules.ts, `${role} TypeScript boundaries`, ['roots', 'forbiddenPaths', 'forbiddenPackages', 'ports']);
    record(rules.rust, `${role} Rust boundaries`, ['roots', 'forbiddenModules']);
    for (const path of [...list(rules.ts.roots, 'TypeScript roots'), ...list(rules.rust.roots, 'Rust roots')]) {
      pathFor(role, path);
      requireValue(coverage.directories.includes(path) || byRole[role].get(path)?.kind === 'shared', `unmanaged boundary root ${role}:${path}`);
    }
    for (const path of list(rules.ts.forbiddenPaths, 'forbidden paths')) pathFor(role, path);
    for (const pkg of list(rules.ts.forbiddenPackages, 'forbidden packages')) {
      matches(pkg, /^(?:@[\w.-]+\/)?[\w.-]+\*?$/, 'forbidden package');
    }
    for (const name of list(rules.rust.forbiddenModules, 'forbidden Rust modules')) {
      matches(name, /^\w+(?:::\w+)*$/, 'forbidden Rust module');
    }
    const ports = new Set();
    for (const port of list(rules.ts.ports, 'TypeScript ports')) {
      record(port, 'port', ['path', 'reason', 'contractTest']);
      pathFor(role, port.path);
      pathFor(role, port.contractTest);
      text(port.reason, 'port reason');
      const entry = byRole[role].get(port.path);
      requireValue(entry?.kind === 'host-adapter' && entry.tests.includes(`${role}:${port.contractTest}`)
        && !ports.has(port.path), `port without a classified adapter and contract test: ${port.path}`);
      ports.add(port.path);
    }
  }
  return value;
}
