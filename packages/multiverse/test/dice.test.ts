import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addDie, decodePool, DIE_SIDES, POOL_LIMIT, poolDice, poolNotation, poolSize, removeDie, rollPool, subtotals, type DicePool,
} from "../web/src/domain/dice.ts";
import { parseRange, rollInRange } from "../web/src/domain/random.ts";

const draws = (...values: number[]) => {
  let i = 0;
  return () => {
    assert.ok(i < values.length, "the roll asked for more draws than the test supplied");
    return values[i++];
  };
};

test("a pool is built one die at a time and notated smallest die first", () => {
  let pool: DicePool = {};
  for (const sides of [20, 6, 6, 8, 6, 8] as const) pool = addDie(pool, sides);
  assert.equal(poolNotation(pool), "3d6+2d8+1d20");
  assert.equal(poolSize(pool), 6);
  assert.deepEqual(poolDice(pool), [6, 6, 6, 8, 8, 20]);
  pool = removeDie(removeDie(pool, 8), 8);
  assert.equal(poolNotation(pool), "3d6+1d20");
  assert.equal(8 in pool, false, "a type with none left leaves the pool");
  assert.equal(removeDie(pool, 4), pool, "removing an absent die changes nothing");
  assert.equal(poolNotation({}), "");
});

test("the tray holds at most POOL_LIMIT dice", () => {
  let pool: DicePool = {};
  for (let i = 0; i < POOL_LIMIT + 5; i++) pool = addDie(pool, 6);
  assert.equal(poolSize(pool), POOL_LIMIT);
  assert.equal(addDie(pool, 20), pool);
});

test("a stored pool keeps only known dice with whole positive counts, within the limit", () => {
  assert.deepEqual(decodePool({ 6: 3, 20: 1, 7: 2, 8: -1, 10: 1.5, 12: "2" }), { 6: 3, 20: 1 });
  assert.deepEqual(decodePool(null), {});
  assert.deepEqual(decodePool("3d6"), {});
  assert.equal(poolSize(decodePool({ 4: 25, 6: 25, 100: 5 })), POOL_LIMIT);
  assert.deepEqual(decodePool({ 4: 25, 6: 25 }), { 4: 25, 6: 5 });
});

test("rolling a pool rolls every die in order and totals them", () => {
  // rollInRange maps a draw x to 1 + x % sides.
  const roll = rollPool({ 6: 2, 20: 1 }, draws(0, 5, 19));
  assert.deepEqual(roll.dice, [{ sides: 6, value: 1 }, { sides: 6, value: 6 }, { sides: 20, value: 20 }]);
  assert.equal(roll.total, 27);
  assert.deepEqual(subtotals(roll.dice), [{ sides: 6, count: 2, total: 7 }, { sides: 20, count: 1, total: 20 }]);
  assert.deepEqual(rollPool({}).dice, []);
});

test("every die face is reachable and nothing falls outside it", () => {
  for (const sides of DIE_SIDES) {
    const seen = new Set<number>();
    for (let x = 0; x < sides * 2; x++) seen.add(rollInRange({ min: 1, max: sides }, draws(x)));
    assert.deepEqual([...seen].sort((a, b) => a - b), Array.from({ length: sides }, (_, i) => i + 1));
  }
});

test("draws in the biased tail are rejected and redrawn", () => {
  // 2^32 is not a multiple of 6: the top 2^32 % 6 = 4 draws would favour 1-4.
  const top = 2 ** 32 - 1;
  assert.equal(rollInRange({ min: 1, max: 6 }, draws(top, top - 3, 2)), 3);
  // The largest unbiased draw is accepted.
  assert.equal(rollInRange({ min: 1, max: 6 }, draws(top - 4)), 1 + ((top - 4) % 6));
  // A power-of-two die divides 2^32 and never rejects.
  assert.equal(rollInRange({ min: 1, max: 8 }, draws(top)), 8);
  // d100 and d20: the accepted range is a whole number of cycles.
  for (const sides of [20, 100, 12, 10]) {
    const limit = 2 ** 32 - (2 ** 32 % sides);
    assert.equal(limit % sides, 0);
    assert.equal(rollInRange({ min: 1, max: sides }, draws(limit, limit - 1)), sides);
  }
});

test("crypto rolls are uniform across faces", () => {
  const n = 120_000, sides = 6, counts = new Array(sides).fill(0);
  for (let i = 0; i < n; i++) counts[rollInRange({ min: 1, max: sides }) - 1]++;
  const expected = n / sides;
  const chi = counts.reduce((sum, c) => sum + (c - expected) ** 2 / expected, 0);
  // 5 degrees of freedom: p is about 1e-6 above 36, so a fair generator
  // fails this about once in a million runs.
  assert.ok(chi < 36, `chi-square ${chi.toFixed(2)} for counts ${counts.join(", ")}`);
});

test("number ranges stay inclusive and validated", () => {
  assert.deepEqual(parseRange("1", "6"), { min: 1, max: 6 });
  assert.ok("error" in parseRange("6", "1"));
  assert.ok("error" in parseRange("1.5", "6"));
  assert.equal(rollInRange({ min: -3, max: -3 }, draws(123)), -3);
});
