import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { isBuiltin } from 'node:module';
import { dirname, isAbsolute, join, resolve, win32 } from 'node:path';
import ts from 'typescript';
import { within } from './schema.mjs';
import { asIssue, InspectionError, inspectPath, readRepoFile, repoFiles, repoRelative } from './snapshot.mjs';

const sourceFile = /\.(?:[cm]?ts|tsx|[cm]?js|jsx)$/;
const localExtensions = ['.mjs', '.js', '.mts', '.ts', '.jsx', '.tsx', '.json'];
const decoder = new TextDecoder('utf-8', { fatal: true });

function localRuntimePath(root, importer, spec) {
  if (!/^\.{1,2}\/[^\\?#]+$/.test(spec)) return;
  const base = repoRelative(root, resolve(root, dirname(importer), spec));
  if (!base) return;
  const stat = path => {
    try {
      return inspectPath(root, path).stats;
    } catch (error) {
      if (error.code !== 'missing-file') throw error;
    }
  };
  const baseStat = stat(base);
  if (baseStat?.isFile()) return base;
  const withExtension = stem => localExtensions.map(ext => `${stem}${ext}`).find(path => stat(path)?.isFile());
  const sibling = withExtension(base);
  if (sibling || !baseStat?.isDirectory()) return sibling;
  if (stat(`${base}/package.json`)?.isFile()) {
    throw new InspectionError('unsupported-local-package', 'Use an explicit file import for a local package directory', base);
  }
  return withExtension(`${base}/index`);
}

function installedPath(root, path) {
  const actual = repoRelative(root, realpathSync.native(join(root, path)));
  if (!within(actual, 'node_modules') || actual.split('/').some(part => /^\.(?:git|zcode)$/i.test(part))) {
    throw new InspectionError('outside-node-modules', 'Installed dependency resolves outside node_modules', path);
  }
  return actual;
}

function tsProject(root, read) {
  // Let TypeScript resolve package metadata but never follow project paths out of the checkout.
  const inProject = absolute => {
    try {
      const path = repoRelative(root, resolve(root, absolute));
      return path.split('/').some(part => /^\.(?:git|zcode)$/i.test(part)) ? null : path;
    } catch {
      return null;
    }
  };
  const config = join(root, 'tsconfig.json');
  const host = {
    fileExists: file => inProject(file) !== null && ts.sys.fileExists(file),
    directoryExists: dir => inProject(dir) !== null && ts.sys.directoryExists(dir),
    readFile: file => {
      const path = inProject(file);
      if (path === null) return undefined;
      try {
        const actual = within(path, 'node_modules') ? installedPath(root, path) : path;
        return decoder.decode(read(path, actual));
      } catch (error) {
        if (error.code === 'missing-file') return undefined;
        throw error;
      }
    },
    getCurrentDirectory: () => root,
    useCaseSensitiveFileNames: ts.sys.useCaseSensitiveFileNames,
    readDirectory: () => [],
    onUnRecoverableConfigFileDiagnostic: diagnostic => { throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, ' ')); },
  };
  const project = ts.getParsedCommandLineOfConfigFile(config, {}, host);
  const diagnostic = project.errors.find(error => error.code !== 18003);
  if (diagnostic) throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, ' '));
  const options = { ...project.options, preserveSymlinks: true };
  const cache = ts.createModuleResolutionCache(root, path => host.useCaseSensitiveFileNames ? path : path.toLowerCase(), options);
  return (spec, file) => ts.resolveModuleName(spec, join(root, file), options, host, cache).resolvedModule;
}

function imports(source, add) {
  for (const ref of source.referencedFiles) add(ref.fileName.startsWith('.') ? ref.fileName : `./${ref.fileName}`, false);
  function visit(node) {
    let specifier;
    let runtime = true;
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      if (node.moduleSpecifier) specifier = node.moduleSpecifier;
      runtime = ts.isImportDeclaration(node) ? !node.importClause?.isTypeOnly : !node.isTypeOnly;
    } else if (ts.isExternalModuleReference(node)) {
      specifier = node.expression;
      runtime = !node.parent.isTypeOnly;
    } else if (ts.isImportTypeNode(node)) {
      specifier = ts.isLiteralTypeNode(node.argument) ? node.argument.literal : null;
      runtime = false;
    } else if (ts.isCallExpression(node) && (node.expression.kind === ts.SyntaxKind.ImportKeyword
      || (ts.isIdentifier(node.expression) && node.expression.text === 'require'))) {
      specifier = node.arguments[0] ?? null;
    }
    if (specifier !== undefined) add(specifier && ts.isStringLiteralLike(specifier) ? specifier.text : null, runtime);
    ts.forEachChild(node, visit);
  }
  visit(source);
}

function tsBoundaryIssues(root, rules, issues, read) {
  if (!rules.roots.length) return;
  const resolveModule = tsProject(root, read);
  const ports = new Set();
  for (const port of rules.ports) {
    try {
      if (!port.reason?.trim() || !inspectPath(root, port.path).stats.isFile()
        || !inspectPath(root, port.contractTest).stats.isFile()) throw new Error('Expected a port file and contract test');
      ports.add(port.path);
    } catch (error) {
      issues.push({ code: 'invalid-port', path: port.path, message: error.message });
    }
  }
  const forbidPath = path => rules.forbiddenPaths.some(dir => within(path.toLowerCase(), dir.toLowerCase()));
  const forbidPackage = name => rules.forbiddenPackages.some(pkg => pkg.endsWith('*')
    ? name.startsWith(pkg.slice(0, -1)) : name === pkg || name.startsWith(`${pkg}/`));
  const visited = new Set();

  function report(code, chain, message) {
    issues.push({ code, path: chain[0], message: `${message}: ${chain.join(' -> ')}` });
  }

  function visit(path, parents) {
    const chain = [...parents, path];
    if (forbidPath(path)) return report('forbidden-dependency', chain, 'Shared code depends on a host path');
    if (ports.has(path) || visited.has(path)) return;
    visited.add(path);
    try {
      const bytes = read(path);
      if (!sourceFile.test(path)) return;
      const source = ts.createSourceFile(path, decoder.decode(bytes), ts.ScriptTarget.Latest, true);
      if (source.parseDiagnostics.length) {
        return report('invalid-source', chain, ts.flattenDiagnosticMessageText(source.parseDiagnostics[0].messageText, ' '));
      }
      imports(source, (spec, runtime) => {
        if (spec === null) return report('unsupported-dynamic-import', chain, 'Computed module specifier');
        if (forbidPackage(spec)) return report('forbidden-dependency', [...chain, spec], 'Shared code imports a host package');
        try {
          const resolved = !isAbsolute(spec) && !win32.isAbsolute(spec) && !spec.startsWith('file:') && resolveModule(spec, path);
          const typeTarget = resolved ? repoRelative(root, resolved.resolvedFileName) : undefined;
          // Vite can load a different local file than the one TypeScript checks.
          const runtimeTarget = runtime ? localRuntimePath(root, path, spec) : undefined;
          const targets = new Set([typeTarget, runtimeTarget].filter(Boolean));
          if (!targets.size) {
            if (runtime && /^\.{1,2}\/[^\\?#]+\.css$/.test(spec)) {
              targets.add(repoRelative(root, resolve(root, dirname(path), spec)));
            } else if (isBuiltin(spec)) {
              return;
            } else {
              return report('unresolved-dependency', [...chain, spec], 'Unable to resolve module');
            }
          }
          for (const target of targets) {
            if (within(target, 'node_modules')) {
              const actual = installedPath(root, target);
              const forbidden = [target, actual].find(installed => forbidPackage(installed.split('/node_modules/').at(-1).replace(/^node_modules\//, '')));
              if (forbidden) report('forbidden-dependency', [...chain, forbidden], 'Shared code resolves to a host package');
            } else {
              visit(target, chain);
            }
          }
        } catch (error) {
          const issue = asIssue(error, 'boundary-read-error');
          report(issue.code, [...chain, issue.path ?? spec], issue.message);
        }
      });
    } catch (error) {
      const issue = asIssue(error, 'boundary-read-error');
      report(issue.code, chain, issue.message);
    }
  }

  for (const path of rules.roots.flatMap(path => repoFiles(root, path)).filter(path => sourceFile.test(path))) visit(path, []);
}

function rustTokens(text) {
  const tokens = [];
  const raw = /(?:br|cr|r)(#*)"/y;
  const quoted = /(?:b|c)?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\(?:u\{[\da-fA-F_]+\}|x[\da-fA-F]{2}|[\s\S])|[^'\\\r\n])'/uy;
  const token = /(?:r#)?[A-Za-z_][\w]*|::|[^\s]/y;
  for (let i = 0; i < text.length;) {
    if (text.startsWith('//', i)) {
      const end = text.indexOf('\n', i + 2);
      i = end === -1 ? text.length : end + 1;
    } else if (text.startsWith('/*', i)) {
      i += 2;
      for (let depth = 1; depth > 0 && i < text.length;) {
        if (text.startsWith('/*', i)) { depth++; i += 2; }
        else if (text.startsWith('*/', i)) { depth--; i += 2; }
        else i++;
      }
    } else {
      raw.lastIndex = quoted.lastIndex = token.lastIndex = i;
      const opening = raw.exec(text);
      if (opening) {
        const close = `"${opening[1]}`;
        const end = text.indexOf(close, raw.lastIndex);
        i = end === -1 ? text.length : end + close.length;
      } else if (quoted.exec(text)) {
        i = quoted.lastIndex;
      } else {
        const match = token.exec(text);
        if (match) tokens.push(match[0].replace(/^r#/, ''));
        i = match ? token.lastIndex : i + 1;
      }
    }
  }
  return tokens;
}

// This recognizes declared/imported paths, not Rust's full name-resolution graph.
function rustPaths(tokens, modulePath, add) {
  const isName = value => value !== undefined && /^[A-Za-z_][\w]*$/.test(value);
  const scope = [...modulePath];
  const moduleDepths = [];
  let depth = 0;
  let i = 0;

  function emit(parts) {
    let parents = 0;
    while (parts[parents] === 'super') parents++;
    if (parents || parts[0] === 'self') {
      if (parents <= scope.length) {
        add(['crate', ...scope.slice(0, scope.length - parents), ...parts.slice(parents || 1)].join('::'));
      }
    } else {
      add(parts.join('::'));
    }
  }

  function path(prefix, grouped) {
    if (tokens[i] === '::') i++;
    const parts = [...prefix];
    while (isName(tokens[i])) {
      const name = tokens[i++];
      if (name !== 'self' || !parts.length) parts.push(name);
      if (tokens[i] !== '::') break;
      i++;
    }
    if (grouped && tokens[i] === '{') {
      i++;
      while (i < tokens.length && tokens[i] !== '}') {
        const start = i;
        path(parts, true);
        if (tokens[i] === ',' || i === start) i++;
      }
      if (tokens[i] === '}') i++;
    } else if (parts.length && (grouped || parts.length > 1)) {
      emit(parts);
    }
    if (grouped && tokens[i] === '*') i++;
    if (grouped && tokens[i] === 'as' && isName(tokens[i + 1])) i += 2;
  }
  while (i < tokens.length) {
    const start = i;
    if (tokens[i] === 'mod' && isName(tokens[i + 1]) && tokens[i + 2] === '{') {
      scope.push(tokens[i + 1]);
      moduleDepths.push(++depth);
      i += 3;
    } else if (tokens[i] === '{') {
      depth++;
      i++;
    } else if (tokens[i] === '}') {
      if (moduleDepths.at(-1) === depth) {
        moduleDepths.pop();
        scope.pop();
      }
      depth--;
      i++;
    } else if (tokens[i] === 'use') {
      i++;
      path([], true);
    } else if (tokens[i] === 'extern' && tokens[i + 1] === 'crate' && isName(tokens[i + 2])) {
      add(tokens[i + 2]);
      i += 3;
    } else if (tokens[i] === '::' || isName(tokens[i])) {
      path([], false);
    }
    if (i === start) i++;
  }
}

export function scanBoundaries(root, rules) {
  const issues = [];
  const inputs = new Map();
  const read = (path, actual = path) => {
    const bytes = readRepoFile(root, actual);
    const observed = `${actual}:${createHash('sha256').update(bytes).digest('hex')}`;
    if (inputs.has(path) && inputs.get(path) !== observed) {
      throw new InspectionError('input-changed', 'Dependency changed during the boundary scan', path);
    }
    inputs.set(path, observed);
    return bytes;
  };
  try {
    tsBoundaryIssues(root, rules.ts, issues, read);
  } catch (error) {
    issues.push(asIssue(error, 'boundary-config-error'));
  }
  try {
    for (const path of new Set(rules.rust.roots.flatMap(path => repoFiles(root, path)))) {
      if (!path.endsWith('.rs')) continue;
      const parts = path.split('/');
      const scope = parts.slice(parts.indexOf('src') + 1);
      const file = scope.pop();
      if (file !== 'mod.rs' && (scope.length || !['lib.rs', 'main.rs'].includes(file))) scope.push(file.slice(0, -3));
      const hit = new Set();
      rustPaths(rustTokens(decoder.decode(read(path))), scope, name => {
        for (const forbidden of rules.rust.forbiddenModules) {
          if (name === forbidden || name.startsWith(`${forbidden}::`)) hit.add(forbidden);
        }
      });
      for (const module of hit) {
        issues.push({ code: 'forbidden-dependency', path, message: `${path} -> ${module}: shared Rust module references a host module` });
      }
    }
  } catch (error) {
    issues.push(asIssue(error, 'boundary-read-error'));
  }
  return { issues, inputs: Object.fromEntries(inputs) };
}

export function checkBoundaries(root, rules) {
  return scanBoundaries(root, rules).issues;
}
