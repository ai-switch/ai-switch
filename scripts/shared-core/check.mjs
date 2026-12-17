import { realpathSync } from 'node:fs';
import { relative, resolve, sep } from 'node:path';
import { scanBoundaries } from './boundaries.mjs';
import { asIssue, InspectionError, readManifest, readSnapshot } from './snapshot.mjs';

const emptyCounts = () => ({ shared: 0, adapters: 0, pending: 0 });

function initialResult(mode) {
  return { mode, status: 'failed', peerChecked: false, counts: emptyCounts(),
    classifications: { adapters: [], pending: [] }, issues: [], observed: {} };
}

export function failedCheck(mode, issue) {
  return { ...initialResult(mode), issues: [issue] };
}

function realRoot(input, code) {
  const assertAllowed = path => {
    if (path.split(sep).some(part => /^\.(?:git|zcode)$/i.test(part))) {
      throw new InspectionError('excluded-root', 'The checkout path is in an excluded directory');
    }
  };
  if (!input) throw new InspectionError(code, 'Missing checkout path');
  assertAllowed(resolve(input));
  let actual;
  try {
    actual = realpathSync.native(input);
  } catch (error) {
    throw new InspectionError(code, error.message);
  }
  assertAllowed(actual);
  return actual;
}

function canonical(value) {
  return JSON.stringify(value, (_key, item) => item && typeof item === 'object' && !Array.isArray(item)
    ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)) : item);
}

function contract({ localRole, ...sharedContract }) {
  return canonical(sharedContract);
}

function check(mode, { root, peer }, snapshot) {
  const result = initialResult(mode);
  const report = (issue, role) => result.issues.push({ ...issue, ...(role === undefined ? {} : { role }) });
  try {
    root = realRoot(root, 'root-missing');
    if (mode === 'pair') {
      peer = realRoot(peer, 'peer-missing');
      if (relative(root, peer) === '') throw new InspectionError('same-root', 'The two paths identify the same checkout');
    }
    const repos = [root, ...(mode === 'pair' ? [peer] : [])].map(path => ({ path, ...readManifest(path) }));
    const [{ manifest }, other] = repos;
    if (other && manifest.localRole === other.manifest.localRole) {
      throw new InspectionError('same-role', 'Pair checks require one standalone and one plugin checkout');
    }
    const adapters = manifest.entries.filter(entry => entry.kind === 'host-adapter');
    const pending = manifest.entries.filter(entry => entry.kind === 'pending');
    result.classifications = { adapters, pending };
    result.counts = {
      shared: manifest.entries.length - adapters.length - pending.length,
      adapters: adapters.length,
      pending: pending.length,
    };
    for (const repo of repos) {
      const role = repo.manifest.localRole;
      repo.before = snapshot(repo.path, repo.manifest);
      const { issues, ...observed } = repo.before;
      result.observed[role] = observed;
      for (const issue of issues) report(issue, role);
    }
    result.peerChecked = Boolean(other);
    if (other && contract(manifest) !== contract(other.manifest)) {
      report({ code: 'manifest-mismatch', message: 'The two mapping contracts or baseline records differ' });
    }
    for (const repo of repos) {
      const role = repo.manifest.localRole;
      for (const entry of repo.manifest.entries.filter(entry => entry.kind === 'shared')) {
        const path = entry.paths[role];
        const actual = repo.before.files[path];
        if (actual !== undefined && actual !== entry.sha256) {
          report({ code: 'shared-drift', entry: entry.id, path, message: 'Shared file differs from the reviewed baseline' }, role);
        }
      }
      repo.boundary = scanBoundaries(repo.path, repo.manifest.boundaries[role]);
      for (const issue of repo.boundary.issues) report(issue, role);
    }
    if (other) {
      for (const entry of manifest.entries.filter(entry => entry.kind === 'shared')) {
        const left = result.observed.standalone.files[entry.paths.standalone];
        const right = result.observed.plugin.files[entry.paths.plugin];
        if (left !== undefined && right !== undefined && left !== right) {
          report({ code: 'peer-drift', entry: entry.id, message: `${entry.paths.standalone} != ${entry.paths.plugin}` });
        }
      }
    }
    for (const repo of repos) {
      try {
        if (canonical(snapshot(repo.path, repo.manifest)) === canonical(repo.before)
          && canonical(scanBoundaries(repo.path, repo.manifest.boundaries[repo.manifest.localRole])) === canonical(repo.boundary)
          && readManifest(repo.path).raw === repo.raw) continue;
      } catch {
        // A now-unreadable input also invalidates the comparison.
      }
      report({ code: 'input-changed', message: 'HEAD, manifest, managed files or boundary inputs changed during inspection' }, repo.manifest.localRole);
    }
    if (result.issues.length === 0) result.status = mode === 'local' ? 'local-baseline-ok' : 'pair-ok';
  } catch (error) {
    report(asIssue(error));
  }
  return result;
}

export function checkLocal(options, snapshot = readSnapshot) {
  return check('local', options, snapshot);
}

export function checkPair(options, snapshot = readSnapshot) {
  return check('pair', options, snapshot);
}
