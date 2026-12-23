// Quiet-by-default custom reporter for `node --test` across workspace packages.
// Default: one summary line on pass; first 5 failures + rest count + log file on fail.
// Full output: MTG_VERBOSE=1; CI prints all failures inline.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const MAX_FAILS = 5;
const MAX_ERR_LINES = 25;
const LOG_KEEP = 50;

const truthy = v => /^(1|true|yes|on)$/i.test(String(v ?? '').trim());
const verbose = truthy(process.env.MTG_VERBOSE);
const ci = truthy(process.env.CI);

function writeLog(content) {
  const dir = path.join(ROOT, 'generated', 'command-logs');
  fs.mkdirSync(dir, { recursive: true });
  const ts = new Date().toISOString().replace(/[:.]/g, '-');
  const file = path.join(dir, `node-test-${ts}-${process.pid}.log`);
  fs.writeFileSync(file, content, 'utf8');
  try {
    const logs = fs.readdirSync(dir)
      .filter(f => f.endsWith('.log'))
      .map(f => ({ p: path.join(dir, f), m: fs.statSync(path.join(dir, f)).mtimeMs }))
      .sort((a, b) => b.m - a.m);
    for (const stale of logs.slice(LOG_KEEP)) fs.rmSync(stale.p, { force: true });
  } catch { /* best-effort prune */ }
  return path.relative(ROOT, file) || file;
}

function formatError(err) {
  if (!err) return 'unknown error';
  const cause = err.cause ?? err;
  const msg = cause.stack || cause.message || String(cause);
  return String(msg);
}

export default async function* quietReporter(source) {
  const started = performance.now();
  let passed = 0;
  let failed = 0;
  let skipped = 0;
  let cancelled = 0;
  const failures = [];
  const suiteParents = new Set();

  for await (const event of source) {
    if (event.type === 'test:pass') {
      const d = event.data;
      if (d.details?.type === 'suite') continue;
      if (d.skip) skipped++;
      else passed++;
      if (verbose) yield `✔ ${d.name} (${(d.details?.duration_ms ?? 0).toFixed(1)}ms)\n`;
    } else if (event.type === 'test:fail') {
      const d = event.data;
      // Parent suite failure is only a roll-up when a child test already failed.
      if (d.details?.type === 'suite' && d.details?.error?.failureType === 'subtestsFailed') {
        suiteParents.add(d.name);
        continue;
      }
      if (d.details?.error?.failureType === 'cancelledByParent') {
        cancelled++;
        continue;
      }
      failed++;
      const loc = d.file ? `${path.relative(ROOT, d.file)}:${d.line ?? 0}` : '';
      const errText = formatError(d.details?.error);
      failures.push({ name: d.name, loc, errText });
      if (verbose) yield `✖ ${d.name}${loc ? ` (${loc})` : ''}\n${errText}\n`;
    } else if (event.type === 'test:stderr' || event.type === 'test:stdout') {
      if (verbose) yield event.data.message;
    }
  }

  const elapsed = ((performance.now() - started) / 1000).toFixed(2);
  if (failed === 0 && cancelled === 0) {
    const skipStr = skipped ? `, ${skipped} skipped` : '';
    yield `tests: ok (${passed} passed, 0 failed${skipStr}, ${elapsed}s)\n`;
    return;
  }

  if (verbose) {
    yield `tests: FAILED (${passed} passed, ${failed} failed, ${elapsed}s)\n`;
    return;
  }

  const fullText = failures.map(f => `✖ ${f.name}${f.loc ? ` (${f.loc})` : ''}\n${f.errText}`).join('\n\n') + '\n';
  if (ci) {
    yield `${fullText}tests: FAILED (${passed} passed, ${failed} failed, ${elapsed}s)\n`;
    return;
  }

  const logPath = writeLog(fullText);
  const clipLine = ln => ln.length > 240 ? `${ln.slice(0, 240)}... (+${ln.length - 240} chars; see log)` : ln;
  const shown = failures.slice(0, MAX_FAILS).map(f => {
    const lines = f.errText.split('\n').map(clipLine);
    const body = lines.length > MAX_ERR_LINES
      ? [...lines.slice(0, MAX_ERR_LINES), `  ... (${lines.length - MAX_ERR_LINES} lines truncated; see log)`].join('\n')
      : lines.join('\n');
    return `✖ ${f.name}${f.loc ? ` (${f.loc})` : ''}\n${body}`;
  });
  const rest = failures.length - shown.length;
  if (rest > 0) {
    const names = failures.slice(MAX_FAILS, MAX_FAILS + 10).map(f => f.name).join(', ');
    shown.push(`... +${rest} more failure${rest === 1 ? '' : 's'}: ${names}${rest > 10 ? ` (+${rest - 10} more)` : ''}`);
  }
  yield `${shown.join('\n\n')}\ntests: FAILED (${passed} passed, ${failed} failed, ${elapsed}s) — full log: ${logPath}\n`;
}
