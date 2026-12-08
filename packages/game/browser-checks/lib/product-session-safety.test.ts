import test from "node:test";
import assert from "node:assert/strict";
import { prepareCommand, parsePreparedCommand } from "@multiverse/game-server-sdk";
import { ObserverAudit, SubmissionAudit, waitForUiRead, boundedRetryAfter } from "./product-session-safety.ts";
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
