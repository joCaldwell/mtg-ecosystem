import assert from "node:assert/strict";
import test from "node:test";
import { attachmentTree, decodeHandles, encodeHandles } from "../src/play-model.ts";

const card = (id, attachments = []) => ({ id, face: { name: id }, attachments });

test("an attachment chain tucks every link under the host", () => {
  // A attached to B, B attached to C: C hosts B, B hosts A.
  const c = card("C", [card("B", [card("A")]), card("D")]);
  assert.deepEqual(attachmentTree(c).map(({ id }) => id), ["B", "A", "D"]);
});

test("slot handles survive spaces and other separators", () => {
  const ids = ["plain", "with space", "a%20b", "ü"];
  assert.deepEqual(decodeHandles(encodeHandles(ids)), ids);
  assert.deepEqual(decodeHandles(undefined), []);
});
