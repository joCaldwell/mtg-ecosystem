import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
const sdk = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const output = path.join(sdk, 'generated');
const logPath = path.join(output, 'verification.log');
const steps = [];
const testFiles = fs.readdirSync(path.join(sdk, 'tests')).filter(p => p.endsWith('.test.ts')).sort().map(p => `tests/${p}`);
const baseEnv = { ...process.env };
delete baseEnv.MTG_SERVER_OUTPUT;
const runStep = (name, args) => new Promise((resolve, reject) => {
  const proc = spawn(process.execPath, args, { cwd: sdk, env: baseEnv, stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  proc.stdout.on('data', chunk => { out += chunk; });
  proc.stderr.on('data', chunk => { out += chunk; });
  proc.once('error', reject);
  proc.once('close', (status, signal) => resolve({ name, args, exit_code: status, signal, out }));
});
// Build first (digest-checked; skips redundant regeneration when check-sdk-qualification just built it).
const buildStep = await runStep('build', ['scripts/build.mjs']);
fs.mkdirSync(output, { recursive: true });
const writeLog = entries => {
  fs.writeFileSync(logPath, entries.map(e => `\nSTEP ${e.name}\n${e.out}`).join(''));
};
if (buildStep.exit_code !== 0) {
  writeLog([buildStep]);
  throw new Error(`SDK ${buildStep.name} failed; see generated/verification.log`);
}
// Typecheck and test suite both read the built SDK and run in parallel.
const checkSteps = await Promise.all([
  runStep('typescript-strict', ['node_modules/typescript/bin/tsc', '--noEmit']),
  runStep('node-tests', ['--test', '--test-reporter=tap', ...testFiles]),
]);
const allSteps = [buildStep, ...checkSteps];
writeLog(allSteps);
for (const step of allSteps) {
  steps.push({ name: step.name, args: step.args, exit_code: step.exit_code, signal: step.signal });
}
const failed = allSteps.find(step => step.exit_code !== 0);
if (failed) throw new Error(`SDK ${failed.name} failed; see generated/verification.log`);
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const sources = [];
function walk(directory) {
  for (const entry of fs.readdirSync(directory, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    if (['generated', 'node_modules', 'dist'].includes(entry.name)) continue;
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) walk(file);
    else if (entry.isFile()) { const bytes = fs.readFileSync(file); sources.push({ path: path.relative(sdk, file), bytes: bytes.length, sha256: sha(bytes) }); }
    else throw new Error('Unexpected SDK source symlink or special file');
  }
}
walk(sdk); sources.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
const generationBytes = fs.readFileSync(path.join(output, 'generation.json'));
const generation = JSON.parse(generationBytes);
const schemas = JSON.parse(fs.readFileSync(path.join(output, 'protocol.schema.json')));
const expectedAnswers = ['back', 'cancel', 'distribute', 'name', 'number', 'order', 'pay', 'pick'];
const actualAnswers = schemas.$defs.Answer.oneOf.map(row => row.properties.answer.const).sort();
if (JSON.stringify(actualAnswers) !== JSON.stringify(expectedAnswers)) throw new Error('Review exhaustive hosted answer variants');
const executionVariants = schemas.$defs.CommandExecutionStatus.oneOf.length;
const logBytes = fs.readFileSync(logPath);
const tests = Number(/^# tests (\d+)$/m.exec(logBytes.toString('utf8'))?.[1]);
if (!Number.isInteger(tests) || tests < 1 || executionVariants !== 5 || schemas.routes.length !== 12) throw new Error('Expected test/response contract counters missing');
for (const file of generation.files) if (sha(fs.readFileSync(path.join(output, file.path))) !== file.sha256) throw new Error('Generated declaration hash mismatch');
if (sha(fs.readFileSync(path.join(output, 'protocol.schema.json'))) !== generation.schema_sha256) throw new Error('Rust schema hash mismatch');
const packages = Object.fromEntries(['ajv', 'json-schema-to-typescript', 'typescript', 'esbuild', 'playwright'].map(name => [name, JSON.parse(fs.readFileSync(path.join(sdk, 'node_modules', name, 'package.json'))).version]));
const result = {
  verification_version: 1, status: 'preliminary-sdk-checks-passed',
  scope: 'schema/generated-types/mock-HTTP only; not hosting, durable recovery or four remote consumers',
  node: process.version, platform: process.platform, architecture: process.arch,
  tool_versions: packages, generation_manifest_sha256: sha(generationBytes), generation,
  strict_typescript: true, exhaustive_answer_variants: actualAnswers.length, answer_names: actualAnswers, exhaustive_command_execution_variants: executionVariants,
  tuple_contracts: ['gate requirements'],
  required_nullable_reference_contract: true,
  route_authority: 'Rust protocol::ROUTES', route_manifest: schemas.routes,
  route_manifest_sha256: sha(Buffer.from(JSON.stringify(schemas.routes))),
  strict_raw_json: { nested_duplicate_keys: 'rejected after escape decoding', numeric_lexemes: 'canonical safe integers only', maximum_nesting: 128 },
  node_tests: tests, steps, log_sha256: sha(logBytes), source_files: sources,
};
fs.writeFileSync(path.join(output, 'verification.json'), JSON.stringify(result, null, 2) + '\n');
console.log(JSON.stringify({ status: result.status, source_files: sources.length, node_tests: tests, answer_variants: actualAnswers.length }));
