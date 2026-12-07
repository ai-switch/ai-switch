import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import * as ts from "typescript";
import { describe, expect, it } from "vitest";

type ModuleDependency = {
  specifier: string;
  importedNames: string[];
};

function dependenciesOf(relativePath: string): ModuleDependency[] {
  const fullPath = resolve(process.cwd(), relativePath);
  const source = readFileSync(fullPath, "utf8");
  const sourceFile = ts.createSourceFile(
    fullPath,
    source,
    ts.ScriptTarget.Latest,
    true,
    relativePath.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const dependencies: ModuleDependency[] = [];

  function record(specifier: ts.Expression, importedNames: string[] = []) {
    if (ts.isStringLiteral(specifier)) {
      dependencies.push({ specifier: specifier.text, importedNames });
    }
  }

  function visit(node: ts.Node) {
    if (ts.isImportDeclaration(node)) {
      const names: string[] = [];
      const clause = node.importClause;
      if (clause?.name) names.push(clause.name.text);
      if (clause?.namedBindings && ts.isNamedImports(clause.namedBindings)) {
        names.push(...clause.namedBindings.elements.map((element) => element.name.text));
      }
      record(node.moduleSpecifier, names);
    } else if (ts.isExportDeclaration(node) && node.moduleSpecifier) {
      record(node.moduleSpecifier);
    } else if (
      ts.isCallExpression(node) &&
      node.expression.kind === ts.SyntaxKind.ImportKeyword &&
      node.arguments.length === 1
    ) {
      record(node.arguments[0]);
    } else if (
      ts.isCallExpression(node) &&
      ts.isIdentifier(node.expression) &&
      node.expression.text === "require" &&
      node.arguments.length === 1
    ) {
      record(node.arguments[0]);
    }

    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return dependencies;
}

function isSaasDependency(specifier: string) {
  return specifier.split("\\").join("/").split("/").includes("saas");
}

function sourceFilesUnder(relativeDirectory: string): string[] {
  const absoluteDirectory = resolve(process.cwd(), relativeDirectory);
  return readdirSync(absoluteDirectory, { withFileTypes: true }).flatMap((entry) => {
    const relativePath = `${relativeDirectory}/${entry.name}`;
    if (entry.isDirectory()) return sourceFilesUnder(relativePath);
    return /\.tsx?$/.test(entry.name) ? [relativePath] : [];
  });
}

describe("feature module boundaries", () => {
  it("keeps the generic layout and settings screens independent from SaaS modules", () => {
    const genericModules = [
      ...sourceFilesUnder("src/app"),
      "src/components/layout/AppLayout.tsx",
      "src/screens/SettingsScreen.tsx",
      "src/components/settings/plugin-management-settings.tsx",
    ];

    for (const modulePath of genericModules) {
      expect(dependenciesOf(modulePath).filter(({ specifier }) => isSaasDependency(specifier)), modulePath)
        .toEqual([]);
    }
  });

  it("limits non-SaaS modules to the application composition roots", () => {
    const allowedCompositionRoots = new Set(["src/host/HostApp.tsx", "src/ApplicationEntry.tsx"]);
    const integrations = sourceFilesUnder("src")
      .filter((modulePath) => !modulePath.startsWith("src/saas/"))
      .flatMap((modulePath) =>
        dependenciesOf(modulePath)
          .filter(({ specifier }) => isSaasDependency(specifier))
          .map(({ specifier }) => ({ modulePath, specifier })),
      );

    expect(integrations.filter(({ modulePath }) => !allowedCompositionRoots.has(modulePath))).toEqual([]);
    expect(integrations.map(({ modulePath }) => modulePath)).toEqual(
      expect.arrayContaining(["src/host/HostApp.tsx", "src/ApplicationEntry.tsx"]),
    );
  });

  it("composes feature state in HostApp and confines switch/localization imports to its extension", () => {
    const appSaasImports = dependenciesOf("src/host/HostApp.tsx").filter(({ specifier }) => isSaasDependency(specifier));
    expect(appSaasImports).toContainEqual(expect.objectContaining({
      specifier: "../saas",
      importedNames: expect.arrayContaining(["SaasFeatureProvider", "SaasSettingsExtension"]),
    }));

    const portalSaasImports = dependenciesOf("src/ApplicationEntry.tsx").filter(({ specifier }) => isSaasDependency(specifier));
    expect(portalSaasImports.map(({ specifier }) => specifier)).toEqual(
      expect.arrayContaining(["./saas/api", "./saas/entry"]),
    );

    const extensionImports = dependenciesOf("src/saas/SaasSettingsExtension.tsx");
    expect(extensionImports).toContainEqual(expect.objectContaining({ specifier: "./settings" }));
    expect(extensionImports).toContainEqual(expect.objectContaining({ specifier: "./i18n" }));
  });
});
