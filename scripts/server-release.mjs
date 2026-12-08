// Build and publish the `multiverse-server` download (docs/self-hosted-server.md).
//
//   sh scripts/engine-env.sh node scripts/server-release.mjs build [--commit REV] [--out DIR]
//   sh scripts/engine-env.sh node scripts/server-release.mjs publish --out DIR
//   sh scripts/engine-env.sh node scripts/server-release.mjs ship [--commit REV]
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
// `server-<commit12>` and writes packages/game/server/release.json. `ship`
// does all of it for one main commit (default origin/main) in a pinned
// worktree, runs the witness, approves the build, lands the approval through a
// squash-merged PR and deploys that approval commit to production.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, closeSync, constants, cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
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
// Package checks and approvals from a checkout with installed dependencies
// (`ship` uses its pinned worktree, so any checkout can run it).
const checkout = async root => ({
  ...await import(pathToFileURL(join(root, 'packages/game/server/self-hosted-update.ts')).href),
  ...await import(pathToFileURL(join(root, 'packages/game/web/src/session/qualification.ts')).href),
});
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
if (positionals.length !== 1 || !['build', 'publish', 'ship'].includes(command)) throw new Error('Usage: server-release.mjs build|publish|ship (see the header)');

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
  const { payloadDigest, readArchive, verifyPackage, isQualifiedServerBuild } = await checkout(repo);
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
  await publishFrom(repo, resolve(values.out));
  console.log('Commit packages/game/server/release.json and deploy the site so servers are offered it.');
}

/** Publish the archive in `out`, approved by `root`'s qualification.ts, and
 * write `root`'s release.json. An existing release must hold the same bytes. */
async function publishFrom(root, out) {
  const { readArchive, verifyPackage, isQualifiedServerBuild: qualified } = await checkout(root);
  const archive = join(out, ASSET), bytes = readFileSync(archive);
  // Everything published comes from the archive itself.
  const built = verifyPackage(readArchive(bytes)), { identity, payload_sha256 } = built;
  const release = { build: built.build, release: built.release, url: `https://github.com/${REPOSITORY}/releases/download/server-${built.build.slice(0, 12)}/${ASSET}`, sha256: sha256(bytes), bytes: bytes.length };
  if (!qualified(identity, payload_sha256)) throw new Error('The product approves no server on this build; qualify it first (packages/game/web/src/session/qualification.ts)');
  const tracked = join(root, 'packages/game/server/release.json'), current = JSON.parse(readFileSync(tracked, 'utf8'));
  if (current && current.release >= release.release) throw new Error(`release.json already offers release ${current.release}; publish only a newer commit`);
  const sums = `${release.sha256}  ${ASSET}\n`;
  writeFileSync(join(out, 'SHA256SUMS'), sums);
  const tag = `server-${release.build.slice(0, 12)}`;
  const existing = spawnSync('gh', ['release', 'download', tag, '--repo', REPOSITORY, '--pattern', 'SHA256SUMS', '--output', '-'], { encoding: 'utf8' });
  if (existing.status === 0) {
    if (existing.stdout !== sums) throw new Error(`GitHub release ${tag} exists with other bytes; delete it or ship another commit`);
    console.log(`GitHub release ${tag} already holds this archive.`);
  } else {
    run('gh', ['release', 'create', tag, '--repo', REPOSITORY, '--target', release.build, '--title', `Multiverse Server ${release.build.slice(0, 12)}`,
      '--notes', `Linux x64. Engine ${identity.engine_build_id}, server ${identity.server_build_id}, catalog ${identity.catalog_sha256}, payload ${payload_sha256}.`, archive, join(out, 'SHA256SUMS')]);
  }
  writeFileSync(tracked, JSON.stringify(release, null, 2) + '\n');
  console.log(`Published ${tag}.`);
  return { tag, release };
}

// Production site (packages/deck-builder/OPERATIONS.md). Railway deploys the
// `release` branch.
const RAILWAY = ['--project', '2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8', '--environment', 'production', '--service', 'deck-builder'];
const SITE = 'https://deck-builder-production-00d7.up.railway.app';
const RAILWAY_KEY = join(homedir(), '.ssh/training_app_railway_setup');
const QUALIFIED = /^const approvedServerBuilds: readonly ServerBuildIdentity\[\] = \[(?:\]|[\s\S]*?\n\]);$/m;
const IDENTITY = 'packages/game/generated/sdk-identity.ts';
const delay = ms => new Promise(done => setTimeout(done, ms));

/** Build, witness, approve, publish and deploy one main commit, resuming
 * from its receipts: a finished build or witness is not repeated. */
async function ship() {
  run('git', ['-C', repo, 'fetch', '--quiet', 'origin', 'main', 'release']);
  const commit = text('git', ['-C', repo, 'rev-parse', '--verify', `${values.commit ?? 'origin/main'}^{commit}`]), short = commit.slice(0, 12);
  if (spawnSync('git', ['-C', repo, 'merge-base', '--is-ancestor', commit, 'origin/main']).status !== 0) throw new Error(`${short} is not on origin/main; releases come from merged main`);
  const state = join(homedir(), '.local/share/mtg-ecosystem/agent-state/self-hosted-server', short), logs = join(state, 'logs');
  if (existsSync(join(state, 'ship.json'))) throw new Error(`${short} already shipped (${join(state, 'ship.json')})`);
  mkdirSync(logs, { recursive: true });
  const say = line => console.log(`[ship ${short}] ${line}`);
  // Each step's output goes to its log; a failure names it and shows its tail.
  const logged = (name, file, args, options = {}) => {
    const log = join(logs, `${name}.log`), fd = openSync(log, 'a');
    try {
      const result = spawnSync(file, args, { stdio: ['ignore', fd, fd], ...options });
      if (result.error || result.status !== 0) {
        const tail = readFileSync(log, 'utf8').split('\n').slice(-30).join('\n');
        throw new Error(`${name} failed (${log}):\n${tail}`);
      }
    } finally { closeSync(fd); }
  };
  // Fail before the long steps if a later one cannot run.
  for (const [name, file, args] of [['gh', 'gh', ['auth', 'status']], ['railway', 'railway', ['whoami']]]) logged(`preflight-${name}`, file, args);
  if (!existsSync(RAILWAY_KEY)) throw new Error(`${RAILWAY_KEY} is missing (railway ssh key)`);
  // railway ssh signs with the registered key, not the 1Password agent.
  const bin = join(state, 'bin');
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, 'ssh'), '#!/bin/sh\nexec /usr/bin/ssh -o IdentityAgent=none "$@"\n', { mode: 0o755 });
  const sshEnv = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
  const container = command => text('railway', ['ssh', '-i', RAILWAY_KEY, ...RAILWAY, '--', command], { env: sshEnv, stdio: ['ignore', 'pipe', 'inherit'] });

  // A detached worktree pinned to the commit; never the shared checkout.
  const tree = join(state, 'worktree');
  run('git', ['-C', repo, 'worktree', 'prune']);
  if (existsSync(tree)) run('git', ['-C', tree, 'checkout', '--quiet', '--force', '--detach', commit]);
  else run('git', ['-C', repo, 'worktree', 'add', '--quiet', '--detach', tree, commit]);
  const bootstrapped = join(state, 'bootstrapped');
  if (readFileSync(bootstrapped, { encoding: 'utf8', flag: 'a+' }) !== commit + '\n' || !existsSync(join(tree, 'packages/multiverse/node_modules/.bin/vite'))) {
    say('installing locked Node dependencies');
    for (const pkg of ['packages/game-server/sdk', 'packages/game-ui', 'packages/deck-builder', 'packages/game', 'packages/multiverse']) {
      logged('bootstrap', 'npm', ['--prefix', join(tree, pkg), 'ci', '--workspaces=false', '--ignore-scripts', '--no-audit', '--no-fund']);
    }
    writeFileSync(bootstrapped, commit + '\n');
  }
  logged('sdk', process.execPath, [join(tree, 'packages/game-server/sdk/scripts/build.mjs')], { cwd: tree });
  const protocol = /protocolSchemaHash = '([0-9a-f]{64})'/.exec(readFileSync(join(tree, IDENTITY), 'utf8'))?.[1];
  if (!protocol) throw new Error(`No protocolSchemaHash in ${IDENTITY}`);

  // Build with the commit's own release script.
  // release.json is the build's last write.
  const out = join(state, 'build'), archive = join(out, ASSET);
  if (!existsSync(join(out, 'release.json'))) {
    say('building the release (engine, bundle, archive)');
    rmSync(out, { recursive: true, force: true });
    logged('build', process.execPath, [join(tree, 'scripts/server-release.mjs'), 'build', '--commit', commit, '--out', out], { cwd: tree });
  }
  // Not checkout(): qualification.ts must first load after the approval edit.
  const { readArchive, verifyPackage } = await import(pathToFileURL(join(tree, 'packages/game/server/self-hosted-update.ts')).href);
  const bytes = readFileSync(archive), built = verifyPackage(readArchive(bytes));
  if (built.build !== commit) throw new Error(`${archive} holds build ${built.build}, not ${commit}`);

  // The audited packaged run, on the unpacked archive.
  // Its receipt counts only for the archive it ran.
  const receipt = join(state, 'receipt'), witnessFile = join(receipt, 'witness.json'), witnessed = join(receipt, 'archive.sha256');
  if (!existsSync(witnessFile) || !existsSync(witnessed) || readFileSync(witnessed, 'utf8') !== sha256(bytes) + '\n') {
    say('running the self-hosted witness (about 10 minutes)');
    const unpacked = join(state, 'unpacked');
    rmSync(receipt, { recursive: true, force: true });
    rmSync(unpacked, { recursive: true, force: true }); mkdirSync(unpacked);
    run('tar', ['-xzf', archive, '-C', unpacked]);
    try {
      logged('witness', process.execPath, [join(tree, 'packages/game/browser-checks/self-hosted-witness.ts'),
        '--server', join(unpacked, 'multiverse-server/multiverse-server'), '--out', receipt], { cwd: tree });
    } finally { rmSync(unpacked, { recursive: true, force: true }); }
    writeFileSync(witnessed, sha256(bytes) + '\n');
  }
  const witness = JSON.parse(readFileSync(witnessFile, 'utf8'));
  if (witness.download?.build !== commit || witness.download.payload_sha256 !== built.payload_sha256 || witness.hello_payload_sha256 !== built.payload_sha256) throw new Error(`${witnessFile} witnessed another build`);
  if (witness.protocol_schema_sha256 !== protocol) throw new Error(`${witnessFile} witnessed protocol ${witness.protocol_schema_sha256}, the commit has ${protocol}`);

  // Approve exactly this build; older approvals are dropped, and a server
  // still running one is offered this release.
  const qualification = join(tree, 'packages/game/web/src/session/qualification.ts');
  const source = readFileSync(qualification, 'utf8');
  if (!QUALIFIED.test(source)) throw new Error(`approvedServerBuilds not found in ${qualification}`);
  const { identity, payload_sha256 } = built;
  writeFileSync(qualification, source.replace(QUALIFIED, `const approvedServerBuilds: readonly ServerBuildIdentity[] = [
  // Build ${short} (release ${built.release}), archive sha256 ${sha256(bytes)};
  // witness.json sha256 ${sha256(readFileSync(witnessFile))}.
  {
    profile: ${JSON.stringify(identity.profile)},
    catalog_sha256: ${JSON.stringify(identity.catalog_sha256)},
    engine_build_id: ${JSON.stringify(identity.engine_build_id)},
    server_build_id: ${JSON.stringify(identity.server_build_id)},
    payload_sha256: ${JSON.stringify(payload_sha256)},
    protocol_schema_sha256: ${JSON.stringify(protocol)},
  },
];`));
  say('publishing');
  const { tag, release } = await publishFrom(tree, out);

  // The approval commit changes only these two files (never the protocol).
  const changed = execFileSync('git', ['-C', tree, 'status', '--porcelain', '--untracked-files=all'], { encoding: 'utf8' }).split('\n').filter(Boolean).sort();
  const expected = [' M packages/game/server/release.json', ' M packages/game/web/src/session/qualification.ts'];
  if (changed.join('\n') !== expected.join('\n')) throw new Error(`The approval would change more than qualification.ts and release.json:\n${changed.join('\n')}`);
  run('git', ['-C', tree, 'add', ...expected.map(line => line.slice(3))]);
  run('git', ['-C', tree, '-c', 'commit.gpgsign=false', 'commit', '--quiet', '-m', `Self-hosted: release ${tag}`, '-m',
    `Approve and offer build ${short} (witness receipt agent-state/self-hosted-server/${short}/receipt).`]);
  // A rerun reuses the pushed approval when it holds the same tree.
  const branch = `server-release/${short}`, ours = text('git', ['-C', tree, 'rev-parse', 'HEAD']);
  const pushed = text('git', ['-C', repo, 'ls-remote', 'origin', `refs/heads/${branch}`]).split(/\s/)[0];
  let approval = ours;
  if (pushed) {
    run('git', ['-C', repo, 'fetch', '--quiet', 'origin', branch]);
    if (text('git', ['-C', repo, 'rev-parse', `${pushed}^{tree}`]) !== text('git', ['-C', repo, 'rev-parse', `${ours}^{tree}`])) throw new Error(`origin/${branch} holds another approval; delete that branch first`);
    approval = pushed;
  } else run('git', ['-C', tree, 'push', '--quiet', 'origin', `${ours}:refs/heads/${branch}`]);
  const prs = JSON.parse(text('gh', ['pr', 'list', '--repo', REPOSITORY, '--head', branch, '--state', 'all', '--json', 'number,state,url']));
  const pr = prs.find(value => value.state !== 'CLOSED') ?? (() => {
    run('gh', ['pr', 'create', '--repo', REPOSITORY, '--base', 'main', '--head', branch, '--title', `Self-hosted: release ${tag}`, '--body',
      `Approves and offers \`multiverse-server\` build ${commit} ([${tag}](https://github.com/${REPOSITORY}/releases/tag/${tag})), written by \`scripts/server-release.mjs ship\`.\n\n` +
      `- Archive sha256 \`${release.sha256}\`, payload \`${payload_sha256}\`, protocol \`${protocol}\`\n- Witness receipt: \`~/.local/share/mtg-ecosystem/agent-state/self-hosted-server/${short}/receipt\`\n\nThe site deploy is this branch's head merged into \`release\`.`]);
    return JSON.parse(text('gh', ['pr', 'list', '--repo', REPOSITORY, '--head', branch, '--state', 'open', '--json', 'number,state,url']))[0];
  })();
  say(`approval ${approval.slice(0, 12)}, ${pr.url}`);

  // Promote: snapshot, then a merge into release whose tree is the approval's.
  // Release holds earlier approval branches while main holds their squashes,
  // so a textual merge would conflict.
  run('git', ['-C', repo, 'fetch', '--quiet', 'origin', 'release']);
  const approvalTree = text('git', ['-C', repo, 'rev-parse', `${approval}^{tree}`]);
  let releaseCommit;
  if (spawnSync('git', ['-C', repo, 'merge-base', '--is-ancestor', approval, 'origin/release']).status === 0) {
    releaseCommit = text('git', ['-C', repo, 'rev-parse', 'origin/release']);
    if (text('git', ['-C', repo, 'rev-parse', `${releaseCommit}^{tree}`]) !== approvalTree) throw new Error(`origin/release already holds ${approval.slice(0, 12)} but has since moved on`);
    say(`release ${releaseCommit.slice(0, 12)} already deploys the approval`);
  } else {
    say('pre-promotion snapshot');
    const snapshot = readFileSync(join(tree, 'packages/deck-builder/scripts/pre-promotion-snapshot.mjs'), 'utf8');
    const taken = container(`setpriv --reuid=node --regid=node --init-groups node --input-type=module <<'JS'\n${snapshot}\nJS`);
    const stored = taken.split('\n').map(line => { try { return JSON.parse(line); } catch { return undefined; } }).find(value => value?.key);
    if (!stored?.verified_bytes) throw new Error(`The pre-promotion snapshot did not report a stored copy:\n${taken}`);
    writeFileSync(join(state, 'snapshot.json'), JSON.stringify(stored, null, 2) + '\n');
    releaseCommit = text('git', ['-C', repo, 'commit-tree', approvalTree, '-p', 'origin/release', '-p', approval, '-m', `Release ${approval.slice(0, 12)}: self-hosted server ${tag}`]);
    run('git', ['-C', repo, 'push', '--quiet', 'origin', `${releaseCommit}:refs/heads/release`]);
    say(`pushed release ${releaseCommit.slice(0, 12)}`);
  }

  // Follow that exact deployment. When Railway skips it or starts none, upload
  // the release commit's tracked files instead (--no-gitignore keeps the
  // tracked, ignored sdk-identity.ts); a rerun finds that upload by message.
  let deployment, uploaded = false;
  const upload = reason => {
    if (uploaded) throw new Error(`Railway deployed neither the push nor the upload of ${releaseCommit}`);
    uploaded = true;
    say(`${reason}; uploading ${releaseCommit.slice(0, 12)} with railway up`);
    const files = join(state, 'release-files');
    rmSync(files, { recursive: true, force: true }); mkdirSync(files);
    run('sh', ['-c', 'git -C "$1" archive --format=tar "$2" | tar -x -C "$3"', 'archive', repo, releaseCommit, files]);
    try { logged('railway-up', 'railway', ['up', '--detach', '--no-gitignore', ...RAILWAY, '--message', `Release ${releaseCommit} (railway up: ${reason})`], { cwd: files }); }
    finally { rmSync(files, { recursive: true, force: true }); }
  };
  for (let started = Date.now(); ;) {
    const list = JSON.parse(text('railway', ['deployment', 'list', ...RAILWAY, '--json']));
    // Newest first; after an upload only the upload counts.
    deployment = list.find(value => (!uploaded && value.meta?.commitHash === releaseCommit) || value.meta?.cliMessage?.includes(releaseCommit));
    if (deployment?.status === 'SUCCESS') break;
    if (deployment?.status === 'SKIPPED' || (!deployment && Date.now() - started > 10 * 60_000)) {
      upload(deployment ? `Railway skipped deployment ${deployment.id}` : 'Railway started no deployment');
      started = Date.now();
    } else if (['FAILED', 'CRASHED', 'REMOVED'].includes(deployment?.status)) throw new Error(`Railway deployment ${deployment.id} of ${releaseCommit} is ${deployment.status}`);
    else if (Date.now() - started > 45 * 60_000) throw new Error(`Railway deployment ${deployment.id} is still ${deployment.status} after 45 minutes`);
    await delay(20_000);
  }
  say(`deployment ${deployment.id} SUCCESS`);

  const health = await fetch(`${SITE}/api/health`).then(async response => ({ status: response.status, body: await response.text() }));
  if (health.status !== 200 || JSON.parse(health.body).ok !== true) throw new Error(`${SITE}/api/health answered ${health.status} ${health.body}`);
  // The running container serves this protocol, approval and offer; ssh may
  // reach the old one while it drains.
  let counts = {}, found = '';
  for (let attempt = 0; attempt < 6 && !(counts.bundle > 0 && counts.approval > 0 && counts.offer > 0); attempt++) {
    if (attempt) await delay(30_000);
    found = container(`echo bundle $(grep -rlF ${protocol} /app/packages/multiverse/web/dist/assets | wc -l) approval $(grep -cF ${payload_sha256} /app/packages/game/web/src/session/qualification.ts) offer $(grep -cF ${release.sha256} /app/packages/game/server/release.json)`);
    counts = Object.fromEntries([...found.matchAll(/(bundle|approval|offer) (\d+)/g)].map(match => [match[1], Number(match[2])]));
  }
  if (!(counts.bundle > 0 && counts.approval > 0 && counts.offer > 0)) throw new Error(`The running site lacks this release (${found}); is ${deployment.id} serving?`);
  // Request errors are traffic (an outdated server, say); any other error
  // means the deploy itself is unhealthy.
  const errors = text('railway', ['logs', deployment.id, ...RAILWAY, '--deployment', '--lines', '500', '--filter', '@level:error', '--json']).split('\n').filter(Boolean)
    .map(line => { try { return JSON.parse(line); } catch { return { message: line }; } });
  writeFileSync(join(state, 'deploy-errors.jsonl'), errors.map(value => JSON.stringify(value) + '\n').join(''));
  const requestErrors = errors.filter(value => value.event === 'request'), otherErrors = errors.length - requestErrors.length;
  if (otherErrors) throw new Error(`Deployment ${deployment.id} logged ${otherErrors} errors outside requests (${join(state, 'deploy-errors.jsonl')}); ${pr.url} is not merged`);

  if (pr.state !== 'MERGED') run('gh', ['pr', 'merge', String(pr.number), '--repo', REPOSITORY, '--squash', '--delete-branch']);
  const summary = { build: commit, release: release.release, github_release: `https://github.com/${REPOSITORY}/releases/tag/${tag}`, archive_sha256: release.sha256, payload_sha256, protocol_schema_sha256: protocol,
    approval, pull_request: pr.url, release_commit: releaseCommit, deployment: deployment.id, railway_up: deployment.meta?.commitHash !== releaseCommit, health: JSON.parse(health.body), container: counts, request_errors: requestErrors.map(value => `${value.status} ${value.method} ${value.path}`),
    snapshot: existsSync(join(state, 'snapshot.json')) ? JSON.parse(readFileSync(join(state, 'snapshot.json'), 'utf8')) : null, receipt };
  writeFileSync(join(state, 'ship.json'), JSON.stringify(summary, null, 2) + '\n');
  // The archive lives on GitHub; the worktree and its dependencies are large.
  run('git', ['-C', repo, 'worktree', 'remove', '--force', tree]);
  rmSync(archive, { force: true }); rmSync(bootstrapped, { force: true });
  console.log(JSON.stringify(summary, null, 2));
  say(`shipped; servers update with \`multiverse-server update\` (${tag})`);
}

await ({ build, publish, ship })[command]();
