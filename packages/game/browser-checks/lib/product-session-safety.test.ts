import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { prepareCommand, parsePreparedCommand } from "@multiverse/game-server-sdk";
import { ObserverAudit, SubmissionAudit, discoverWithRateRecovery, waitForUiRead, boundedRetryAfter } from "./product-session-safety.ts";
test("observed submit429/execution404 permits only the saved SDK bytes and resolves once after consumed", () => {
  const command = prepareCommand({ protocol_version: 2, command_id: "a".repeat(32), expected_revision: "7",
    command: { kind: "decision", token:"v0-d0",answer:{answer:"pay",pay:{step:"finish",undo_on_failure:true}} } });
  const original = { revision: "7", token: "v0-d0", binding: { match: "private-fixture", seat: "0" }, response: {answer:"pay",pay:{step:"finish",undo_on_failure:true}} };
  const ledger = new SubmissionAudit<typeof original>();
  const id = command.envelope.command_id;
  assert.equal(ledger.attempt(id, command.exactBody, original).replay, false);
  original.token = "must-not-replace-original";
  ledger.rateLimited(id, 10);
  assert.throws(() => ledger.resolve(id), /unproven_command_resolution/);
  ledger.missing(id); // Missing is permission for identical delivery, never settlement.
  assert.equal(ledger.resolutions, 0); assert.equal(ledger.active, id);
  const replay = ledger.attempt(id, command.exactBody);
  assert.equal(replay.replay, true); assert.equal(replay.original.token, "v0-d0");
  assert.equal(parsePreparedCommand(command.exactBody).envelope.expected_revision, replay.original.revision);
  assert.deepEqual(replay.original.response, {answer:"pay",pay:{step:"finish",undo_on_failure:true}});
  assert.deepEqual(replay.original.binding, { match: "private-fixture", seat: "0" });
  ledger.accepted(id); assert.throws(() => ledger.resolve(id), /unproven_command_resolution/);
  ledger.consumed(id); ledger.consumed(id); ledger.resolve(id);
  assert.equal(ledger.records.size, 1); assert.equal(ledger.attempts, 2); assert.equal(ledger.replays, 1);
  assert.equal(ledger.resolutions, 1); assert.equal(ledger.recovered, 1); assert.equal(ledger.active, null);
  assert.throws(() => ledger.resolve(id), /unproven_command_resolution/);
});

test("submission replay rejects changed bytes/ID, missing causal evidence and post-resolution duplicates", () => {
  for (const fault of ["changed_bytes", "new_id", "no429", "no404", "new_intent", "reused404", "consumed"]) {
    const ledger = new SubmissionAudit<{ token: string }>(); ledger.attempt("original", "exact-body", { token: "original-context" });
    if (fault !== "no429") ledger.rateLimited("original", 0);
    if (fault !== "no404") ledger.missing("original");
    if (fault === "reused404") ledger.attempt("original", "exact-body");
    if (fault === "consumed") { ledger.accepted("original"); ledger.consumed("original"); ledger.resolve("original"); }
    assert.throws(() => ledger.attempt(fault === "new_id" ? "replacement" : "original",
      fault === "changed_bytes" ? "different-context-or-payload" : "exact-body", fault === "new_intent" || fault === "new_id" ? { token: "new" } : undefined));
  }
  const bounded = new SubmissionAudit<object>(); bounded.attempt("id", "bytes", {});
  for (let attempt = 1; attempt < 5; attempt++) { bounded.rateLimited("id", 0); bounded.missing("id"); bounded.attempt("id", "bytes"); }
  bounded.rateLimited("id", 0); bounded.missing("id");
  assert.throws(() => bounded.attempt("id", "bytes"), /submission_attempt_bound/);
});

const freshStaleCounts = () => ({ native: 0, local: 0, started: 0, ready: 0, freshGenerations: 0,
  contextChanges: 0, tokenChanges: 0, cursorChanges: 0, maxClicks: 0, exhausted: 0 });
test("actual browser disabled-click invalidation never dispatches the old candidate", async () => {
  // Unauthenticated driver fault probe only; no product/native responses or
  // metadata are substituted. Plain Playwright captures no artifacts.
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage(); let queries = 0; const clicked: string[] = [];
    const result = await discoverWithRateRecovery({ allowed: true, end: Date.now() + 2_000, now: Date.now,
      healthy: async () => {}, capture: () => queries, rateCount: () => 0, recovered: async () => 0,
      normalStale: { counts: freshStaleCounts(), ready: async () => {}, changed: (a, b) => ({ token: a !== b, cursor: false }) },
      discover: async () => {
        const candidate = ++queries === 1 ? "old" : "fresh";
        await page.setContent(`<button ${candidate === "old" ? "disabled" : ""} onclick="this.dataset.clicked='true'">${candidate}</button>`);
        return { phase: "complete", value: candidate };
      },
      use: async (_context, candidate) => {
        const button = page.getByRole("button", { name: candidate, exact: true });
        try { await button.click({ timeout: candidate === "old" ? 50 : 1_000 }); }
        catch (error) { assert.equal((error as Error).name, "TimeoutError"); assert.equal(await button.getAttribute("data-clicked"), null); return false; }
        assert.equal(await button.getAttribute("data-clicked"), "true"); clicked.push(candidate); return true;
      },
    }, { handled: 0, started: 0, ready: 0, freshDiscoveries: 0 });
    assert.equal(queries, 2); assert.deepEqual(clicked, ["fresh"]); assert.equal(result.value, "fresh");
  } finally { await browser.close(); }
});
test("normal stale and rate recovery share three total UI discovery clicks, then fail typed", async () => {
  for (const withRate of [false, true]) {
    const counts = freshStaleCounts(); let calls = 0, ready = 0;
    const rate = { handled: 0, started: 0, ready: 0, freshDiscoveries: 0 };
    await assert.rejects(discoverWithRateRecovery({ allowed: true, end: Date.now() + 1_000, now: Date.now,
      healthy: async () => {}, capture: () => calls, rateCount: () => withRate ? 1 : 0, recovered: async () => 1,
      normalStale: { counts, ready: async () => { ready++; }, changed: (a, b) => ({ token: a !== b, cursor: false }) },
      discover: async () => { calls++; return { phase: "stale", value: "never-return", nativeStale: true }; },
    }, rate), /persistent_discovery_stale/);
    assert.equal(calls, 3); assert.equal(counts.exhausted, 1); assert.equal(counts.maxClicks, 3);
    assert.equal(counts.native, 3); assert.equal(ready, withRate ? 1 : 2); assert.equal(rate.started, withRate ? 1 : 0);
  }
});
test("actual checker wait allows a 35s read cooldown but never treats it as command consumption", async () => {
  for (const [rate, consumedAt, end, failure] of [
    [true, 36_000, 100_000, ""], [false, 36_000, 100_000, "still_unknown"],
    [true, Infinity, 100_000, "still_unknown"], [true, 36_000, 30_000, "still_unknown"],
  ] as const) {
    let now = 0, extended = 0;
    const work = waitForUiRead({ end, code: "still_unknown", now: () => now, healthy: () => {},
      ratePending: () => rate && now >= 1_000, onCooldown: () => { extended++; },
      // This simulates only arrival of the observed consumed receipt. A saved
      // journal stays unresolved until that explicit predicate becomes true.
      predicate: async () => now >= consumedAt, wait: async () => { now += 1_000; },
    });
    if (failure) { await assert.rejects(work, new RegExp(failure)); assert.equal(now, Math.min(end, rate ? 90_000 : 20_000)); }
    else { assert.equal(await work, true); assert.equal(now, consumedAt); }
    assert.equal(extended, rate ? 1 : 0);
  }
});
test("checker recovery has a deadline and finite rediscoveries even under repeated real rate evidence", async () => {
  let rates = 0, calls = 0;
  const counts = { handled: 0, started: 0, ready: 0, freshDiscoveries: 0 };
  await assert.rejects(discoverWithRateRecovery({ allowed: true, end: Date.now() + 1_000, now: Date.now,
    healthy: async () => {}, capture: () => "context", rateCount: () => rates,
    discover: async () => { rates++; calls++; return { phase: "stale", value: "unsafe" }; }, recovered: async () => rates,
  }, counts), /persistent_rate_recovery/);
  assert.equal(calls, 3); assert.equal(counts.started, 2);
  const stalled = { handled: 0, started: 0, ready: 0, freshDiscoveries: 0 };
  await assert.rejects(discoverWithRateRecovery({ allowed: true, end: Date.now() + 20, now: Date.now,
    healthy: async () => {}, capture: () => "context", rateCount: () => 1,
    discover: async () => ({ phase: "stale", value: "unsafe" }), recovered: async () => new Promise<number>(() => {}),
  }, stalled), /rate_recovery_deadline/);
  assert.equal(stalled.started, 1); assert.equal(stalled.ready, 0); assert.equal(stalled.freshDiscoveries, 0);
});

test("Retry-After receipts retain only bounded seconds, never raw header contents", () => {
  const now = Date.parse("2026-11-15T00:00:00Z");
  assert.equal(boundedRetryAfter("35", now), 35);
  assert.equal(boundedRetryAfter("Sun, 15 Nov 2026 00:00:35 GMT", now), 35);
  for (const value of [null, "private header contents", "61", "-1", "999999999999999999999", "Sun, 15 Nov 2026 00:02:00 GMT"]) assert.equal(boundedRetryAfter(value, now), null);
});
test("late context/schema failures, nested observers and page errors defeat final acceptance", async () => {
  const audit = new ObserverAudit();
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  audit.track(async () => { await held; audit.track(async () => { throw Error("late_context"); }); });
  assert.equal(audit.verdict("", true).passed, true);
  audit.closing = true; release(); await audit.drain(1_000);
  assert.equal(audit.verdict("", true).passed, false);
  const schema = new ObserverAudit(); schema.closing = true;
  schema.track(async () => { await schema.json({ json: async () => { throw new SyntaxError("late_schema"); }, request: () => ({ failure: () => ({ errorText: "net::ERR_ABORTED" }) }) }); });
  await schema.drain(1_000); assert.equal(schema.protocolFailed, true);
  const page = new ObserverAudit(); page.closing = true;
  page.track(async () => { page.pageErrors++; }); await page.drain(1_000);
  assert.equal(page.verdict("", true).failure, "page_error");
});
