import test from "node:test";
import assert from "node:assert/strict";
import { findMatchOffsets } from "../src/lib/findInPage.ts";

test("findMatchOffsets finds case-insensitive non-overlapping matches", () => {
  assert.deepEqual(findMatchOffsets("Parzi opens parzi.md in PARZI", "parzi"), [
    { start: 0, end: 5 },
    { start: 12, end: 17 },
    { start: 24, end: 29 },
  ]);
  assert.deepEqual(findMatchOffsets("aaaa", "aa"), [
    { start: 0, end: 2 },
    { start: 2, end: 4 },
  ]);
  assert.deepEqual(findMatchOffsets("hello", ""), []);
  assert.deepEqual(findMatchOffsets("hello", "xyz"), []);
});

test("findMatchOffsets respects the match cap", () => {
  assert.equal(findMatchOffsets("a a a a a", "a", 3).length, 3);
});
