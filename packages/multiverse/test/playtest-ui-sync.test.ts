import { test } from "node:test";
import assert from "node:assert/strict";
import { keptUi, rereadUi, tableUi } from "../web/src/features/playtest/uiSync.ts";

const at = (version: number, id = "s") => ({ id, version });

test("a save's echo never takes back a newer local edit", () => {
  // Select A, saved as version 5; the change stream's reread of version 5
  // lands after the user selected B: the local selection stays.
  assert.equal(rereadUi(at(5), at(5), false), "keep");
  // A reread served before a later save landed is older than the table held: ignored whole.
  assert.equal(rereadUi(at(6), at(5), false), "stale");
  // A newer table from elsewhere while a local edit waits to be sent keeps the edit.
  assert.equal(rereadUi(at(5), at(7), true), "keep");
  // A newer table from elsewhere with nothing unsent takes its saved UI.
  assert.equal(rereadUi(at(5), at(7), false), "adopt");
  // The first read and another session take theirs.
  assert.equal(rereadUi(null, at(1), false), "adopt");
  assert.equal(rereadUi(at(9), at(1, "t"), true), "adopt");
});

test("kept UI drops cards that left the table; the open viewer is never saved UI", () => {
  const local = { selected: ["a", "gone"], pinned: "gone", draft: { text: "x", oracle_id: null, request_id: "r" } };
  assert.deepEqual(keptUi(local, { a: {} }), { ...local, selected: ["a"], pinned: null });
  const saved = { ...local, viewer: "graveyard" as const };
  assert.equal("viewer" in tableUi(saved), false);
});
