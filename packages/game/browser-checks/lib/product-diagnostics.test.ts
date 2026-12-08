// Synthetic integration only: no listener, native executable, browser or host.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, lstatSync, chmodSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { createPrivateDiagnostics } from "./product-session-fixture.ts";
import type { GameDiagnosticEvent } from "../../shared/contracts.ts";

type Stored = GameDiagnosticEvent & { sequence: number; at_ms: number };
const parent = () => mkdtempSync(join(tmpdir(), "private-product-diagnostics-"));
const read = (path: string) => JSON.parse(readFileSync(path, "utf8")) as { version: number; events: Stored[] };

test("fixture artifact remains bounded/private and retains initial failure plus latest cleanup after event flood", () => {
  const directory = parent(), sink = createPrivateDiagnostics(directory), game_id = "a".repeat(32);
  sink.diagnostic({ source: "coordinator", game_id, stage: "status", phase: "operation", cause: "deadline" });
  for (let n = 0; n < 1000; n++) sink.diagnostic({ source: "adapter", game_id, stage: "status", cause: "token_mismatch", attempt: (n % 4 + 1) as 1 | 2 | 3 | 4 });
  sink.diagnostic({ source: "coordinator", game_id, stage: "stop", phase: "cleanup", cause: "adapter_failure" });
  const saved = read(sink.path);
  assert.equal(saved.version, 1); assert.equal(saved.events.length, 10);
  assert.equal(saved.events[0]!.cause, "deadline"); assert.equal(saved.events.at(-1)!.cause, "adapter_failure");
  assert.equal(lstatSync(join(directory, "diagnostics")).mode & 0o777, 0o700);
  assert.equal(lstatSync(sink.path).mode & 0o777, 0o600); assert.ok(lstatSync(sink.path).size <= 262_144);
  assert.deepEqual(readdirSync(join(directory, "diagnostics")), ["lifecycle.json"]);
  assert.equal(saved.events.every((row, i, all) => Number.isSafeInteger(row.at_ms) && (i === 0 || row.sequence > all[i - 1]!.sequence)), true);
  // Unknown fields are discarded, never serialized; unknown strings are refused.
  sink.diagnostic({ source: "adapter", game_id, stage: "status", cause: "private_file", error: "unsafe raw body", headers: "unsafe", token: "unsafe", url: "unsafe" } as GameDiagnosticEvent);
  sink.diagnostic({ source: "adapter", game_id, stage: "unsafe", cause: "unsafe" } as unknown as GameDiagnosticEvent);
  sink.diagnostic({ source: "adapter", game_id: "unsafe", stage: "status", cause: "private_file" });
  assert.equal(readFileSync(sink.path, "utf8").includes("unsafe"), false);
  assert.deepEqual(Object.keys(read(sink.path).events.at(-1)!).sort(), ["at_ms", "cause", "game_id", "sequence", "source", "stage"]);
  // A failed disk/privacy check is inert and does not repair/write a public file.
  chmodSync(sink.path, 0o644);
  const before = readFileSync(sink.path, "utf8");
  assert.doesNotThrow(() => sink.diagnostic({ source: "coordinator", game_id, stage: "stop", phase: "cleanup", cause: "deadline" }));
  assert.equal(readFileSync(sink.path, "utf8"), before);
});
test("expanded closed shapes retain the 256-shape/512-event/256KiB cap and private modes", () => {
  const directory = parent(), sink = createPrivateDiagnostics(directory), game_id = "a".repeat(32);
  let shapes = 0;
  for (const file_scope of ["bootstrap_guard", "bootstrap_seat", "status"] as const) {
    for (const file_step of ["guard", "lstat", "metadata", "read"] as const) {
      for (const file_check of ["identity", "lifecycle", "owner", "links", "type", "mode", "size"] as const) {
        for (const file_links of ["zero", "one", "multiple", "invalid"] as const) {
          shapes++;
          const event = { source: "adapter", game_id, stage: "status", cause: "private_file", file_scope, file_step, file_check, file_links } as const;
          sink.diagnostic(event); sink.diagnostic(event);
        }
      }
    }
  }
  assert.ok(shapes > 256);
  const saved = read(sink.path);
  assert.equal(saved.events.length, 512);
  assert.ok(lstatSync(sink.path).size <= 262_144);
  assert.equal(lstatSync(directory).mode & 0o777, 0o700);
  assert.equal(lstatSync(join(directory, "diagnostics")).mode & 0o777, 0o700);
  assert.equal(lstatSync(sink.path).mode & 0o777, 0o600);
  assert.equal(lstatSync(sink.path).nlink, 1);
  assert.deepEqual(readdirSync(join(directory, "diagnostics")), ["lifecycle.json"]);
  // Existing shapes can still update latest after the shape cap is reached.
  sink.diagnostic({ source: "adapter", game_id: "b".repeat(32), stage: "status", cause: "private_file",
    file_scope: "bootstrap_guard", file_step: "guard", file_check: "identity", file_links: "zero" });
  assert.equal(read(sink.path).events.at(-1)!.game_id, "b".repeat(32));
});
