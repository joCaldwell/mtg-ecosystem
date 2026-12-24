// Every file the server image starts from must find its relative imports in the
// image too. Reads the Dockerfile's final stage; needs no build and no Docker.
// The SDK is left out: its src/ holds build-only files, and check-sdk-runtime.mjs
// covers what the server loads from it.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, posix, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const stage = readFileSync(resolve(repo, 'packages/deck-builder/Dockerfile'), 'utf8').split(' AS runtime\n')[1];
const copied = [...stage.matchAll(/^COPY --from=build \/app\/(\S+) \S+$/gm)].map(match => match[1]);
const inImage = path => copied.some(root => path === root || path.startsWith(`${root}/`));
const sources = execFileSync('git', ['ls-files', '--', ...copied], { cwd: repo, encoding: 'utf8' })
  .split('\n').filter(path => /\.(ts|js|mjs)$/.test(path) && !path.endsWith('.d.ts') && !path.startsWith('packages/game-server/sdk/'));
if (!sources.length) throw new Error('No server sources found in the Dockerfile’s runtime stage');

const missing = [];
for (const path of sources) {
  const visit = node => {
    const target = ts.isImportDeclaration(node) && !node.importClause?.isTypeOnly || ts.isExportDeclaration(node) && !node.isTypeOnly
      ? node.moduleSpecifier
      : ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword ? node.arguments[0] : undefined;
    if (target && ts.isStringLiteral(target) && target.text.startsWith('.')) {
      const file = posix.join(posix.dirname(path), target.text);
      if (!inImage(file)) missing.push(`${path} imports ${file}`);
    }
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile(path, readFileSync(resolve(repo, path), 'utf8'), ts.ScriptTarget.Latest, true));
}
if (missing.length) throw new Error(`Not copied into the server image (packages/deck-builder/Dockerfile):\n${missing.join('\n')}`);
console.log(`Server image has every relative import (${sources.length} source files).`);
