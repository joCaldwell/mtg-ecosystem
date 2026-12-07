// Build and publish the `multiverse-server` download (docs/self-hosted-server.md).
//
//   sh scripts/engine-env.sh node scripts/server-release.mjs build [--commit REV] [--out DIR] [--target-dir DIR]
//   sh scripts/engine-env.sh node scripts/server-release.mjs publish --out DIR
//
// `build` exports REV (default HEAD) from Git into a clean tree, builds the
// release engine there, bundles the server and its automated seats with the
// pinned Node runtime (inputs.lock.json), and writes
// multiverse-server-linux-x64.tar.gz, SHA256SUMS and release.json to DIR
// (default generated/server-release/<commit>). The archive is deterministic
// apart from the Rust binary. `publish` refuses a build whose exact identity
// the product does not approve, creates the GitHub release `server-<commit12>`
// and writes packages/game/server/release.json for the site to offer.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const repo = fileURLToPath(new URL('../', import.meta.url));
const REPOSITORY = 'joCaldwell/mtg-ecosystem';
const ASSET = 'multiverse-server-linux-x64.tar.gz';
const NODE = { version: '26.11.1', input: 'node-v26.11.1-linux-x64.tar.gz', url: 'https://nodejs.org/dist/v26.11.1/node-v26.11.1-linux-x64.tar.gz' };
const PROFILE = 'commander-foundations-v1';
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const run = (file, args, options = {}) => {
  const result = spawnSync(file, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  if (result.error || result.status !== 0) throw new Error(`${file} ${args.join(' ')} failed`);
};
const text = (file, args, options = {}) => execFileSync(file, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options }).trim();
const files = directory => readdirSync(directory, { withFileTypes: true, recursive: true })
  .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort();

const { values, positionals } = parseArgs({ allowPositionals: true, options: {
  commit: { type: 'string' }, out: { type: 'string' }, 'target-dir': { type: 'string' },
} });
const command = positionals[0];
if (positionals.length !== 1 || !['build', 'publish'].includes(command)) throw new Error('Usage: server-release.mjs build|publish (see the header)');

/** The pinned Node archive from the input store, downloading it once. */
function nodeArchive(scratch) {
  const stored = () => text('python3', ['-B', join(repo, 'scripts/inputs.py'), 'path', NODE.input], { stdio: ['ignore', 'pipe', 'ignore'] });
  try { return stored(); } catch { /* not in the store yet */ }
  const download = join(scratch, NODE.input);
  run('curl', ['-fsSL', '--proto', '=https', '-o', download, NODE.url]);
  run('python3', ['-B', join(repo, 'scripts/inputs.py'), 'import', download, '--name', NODE.input]);
  return stored();
}

async function build() {
  const commit = text('git', ['-C', repo, 'rev-parse', '--verify', `${values.commit ?? 'HEAD'}^{commit}`]);
  const out = resolve(values.out ?? join(repo, 'generated/server-release', commit));
  if (existsSync(out)) throw new Error(`${out} exists; pass a new --out`);
  mkdirSync(out, { recursive: true });
  const work = mkdtempSync(join(out, 'work-'));
  const source = join(work, 'source'), root = join(work, 'multiverse-server');
  mkdirSync(source); mkdirSync(join(root, 'bin'), { recursive: true }); mkdirSync(join(root, 'app'));

  // A clean tree: exactly the commit's tracked files, nothing from this checkout.
  run('sh', ['-c', 'git -C "$1" archive --format=tar "$2" | tar -x -C "$3"', 'archive', repo, commit, source]);

  // Release engine. Its own target directory unless one is named; the shared
  // jobserver (CARGO_MAKEFLAGS from scripts/engine-env.sh) bounds the jobs.
  const target = resolve(values['target-dir'] ?? join(work, 'target'));
  run('sh', ['scripts/engine-env.sh', 'cargo', 'build', '--locked', '--release', '-p', 'mtg-server', '--bin', 'mtg-server'],
    { cwd: source, env: { ...process.env, CARGO_TARGET_DIR: target } });
  cpSync(join(target, 'release/mtg-server'), join(root, 'bin/mtg-server'));
  const profile = JSON.parse(text(join(root, 'bin/mtg-server'), ['lifecycle-profile', PROFILE], { stdio: ['ignore', 'pipe', 'ignore'] }));
  const identity = { catalog_sha256: profile.catalog_sha256, profile: profile.profile, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };

  // Server and automated seats, bundled from the commit's sources with its
  // locked SDK and game dependencies. The presentation producer stays a
  // separate module because it reads its schema beside itself.
  for (const pkg of ['packages/game-server/sdk', 'packages/game']) {
    run('npm', ['--prefix', join(source, pkg), 'ci', '--workspaces=false', '--ignore-scripts', '--no-audit', '--no-fund'], { stdio: ['ignore', 'ignore', 'inherit'] });
  }
  run(process.execPath, [join(source, 'packages/game-server/sdk/scripts/build.mjs')], { stdio: ['ignore', 'ignore', 'inherit'] });
  const { build: bundle } = await import(pathToFileURL(join(source, 'packages/game-server/sdk/node_modules/esbuild/lib/main.js')).href);
  await bundle({
    entryPoints: ['self-hosted-main', 'native-bot-worker'].map(name => join(source, `packages/game/server/${name}.ts`)),
    outdir: join(root, 'app'), outExtension: { '.js': '.mjs' }, bundle: true, platform: 'node', format: 'esm', target: 'node26',
    external: ['@multiverse/game-server-sdk/presentation-producer'], legalComments: 'none', logLevel: 'warning',
  });
  const sdk = join(root, 'app/node_modules/@multiverse/game-server-sdk');
  mkdirSync(join(sdk, 'dist'), { recursive: true });
  for (const file of ['presentation-producer.js', 'presentation.schema.json']) cpSync(join(source, 'packages/game-server/sdk/dist', file), join(sdk, 'dist', file));
  writeFileSync(join(sdk, 'package.json'), JSON.stringify({ name: '@multiverse/game-server-sdk', private: true, type: 'module', exports: { './presentation-producer': './dist/presentation-producer.js' } }, null, 2) + '\n');

  // The pinned official Node runtime: its executable and licence only.
  const unpacked = join(work, 'node');
  mkdirSync(unpacked);
  run('tar', ['-xzf', nodeArchive(work), '-C', unpacked, '--strip-components=1', `node-v${NODE.version}-linux-x64/bin/node`, `node-v${NODE.version}-linux-x64/LICENSE`]);
  cpSync(join(unpacked, 'bin/node'), join(root, 'bin/node'));
  cpSync(join(unpacked, 'LICENSE'), join(root, 'NODE-LICENSE'));

  writeFileSync(join(root, 'multiverse-server'), `#!/bin/sh
# Multiverse Server: run the bundled server with the bundled Node runtime.
set -eu
here=$(dirname -- "$(readlink -f -- "$0")")
exec "$here/bin/node" "$here/app/self-hosted-main.mjs" "$@"
`);
  for (const file of ['multiverse-server', 'bin/node', 'bin/mtg-server']) chmodSync(join(root, file), 0o755);
  const contents = files(root).map(path => ({ path: relative(root, path), sha256: sha256(readFileSync(path)) }));
  writeFileSync(join(root, 'build.json'), JSON.stringify({ build: commit, identity, node: NODE.version, files: contents }, null, 2) + '\n');

  // Deterministic archive: sorted names, the commit's time, no owners.
  const time = text('git', ['-C', repo, 'show', '-s', '--format=%ct', commit]);
  const archive = join(out, ASSET);
  run('sh', ['-c', 'tar --sort=name --mtime="@$1" --owner=0 --group=0 --numeric-owner --mode=go-w,u+w -C "$2" -cf - multiverse-server | gzip -n -9 > "$3"', 'tar', time, work, archive]);
  const bytes = readFileSync(archive), digest = sha256(bytes);
  writeFileSync(join(out, 'SHA256SUMS'), `${digest}  ${ASSET}\n`);
  const release = { build: commit, url: `https://github.com/${REPOSITORY}/releases/download/server-${commit.slice(0, 12)}/${ASSET}`, sha256: digest, bytes: bytes.length };
  writeFileSync(join(out, 'release.json'), JSON.stringify({ ...release, identity }, null, 2) + '\n');
  const unpacked_bytes = files(root).reduce((total, path) => total + statSync(path).size, 0);
  rmSync(work, { recursive: true, force: true });
  const { isQualifiedProductSession } = await import(pathToFileURL(join(repo, 'packages/game/web/src/session/qualification.ts')).href);
  console.log(JSON.stringify({ archive, ...release, unpacked_bytes, identity, qualified: isQualifiedProductSession(identity) }, null, 2));
}

async function publish() {
  if (!values.out) throw new Error('Pass --out with the build directory');
  const out = resolve(values.out);
  const { identity, ...release } = JSON.parse(readFileSync(join(out, 'release.json'), 'utf8'));
  const archive = join(out, ASSET), bytes = readFileSync(archive);
  if (sha256(bytes) !== release.sha256 || bytes.length !== release.bytes) throw new Error(`${archive} differs from its release.json`);
  const { isQualifiedProductSession } = await import(pathToFileURL(join(repo, 'packages/game/web/src/session/qualification.ts')).href);
  if (!isQualifiedProductSession(identity)) throw new Error('The product approves no session on this build; qualify it first (packages/game/web/src/session/qualification.ts)');
  const tag = `server-${release.build.slice(0, 12)}`;
  run('gh', ['release', 'create', tag, '--repo', REPOSITORY, '--target', release.build, '--title', `Multiverse Server ${release.build.slice(0, 12)}`,
    '--notes', `Linux x64. Engine ${identity.engine_build_id}, server ${identity.server_build_id}, catalog ${identity.catalog_sha256}.`, archive, join(out, 'SHA256SUMS')]);
  writeFileSync(join(repo, 'packages/game/server/release.json'), JSON.stringify(release, null, 2) + '\n');
  console.log(`Published ${tag}. Commit packages/game/server/release.json and deploy the site so servers are offered it.`);
}

await (command === 'build' ? build() : publish());
