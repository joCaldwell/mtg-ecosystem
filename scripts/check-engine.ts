import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import { cachePrune, clientTypecheck, digest, engineCheckPlans, isVerboseEnv, measuredCommand, nativeEnvironment, nativeLock, parseCheckArguments, pinnedRust, runCheckPhases, sourceIdentity, withAdvisoryLock } from "./check-engine-driver.ts";
import { changedPaths, PHASE_AREAS, RUST_AREA, runFastCheck } from "./check-engine-fast-gate.ts";
import { runEngineBatch, runEngineEnd } from "./check-engine-end.ts";

const root = fileURLToPath(new URL("../", import.meta.url));
const rawArgs = process.argv.slice(2);
if (rawArgs[0] === "--finish") {
  await runFinish(rawArgs.slice(1));
  process.exit(process.exitCode ?? 0);
}
if (rawArgs[0] === "--end") {
  process.exit(await runEngineEnd(rawArgs.slice(1), root));
}
if (rawArgs[0] === "--batch") {
  process.exit(await runEngineBatch(rawArgs.slice(1), root));
}
const { mode, planOnly, help, verbose: verboseFlag } = parseCheckArguments(rawArgs);
const verbose = verboseFlag || isVerboseEnv(process.env);
const plan = engineCheckPlans[mode];
const { phases, needsCargo } = plan;
if (help) {
  console.log("Usage: npm run check:engine -- [--check|--gate|--tooling] [--plan]");
  console.log("       npm run engine:end -- [--cards-only] [--cards] [--no-regen] [--allow-lost FILE] [--base REF] [--out DIR] [--plan]");
  console.log("       npm run engine:batch -- [--base REF] [--allow-lost FILE] [--no-record] [--cut-archive] [--out DIR] [--plan]");
  console.log("Default: --check. --plan prints commands and omissions without executing them.");
  for (const [name, value] of Object.entries(engineCheckPlans)) console.log(`${name}: ${value.coverage}\n  Omits: ${value.omitted}`);
  process.exit(0);
}
if (planOnly) {
  console.log(JSON.stringify({ mode, ...plan, phases }, null, 2));
  process.exit(0);
}
if (mode === "gate") {
  const forwardArgs = rawArgs.filter(a => a !== "--gate");
  process.exit(await runEngineEnd(forwardArgs, root, { fromGate: true }));
}
const started = performance.now();
if (verbose) console.error(`Engine check mode: ${mode}\n${plan.coverage}\nOmitted: ${plan.omitted}`);
const version = needsCargo ? pinnedRust(root) : null;
const report = process.env.MTG_ENGINE_TIMING_FILE
  ? path.resolve(process.env.MTG_ENGINE_TIMING_FILE)
  : path.join(root, "generated", "engine-check-timing", `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}.jsonl`);
fs.mkdirSync(path.dirname(report), { recursive: true });
const reportFd = fs.openSync(report, "wx");
const record = (value: unknown) => fs.writeSync(reportFd, `${JSON.stringify(value)}\n`);
// Per-worktree target; Cargo profiles choose incrementality unless explicitly set.
const env: NodeJS.ProcessEnv = needsCargo ? nativeEnvironment(root) : { ...process.env };
const options = { cwd: root, record, env, verbose };
const lock = needsCargo ? nativeLock(root, env) : null;
if (verbose) console.error(`Engine timing evidence: ${report}`);
try {
  const run = async (lockFd?: number) => {
    const source = sourceIdentity(root);
    record({ kind: "freeze", mode, coverage: plan.coverage, omitted: plan.omitted, phases, source, driver_sha256: digest(fs.readFileSync(fileURLToPath(import.meta.url))), fast_gate_sha256: digest(fs.readFileSync(fileURLToPath(new URL("check-engine-fast-gate.ts", import.meta.url)))), node: process.version, rust: version, cargo_incremental: env.CARGO_INCREMENTAL ?? "profile default", cargo_build_jobs: env.CARGO_BUILD_JOBS ?? (env.CARGO_MAKEFLAGS ? "shared jobserver" : "cargo default"), cargo_makeflags: env.CARGO_MAKEFLAGS ?? null, cargo_target_dir: env.CARGO_TARGET_DIR ?? path.join(root, "target"), cargo_lock: lock });
    try {
      const result = mode === "check"
        ? await runFastCheck({ ...options, lockFd }, changedPaths(root))
        : await runCheckPhases(phases, { ...options, lockFd });
      record({ kind: "phases-complete", mode, code: result.code, completed: result.completed, failed: result.failed });
      process.exitCode = result.code;
      if (!verbose) (result.code === 0 ? console.log : console.error)(result.code === 0
        ? `check:engine:${mode}: ok (${result.completed.length} phases, ${((performance.now() - started) / 1000).toFixed(1)}s)`
        : `check:engine:${mode}: FAILED in ${result.failed ?? "unknown"} (exit ${result.code}, ${((performance.now() - started) / 1000).toFixed(1)}s)`);
      // Pass or fail, prune under the held lock; it never changes the exit status.
      if (lockFd !== undefined) {
        await measuredCommand(cachePrune.label, cachePrune.command, [...cachePrune.args], { ...options, lockFd, env: { ...env, MTG_ENGINE_LOCK_FD: "3" } }).catch(() => undefined);
      }
    } finally {
      const finalSource = sourceIdentity(root);
      const unchanged = JSON.stringify(finalSource) === JSON.stringify(source);
      record({ kind: "source-after", source: finalSource, unchanged });
      if (!unchanged) throw new Error("Engine check source changed during execution; the result does not describe one unchanged source inventory.");
    }
  };
  // Own the selected target's lock across nested Node Cargo calls; never wrap
  // check:engine in another acquisition of it. The tooling mode needs no lock.
  if (lock) await withAdvisoryLock(lock, options, run);
  else await run();
} finally { fs.closeSync(reportFd); }

type FinishStep = { label: string; command: string; args: readonly string[] };

function parseFinishArgs(argv: string[]) {
  const add: string[] = [];
  const o = { message: null as string | null, messageFile: null as string | null, title: null as string | null, bodyFile: null as string | null, base: "main", logFile: null as string | null, gate: false, noFmt: false, noPush: false, noPr: false, planOnly: false, help: false };
  const valFlags: Record<string, "message" | "messageFile" | "title" | "bodyFile" | "base" | "logFile"> = { "-m": "message", "--message": "message", "-F": "messageFile", "--message-file": "messageFile", "-t": "title", "--title": "title", "-b": "bodyFile", "--body-file": "bodyFile", "--base": "base", "--log": "logFile" };
  const boolFlags: Record<string, "gate" | "noFmt" | "noPush" | "noPr" | "planOnly" | "help"> = { "--gate": "gate", "--no-fmt": "noFmt", "--no-push": "noPush", "--no-pr": "noPr", "--plan": "planOnly", "-h": "help", "--help": "help" };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--") { add.push(...argv.slice(i + 1)); break; }
    if (a === "--add") { if (++i >= argv.length) throw new Error("--add requires a value"); add.push(argv[i]); }
    else if (a in valFlags) { if (++i >= argv.length) throw new Error(`${a} requires a value`); o[valFlags[a]] = argv[i]; }
    else if (a in boolFlags) o[boolFlags[a]] = true;
    else if (a.startsWith("-")) throw new Error(`Unknown finish argument: ${a}`);
    else add.push(a);
  }
  if (o.message && o.messageFile) throw new Error("Use either -m/--message or -F/--message-file, not both.");
  if (add.length && !o.message && !o.messageFile) throw new Error("Named files require -m/--message or -F/--message-file to commit.");
  return { ...o, add };
}

function firstErrors(text: string, maxLines = 25): string[] {
  const errorLine = /(?:^|\s)(?:error(?:\[E\d+\]|\s+TS\d+)?:|FAIL\b|FAILED\b|AssertionError|panicked at|Diff in |exceed|missing target|missing anchor|not ok\b|✖)/;
  const lines = stripVTControlCharacters(text).split(/\r?\n/).map(l => l.trimEnd()).filter(Boolean);
  if (lines.length <= maxLines) return lines;
  const picked: string[] = [];
  for (let i = 0; i < lines.length && picked.length < maxLines; i++) {
    if (!errorLine.test(lines[i])) continue;
    for (let j = i; j < Math.min(lines.length, i + 3) && picked.length < maxLines; j++) {
      if (j > i && errorLine.test(lines[j])) break;
      picked.push(lines[j]);
    }
  }
  return picked.length ? picked : lines.slice(-maxLines);
}

function selectFinishSteps(changed: readonly string[] | null, gate: boolean) {
  const rustArea = RUST_AREA.filter(a => !["scripts", "package.json", "package-lock.json", "inputs.lock.json", "packages/oracle-parser"].includes(a));
  const touches = (area: readonly string[]) => changed === null || changed.some(f => area.some(e => f === e || f.startsWith(`${e}/`)));
  const parallel: FinishStep[] = [], after: FinishStep[] = [];
  const add = (list: FinishStep[], step: FinishStep) => { if (!list.some(s => s.label === step.label)) list.push(step); };
  const rustCode = touches(rustArea);
  if (gate) {
    add(parallel, { label: "engine-gate", command: "node", args: ["scripts/check-engine.ts", "--gate"] });
  } else {
    if (rustCode) add(parallel, { label: "engine-check", command: "node", args: ["scripts/check-engine.ts"] });
    else {
      add(parallel, { label: "docs", command: "python3", args: ["-B", "scripts/check-docs.py"] });
      add(parallel, { label: "test-budget", command: "python3", args: ["-B", "scripts/check-test-budget.py"] });
      add(parallel, { label: "format", command: "python3", args: ["-B", "scripts/check-cached.py", "format"] });
      if (touches(["scripts", "package.json", "tsconfig.base.json", "inputs.lock.json", "rust-toolchain.toml", ".node-version"])) add(parallel, { label: "structure-guard", command: "python3", args: ["-B", "scripts/engine-structure-check.py"] });
      if (touches(PHASE_AREAS["sdk-qualification-guard"])) add(parallel, { label: "sdk-qualification-guard", command: "node", args: ["packages/game/scripts/check-sdk-qualification.mjs"] });
      if (touches(["packages/oracle-parser"])) add(parallel, { label: "generated-ast-guard", command: "python3", args: ["-B", "scripts/check-cached.py", "generated-ast"] });
    }
    for (const p of engineCheckPlans.tooling.phases) if (PHASE_AREAS[p.label] && touches(PHASE_AREAS[p.label])) add(parallel, { label: p.label, command: p.command, args: p.args });
    if (touches(["packages/oracle-parser"])) {
      add(parallel, { label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"] });
      add(parallel, { label: "archive-parser", command: "node", args: ["--test", "packages/oracle-parser/test/engine-archive-agreement.test.ts"] });
    }
    if (touches(PHASE_AREAS["client-typecheck"])) add(after, clientTypecheck);
  }
  const hasClientTc = (gate && touches(PHASE_AREAS["client-typecheck"])) || after.some(s => s.label === clientTypecheck.label);
  if (!hasClientTc && touches(["packages/game", "packages/game-ui"])) add(parallel, { label: "game-typecheck", command: "npm", args: ["--prefix", "packages/game", "run", "typecheck", "--workspaces=false"] });
  if (touches(["packages/multiverse"])) add(parallel, { label: "multiverse-typecheck", command: "npm", args: ["--prefix", "packages/multiverse", "run", "build", "--workspaces=false"] });
  if (touches(["packages/deck-builder"])) add(parallel, { label: "deck-builder-typecheck", command: "npm", args: ["--prefix", "packages/deck-builder", "run", "build", "--workspaces=false"] });
  return { parallel, after, rustCode };
}

async function runFinish(argv: string[]) {
  const started = performance.now();
  const fail = (msg: string, code = 2) => { console.error(`finish: ${msg}`); process.exitCode = code; };
  let opts: ReturnType<typeof parseFinishArgs>;
  try { opts = parseFinishArgs(argv); } catch (e) { return fail((e as Error).message); }
  if (opts.help) {
    console.log("Usage: npm run finish -- [-m MSG | -F FILE] [-t TITLE] [-b BODY_FILE] [--base main] [--gate] [--no-fmt] [--no-push] [--no-pr] [--log FILE] [--plan] [-- FILES...]");
    console.log("Runs area-selected checks in parallel, commits named/staged files, pushes (never force), and creates/updates a draft PR. Never merges or polls CI.");
    return;
  }
  const git = (args: string[]) => spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  const protectedBranches = new Set(["main", "master", "release", "ship"]);
  const branch = git(["branch", "--show-current"]).stdout.trim();
  if (!branch || protectedBranches.has(branch) || branch === opts.base) return fail(`refusing to run on protected or detached branch: ${branch || "(detached)"}`);
  const baseRef = git(["rev-parse", "--verify", "--quiet", `refs/remotes/origin/${opts.base}`]).status === 0 ? `refs/remotes/origin/${opts.base}` : opts.base;
  // While main is being merged in, its own changes are not this branch's.
  const tip = git(["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).stdout.trim() || "HEAD";
  const mergeBase = git(["merge-base", tip, baseRef]).stdout.trim() || null;
  const relAdd = opts.add.map(f => path.relative(root, path.resolve(process.cwd(), f)).replaceAll(path.sep, "/"));
  for (const f of relAdd) {
    if (f.startsWith("..")) return fail(`file outside repository: ${f}`);
    if (!fs.existsSync(path.join(root, f)) && git(["ls-files", "--error-unmatch", "--", f]).status !== 0) return fail(`path not found: ${f}`);
  }
  if (opts.messageFile && !fs.existsSync(opts.messageFile)) return fail(`message file not found: ${opts.messageFile}`);
  if (opts.bodyFile && (!fs.existsSync(opts.bodyFile) || !fs.readFileSync(opts.bodyFile, "utf8").trim())) return fail(`body file missing or empty: ${opts.bodyFile}`);
  const changed = mergeBase ? [...new Set([
    ...git(["--no-optional-locks", "diff", "--cached", "--name-only", "--no-renames", "-z", mergeBase]).stdout.split("\0"),
    ...git(["--no-optional-locks", "diff", "--name-only", "--no-renames", "-z", mergeBase]).stdout.split("\0"),
    ...relAdd,
  ].filter(Boolean))].sort() : null;
  if (opts.gate) {
    // A gate must cover exactly what gets committed.
    const loose = [...git(["diff", "--name-only", "-z"]).stdout.split("\0"), ...git(["ls-files", "--others", "--exclude-standard", "-z"]).stdout.split("\0").filter(f => /\.(rs|tsx?)$/.test(f))]
      .filter(f => f && !relAdd.some(a => f === a || f.startsWith(`${a}/`)));
    if (loose.length) return fail(`--gate would check edits outside the commit; name, stash or remove: ${loose.slice(0, 10).join(", ")}`);
  }
  const plan = selectFinishSteps(changed, opts.gate);
  const allChecks = ["diff-check", ...plan.parallel.map(s => s.label), ...plan.after.map(s => s.label)];
  if (opts.planOnly) {
    console.log(JSON.stringify({ branch, base: opts.base, changed, gate: opts.gate, checks: allChecks, add: relAdd, willCommit: Boolean(opts.message || opts.messageFile), willPush: !opts.noPush, willPr: !opts.noPush && !opts.noPr }, null, 2));
    return;
  }
  const logPath = opts.logFile ? path.resolve(opts.logFile) : process.env.MTG_FINISH_LOG ? path.resolve(process.env.MTG_FINISH_LOG)
    : path.join(root, "generated", "finish", `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}.log`);
  fs.mkdirSync(path.dirname(logPath), { recursive: true });
  const logFd = fs.openSync(logPath, "w");
  const relLog = path.relative(root, logPath) || logPath;
  const runCmd = (step: FinishStep) => new Promise<{ label: string; code: number; secs: number; output: string; stdout: string }>(resolve => {
    const t0 = performance.now(), chunks: Buffer[] = [], out: Buffer[] = [];
    const proc = spawn(step.command, [...step.args], { cwd: root, env: process.env, stdio: ["ignore", "pipe", "pipe"] });
    proc.stdout.on("data", c => { chunks.push(c); out.push(c); });
    proc.stderr.on("data", c => chunks.push(c));
    proc.on("error", err => resolve({ label: step.label, code: 1, secs: (performance.now() - t0) / 1000, output: `${err.message}\n`, stdout: "" }));
    proc.on("close", code => resolve({ label: step.label, code: code ?? 1, secs: (performance.now() - t0) / 1000, output: Buffer.concat(chunks).toString("utf8"), stdout: Buffer.concat(out).toString("utf8") }));
  });
  let stepsDone = 0;
  const report = (label: string, code: number, secs: number, output: string, detail = "") => {
    fs.writeSync(logFd, `=== ${label} ===\n${output}${output.endsWith("\n") ? "" : "\n"}`);
    if (code === 0) { stepsDone++; console.log(`  ok  ${label} (${secs.toFixed(1)}s)${detail ? ` ${detail}` : ""}`); return true; }
    console.error(`  FAIL ${label} (${secs.toFixed(1)}s, exit ${code})`);
    for (const line of firstErrors(output)) console.error(`    ${line}`);
    console.error(`    full log: ${relLog}`);
    return false;
  };
  try {
    console.log(`finish: ${branch} (${changed ? `${changed.length} changed` : "no merge-base"}, ${opts.gate ? "gate" : "focused"} -> ${allChecks.length} checks); log: ${relLog}`);
    if (!opts.noFmt) {
      const staged = git(["diff", "--cached", "--name-only", "-z"]).stdout.split("\0").filter(Boolean);
      const unstaged = new Set(git(["diff", "--name-only", "-z"]).stdout.split("\0").filter(Boolean));
      const cleanStagedRs = staged.filter(f => f.endsWith(".rs") && !unstaged.has(f) && fs.existsSync(path.join(root, f)));
      const fmtFiles = [...new Set([...relAdd.filter(f => f.endsWith(".rs") && fs.existsSync(path.join(root, f))), ...cleanStagedRs])];
      if (fmtFiles.length) {
        const edition = fs.existsSync(path.join(root, "Cargo.toml")) ? (fs.readFileSync(path.join(root, "Cargo.toml"), "utf8").match(/^edition\s*=\s*"(\d+)"/m)?.[1] ?? "2024") : "2024";
        const cfg = fs.existsSync(path.join(root, "rustfmt.toml")) ? ["--config-path", "rustfmt.toml"] : [];
        const res = await runCmd({ label: "fmt", command: "rustfmt", args: ["--edition", edition, ...cfg, ...fmtFiles] });
        if (!report(res.label, res.code, res.secs, res.output, `(${fmtFiles.length} .rs)`)) return fail("formatting failed", res.code);
        if (cleanStagedRs.length) git(["add", "--", ...cleanStagedRs]);
      }
    }
    const tDiff = performance.now();
    const diffRuns = [git(["diff", "--check", "--cached", ...(mergeBase ? [mergeBase] : [])]), git(relAdd.length ? ["diff", "--check", "--", ...relAdd] : ["diff", "--check"])];
    const diffBad = diffRuns.find(r => r.status !== 0);
    if (!report("diff-check", diffBad?.status ?? 0, (performance.now() - tDiff) / 1000, diffRuns.map(r => `${r.stdout}${r.stderr}`).join(""))) return fail("checks failed before commit/push/PR", diffBad?.status ?? 1);
    const failedLabels: string[] = [];
    let nextIdx = 0;
    await Promise.all(Array.from({ length: Math.min(6, plan.parallel.length) }, async () => {
      while (nextIdx < plan.parallel.length && failedLabels.length === 0) {
        const res = await runCmd(plan.parallel[nextIdx++]);
        if (!report(res.label, res.code, res.secs, res.output)) failedLabels.push(res.label);
      }
    }));
    if (failedLabels.length) return fail(`checks failed in ${failedLabels.join(", ")} (no commit/push/PR)`, 1);
    for (const step of plan.after) {
      const res = await runCmd(step);
      if (!report(res.label, res.code, res.secs, res.output)) return fail(`checks failed in ${res.label} (no commit/push/PR)`, res.code);
    }
    if (git(["config", "--local", "--get", "commit.gpgsign"]).stdout.trim() !== "false") git(["config", "--local", "commit.gpgsign", "false"]);
    if (opts.message || opts.messageFile) {
      if (relAdd.length) { const a = git(["add", "--", ...relAdd]); if (a.status !== 0) return fail(`git add failed: ${a.stderr.trim()}`, a.status ?? 1); }
      if (git(["diff", "--cached", "--quiet"]).status !== 0) {
        const res = await runCmd({ label: "commit", command: "git", args: opts.messageFile ? ["commit", "--quiet", "-F", path.resolve(opts.messageFile)] : ["commit", "--quiet", "-m", opts.message!] });
        if (!report("commit", res.code, res.secs, res.output, git(["log", "-1", "--pretty=%h %s"]).stdout.trim())) return fail("commit failed", res.code);
      } else {
        if (!relAdd.length && git(["diff", "--name-only"]).stdout.trim()) return fail("-m/-F given with unstaged edits and no staged or named files; pass -- <files...> or stage them");
        if (mergeBase && !Number(git(["rev-list", "--count", `${mergeBase}..HEAD`]).stdout.trim())) return fail(`nothing staged and no commits ahead of ${baseRef}`);
        report("commit", 0, 0, "nothing new staged; already committed\n", `${git(["rev-parse", "--short", "HEAD"]).stdout.trim()} (already committed)`);
      }
    }
    if (!opts.noPush) {
      const push = await runCmd({ label: "push", command: "git", args: ["push", "-u", "origin", `HEAD:refs/heads/${branch}`] });
      if (!report("push", push.code, push.secs, push.output, `origin/${branch} (${git(["rev-parse", "--short", "HEAD"]).stdout.trim()})`)) return fail("push failed (re-run safely after fixing)", push.code);
      if (!opts.noPr) {
        const view = await runCmd({ label: "pr-view", command: "gh", args: ["pr", "view", branch, "--json", "number,url,state"] });
        // gh can print hints on stderr, so only stdout is data.
        const pr = view.code === 0 ? JSON.parse(view.stdout) as { number: number; url: string; state: string } : null;
        if (pr && pr.state === "OPEN") {
          if (opts.bodyFile || opts.title) {
            const ed = await runCmd({ label: "pr", command: "gh", args: ["pr", "edit", String(pr.number), ...(opts.title ? ["--title", opts.title] : []), ...(opts.bodyFile ? ["--body-file", path.resolve(opts.bodyFile)] : [])] });
            if (!report("pr", ed.code, ed.secs, ed.output, `#${pr.number} ${pr.url} (updated)`)) return fail("PR update failed", ed.code);
          } else report("pr", 0, view.secs, view.output, `#${pr.number} ${pr.url} (exists)`);
        } else {
          if (!opts.bodyFile) return fail("no open PR for this branch; pass -b/--body-file to create a draft PR");
          const cr = await runCmd({ label: "pr", command: "gh", args: ["pr", "create", "--draft", "--base", opts.base, "--head", branch, "--title", opts.title ?? git(["log", "-1", "--pretty=%s"]).stdout.trim(), "--body-file", path.resolve(opts.bodyFile)] });
          const url = cr.stdout.trim().split(/\s+/).find(w => w.startsWith("http")) ?? cr.stdout.trim();
          if (!report("pr", cr.code, cr.secs, cr.output, `${url} (created draft)`)) return fail("PR creation failed (re-run safely)", cr.code);
        }
      }
    }
    const omit = !opts.gate && plan.rustCode ? "; gate omitted (pass --gate at final commit)" : "";
    console.log(`finish: ok (${stepsDone} steps, ${((performance.now() - started) / 1000).toFixed(1)}s${omit})`);
  } finally { fs.closeSync(logFd); }
}
