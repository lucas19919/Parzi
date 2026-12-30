import { test } from "node:test";
import assert from "node:assert/strict";
import { keepsEnd } from "../src/lib/follow.ts";

test("the end stays in view when the room changes, and a reader further up is never moved", () => {
  const room = { width: 900, foot: 120 };
  assert.equal(keepsEnd(true, room, { width: 700, foot: 120 }), true);
  assert.equal(keepsEnd(true, room, { width: 900, foot: 160 }), true);
  assert.equal(keepsEnd(true, room, { ...room }), false);
  assert.equal(keepsEnd(false, room, { width: 700, foot: 160 }), false);
});
