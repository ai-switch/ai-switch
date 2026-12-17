import { execFileSync } from 'node:child_process';
import { lstatSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';
import { assertRelativePath, normalizedSha256, validateManifest } from './schema.mjs';

export const manifestPath = 'config/shared-core.json';

export class InspectionError extends Error {
  constructor(code, message, path) {
    super(message);
    this.code = code;
    this.path = path;
  }
}

export function asIssue(error, fallback = 'inspection-error') {
  return { code: error instanceof InspectionError ? error.code : fallback,
    ...(error.path === undefined ? {} : { path: error.path }), message: error.message };
}

export function repoRelative(root, absolute) {
  const path = relative(root, absolute);
  if (path === '..' || path.startsWith(`..${sep}`) || isAbsolute(path)) {
    throw new InspectionError('outside-root', 'Path resolves outside the checkout');
  }
  return path.split(sep).join('/');
}

export function inspectPath(root, path) {
  assertRelativePath(path);
  let absolute = root;
  let stats;
  try {
    for (const part of path.split('/')) {
      absolute = join(absolute, part);
      stats = lstatSync(absolute);
      if (stats.isSymbolicLink()) throw new InspectionError('linked-path', 'Managed path is a symlink or junction', path);
    }
    if (repoRelative(root, realpathSync.native(absolute)) !== path) {
      throw new InspectionError('path-mismatch', 'Path differs from its real on-disk spelling', path);
    }
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') {
      throw new InspectionError('missing-file', 'Path does not exist in the checkout', path);
    }
    throw error;
  }
  return { absolute, stats };
}

export function readRepoFile(root, path) {
  const { absolute, stats } = inspectPath(root, path);
  if (!stats.isFile()) throw new InspectionError('not-a-file', 'Expected a regular file', path);
  return readFileSync(absolute);
}

export function repoFiles(root, path) {
  const { absolute, stats } = inspectPath(root, path);
  if (stats.isFile()) return [path];
  if (!stats.isDirectory()) throw new InspectionError('invalid-file-type', 'Expected a regular file or directory', path);
  return readdirSync(absolute).sort().flatMap(name => repoFiles(root, `${path}/${name}`));
}

export function readManifest(root) {
  const raw = new TextDecoder('utf-8', { fatal: true }).decode(readRepoFile(root, manifestPath));
  try {
    return { raw, manifest: validateManifest(JSON.parse(raw)) };
  } catch (error) {
    throw new InspectionError('invalid-manifest', error.message, manifestPath);
  }
}

function git(root, args, input) {
  return execFileSync('git', args, {
    cwd: root, input, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], maxBuffer: 32 * 1024 * 1024,
    env: { ...process.env, GIT_NO_LAZY_FETCH: '1', GIT_NO_REPLACE_OBJECTS: '1' },
  });
}

function headFiles(root, head, paths) {
  if (!paths.length) return new Map();
  const input = paths.map(path => `${head}:${path}\n`).join('');
  const output = git(root, ['cat-file', '--batch'], input);
  const hashes = new Map();
  let offset = 0;
  for (const path of paths) {
    const end = output.indexOf(10, offset);
    if (end === -1) throw new Error('Incomplete git cat-file output');
    const header = output.toString('utf8', offset, end);
    offset = end + 1;
    if (header.endsWith(' missing')) continue;
    const match = /^[a-f0-9]+ blob (\d+)$/.exec(header);
    if (!match) throw new Error(`Expected a Git blob for ${path}`);
    const size = Number(match[1]);
    if (output[offset + size] !== 10) throw new Error('Invalid git cat-file frame');
    hashes.set(path, normalizedSha256(output.subarray(offset, offset + size)));
    offset += size + 1;
  }
  return hashes;
}

export function readSnapshot(root, manifest) {
  const { localRole: role } = manifest;
  const toplevel = git(root, ['rev-parse', '--show-toplevel']).toString('utf8').trimEnd();
  if (relative(root, realpathSync.native(toplevel)) !== '') {
    throw new InspectionError('not-repository-root', 'Specify a Git checkout root, not a subdirectory');
  }
  const head = git(root, ['rev-parse', '--verify', 'HEAD']).toString('ascii').trim();
  const paths = manifest.entries.map(entry => entry.paths[role]).filter(path => path !== null).sort();
  const observed = new Map();
  const issues = [];
  for (const path of paths) {
    try {
      observed.set(path, normalizedSha256(readRepoFile(root, path)));
    } catch (error) {
      issues.push({ ...asIssue(error, 'file-read-error'), path });
    }
  }
  const known = new Set(paths);
  const unexpected = new Set();
  for (const dir of manifest.coverage[role].directories) {
    try {
      for (const path of repoFiles(root, dir)) if (!known.has(path)) unexpected.add(path);
    } catch (error) {
      issues.push(asIssue(error, 'coverage-error'));
    }
  }
  for (const path of [...unexpected].sort()) {
    issues.push({ code: 'unclassified-file', path, message: 'File in a managed directory has no classification' });
  }
  const references = new Set([manifest.baselineEvidence.validation]);
  for (const { tests } of manifest.entries) {
    for (const ref of tests) if (ref.startsWith(`${role}:`)) references.add(ref.slice(role.length + 1));
  }
  for (const path of references) {
    try {
      if (!inspectPath(root, path).stats.isFile()) throw new InspectionError('not-a-file', 'Expected a regression reference file');
    } catch (error) {
      issues.push({ ...asIssue(error, 'invalid-reference'), path });
    }
  }
  const committed = headFiles(root, head, [...observed.keys()]);
  return {
    head,
    dirty: unexpected.size > 0 || observed.size !== paths.length || [...observed].some(([path, hash]) => committed.get(path) !== hash),
    files: Object.fromEntries(observed),
    issues,
  };
}
