// Build and publish the `multiverse-server` download (docs/self-hosted-server.md).
//
//   sh scripts/engine-env.sh node scripts/server-release.mjs build [--commit REV] [--out DIR]
//   sh scripts/engine-env.sh node scripts/server-release.mjs publish --out DIR
//
// `build` exports REV (default HEAD) from Git into a clean tree at the fixed
// BUILD_ROOT, builds the release engine there, bundles the server and its
// automated seats with the pinned Node runtime (inputs.lock.json), and writes
// multiverse-server-linux-x64.tar.gz, SHA256SUMS and release.json to DIR
// (default generated/server-release/<commit>). Fixed paths and empty RUSTFLAGS
// (part of the engine identity) make every file but the engine binary
// byte-identical between builds of one commit. `publish` reads build.json from
// inside the archive, refuses a build the product does not approve or that is
// not newer than the current release, creates the GitHub release
// `server-<commit12>` and writes packages/game/server/release.json.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, closeSync, constants, cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const repo = fileURLToPath(new URL('../', import.meta.url));
const REPOSITORY = 'joCaldwell/mtg-ecosystem';
const ASSET = 'multiverse-server-linux-x64.tar.gz';
const NODE = { version: '26.11.1', input: 'node-v26.11.1-linux-x64.tar.gz', url: 'https://nodejs.org/dist/v26.11.1/node-v26.11.1-linux-x64.tar.gz' };
const PROFILE = 'commander-foundations-v1';
// Absolute paths reach the engine binary (Cargo registry sources, OUT_DIR) and
// esbuild's output, so every build uses these same ones.
const BUILD_ROOT = '/var/tmp/multiverse-server-build';
const { payloadDigest, readArchive, verifyPackage } = await import(pathToFileURL(join(repo, 'packages/game/server/self-hosted-update.ts')).href);
const { isQualifiedServerBuild } = await import(pathToFileURL(join(repo, 'packages/game/web/src/session/qualification.ts')).href);
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const run = (file, args, options = {}) => {
  const result = spawnSync(file, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  if (result.error || result.status !== 0) throw new Error(`${file} ${args.join(' ')} failed`);
};
const text = (file, args, options = {}) => execFileSync(file, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options }).trim();
const files = directory => readdirSync(directory, { withFileTypes: true, recursive: true })
  .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort();

const { values, positionals } = parseArgs({ allowPositionals: true, options: {
  commit: { type: 'string' }, out: { type: 'string' },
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
  // One build at a time owns BUILD_ROOT; its Cargo home and target persist.
  mkdirSync(BUILD_ROOT, { recursive: true, mode: 0o700 });
  const lock = join(BUILD_ROOT, 'lock');
  try { closeSync(openSync(lock, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL, 0o600)); }
  catch (error) { throw error.code === 'EEXIST' ? new Error(`Another release build holds ${lock}; delete it if none is running`) : error; }
  try { await buildIn(commit, out); } finally { rmSync(lock, { force: true }); }
}

async function buildIn(commit, out) {
  const work = join(BUILD_ROOT, 'work');
  rmSync(work, { recursive: true, force: true });
  const source = join(work, 'source'), root = join(work, 'multiverse-server');
  mkdirSync(source, { recursive: true }); mkdirSync(join(root, 'bin'), { recursive: true }); mkdirSync(join(root, 'app'));

  // A clean tree: exactly the commit's tracked files, nothing from this checkout.
  run('sh', ['-c', 'git -C "$1" archive --format=tar "$2" | tar -x -C "$3"', 'archive', repo, commit, source]);

  // Release engine, with the fixed Cargo home and target; the shared jobserver
  // (CARGO_MAKEFLAGS from scripts/engine-env.sh) bounds the jobs.
  const target = join(BUILD_ROOT, 'target');
  const env = { ...process.env, CARGO_HOME: join(BUILD_ROOT, 'cargo'), CARGO_TARGET_DIR: target };
  for (const name of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'RUSTC_WRAPPER', 'CARGO_BUILD_RUSTC_WRAPPER']) delete env[name];
  run('sh', ['scripts/engine-env.sh', 'cargo', 'build', '--locked', '--release', '-p', 'mtg-server', '--bin', 'mtg-server'], { cwd: source, env });
  cpSync(join(target, 'release/mtg-server'), join(root, 'bin/mtg-server'));
  const profile = JSON.parse(text(join(root, 'bin/mtg-server'), ['lifecycle-profile', PROFILE], { stdio: ['ignore', 'pipe', 'ignore'] }));
  const identity = { catalog_sha256: profile.catalog_sha256, profile: profile.profile, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };

  // Server and automated seats, bundled from the commit's sources with its
  // locked SDK and game dependencies. The presentation producer stays a
  // separate module because it reads its schema beside itself.
  for (const pkg of ['packages/game-server/sdk', 'packages/game']) {
    run('npm', ['--prefix', join(source, pkg), 'ci', '--workspaces=false', '--ignore-scripts', '--no-audit', '--no-fund'], { stdio: ['ignore', 'ignore', 'inherit'] });
  }
  run(process.execPath, [join(source, 'packages/game-server/sdk/scripts/build.mjs')], { cwd: source, stdio: ['ignore', 'ignore', 'inherit'] });
  const { build: bundle } = await import(pathToFileURL(join(source, 'packages/game-server/sdk/node_modules/esbuild/lib/main.js')).href);
  await bundle({
    entryPoints: ['self-hosted-main', 'native-bot-worker'].map(name => join(source, `packages/game/server/${name}.ts`)),
    absWorkingDir: source, outdir: join(root, 'app'), outExtension: { '.js': '.mjs' }, bundle: true, platform: 'node', format: 'esm', target: 'node26',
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
  // The release number: the commit's committer time (see PackagedBuild).
  const time = Number(text('git', ['-C', repo, 'show', '-s', '--format=%ct', commit]));
  const payload_sha256 = payloadDigest(contents);
  writeFileSync(join(root, 'build.json'), JSON.stringify({ build: commit, release: time, identity, payload_sha256, node: NODE.version, files: contents }, null, 2) + '\n');

  // Deterministic ustar archive (the only format updates unpack): sorted
  // names, the commit's time, no owners.
  const archive = join(out, ASSET);
  run('sh', ['-c', 'tar --format=ustar --sort=name --mtime="@$1" --owner=0 --group=0 --numeric-owner --mode=go-w,u+w -C "$2" -cf - multiverse-server | gzip -n -9 > "$3"', 'tar', String(time), work, archive]);
  const bytes = readFileSync(archive), digest = sha256(bytes);
  verifyPackage(readArchive(bytes));
  writeFileSync(join(out, 'SHA256SUMS'), `${digest}  ${ASSET}\n`);
  const release = { build: commit, release: time, url: `https://github.com/${REPOSITORY}/releases/download/server-${commit.slice(0, 12)}/${ASSET}`, sha256: digest, bytes: bytes.length };
  writeFileSync(join(out, 'release.json'), JSON.stringify(release, null, 2) + '\n');
  const unpacked_bytes = files(root).reduce((total, path) => total + statSync(path).size, 0);
  rmSync(work, { recursive: true, force: true });
  console.log(JSON.stringify({ archive, ...release, unpacked_bytes, identity, payload_sha256, qualified: isQualifiedServerBuild(identity, payload_sha256) }, null, 2));
}

async function publish() {
  if (!values.out) throw new Error('Pass --out with the build directory');
  const out = resolve(values.out);
  const archive = join(out, ASSET), bytes = readFileSync(archive);
  // Everything published comes from the archive itself.
  const built = verifyPackage(readArchive(bytes)), { identity, payload_sha256 } = built;
  const release = { build: built.build, release: built.release, url: `https://github.com/${REPOSITORY}/releases/download/server-${built.build.slice(0, 12)}/${ASSET}`, sha256: sha256(bytes), bytes: bytes.length };
  if (!isQualifiedServerBuild(identity, payload_sha256)) throw new Error('The product approves no server on this build; qualify it first (packages/game/web/src/session/qualification.ts)');
  const tracked = join(repo, 'packages/game/server/release.json'), current = JSON.parse(readFileSync(tracked, 'utf8'));
  if (current && current.release >= release.release) throw new Error(`release.json already offers release ${current.release}; publish only a newer commit`);
  writeFileSync(join(out, 'SHA256SUMS'), `${release.sha256}  ${ASSET}\n`);
  const tag = `server-${release.build.slice(0, 12)}`;
  run('gh', ['release', 'create', tag, '--repo', REPOSITORY, '--target', release.build, '--title', `Multiverse Server ${release.build.slice(0, 12)}`,
    '--notes', `Linux x64. Engine ${identity.engine_build_id}, server ${identity.server_build_id}, catalog ${identity.catalog_sha256}, payload ${payload_sha256}.`, archive, join(out, 'SHA256SUMS')]);
  writeFileSync(tracked, JSON.stringify(release, null, 2) + '\n');
  console.log(`Published ${tag}. Commit packages/game/server/release.json and deploy the site so servers are offered it.`);
}

await (command === 'build' ? build() : publish());
