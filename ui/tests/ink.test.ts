import { test } from "node:test";
import assert from "node:assert/strict";
import { inkFor, type Pixels } from "../src/lib/ink.ts";

/** A picture 4 wide and 4 high: each row one grey. */
const rows = (...greys: number[]): Pixels => ({
  width: 4,
  height: 4,
  data: greys.flatMap((g) => Array.from({ length: 4 }, () => [g, g, g, 255]).flat()),
});
const frame = { w: 400, h: 400 };

test("text is white on a dark part of the picture and dark on a bright one", () => {
  const pic = rows(10, 10, 240, 240);
  assert.equal(inkFor(pic, frame, { x: 0, y: 0, w: 400, h: 44 }), "light");
  assert.equal(inkFor(pic, frame, { x: 0, y: 320, w: 400, h: 40 }), "dark");
});

test("a middle tone, where both would do, gets white", () => {
  assert.equal(inkFor(rows(130, 130, 130, 130), frame, { x: 0, y: 0, w: 400, h: 44 }), "light");
});

test("a wide window shows the picture's middle, or where it was moved to", () => {
  const pic = rows(240, 10, 10, 240);
  const wide = { w: 400, h: 100 };
  assert.equal(inkFor(pic, wide, { x: 0, y: 0, w: 400, h: 40 }, 0.5), "light");
  assert.equal(inkFor(pic, wide, { x: 0, y: 0, w: 400, h: 40 }, 0), "dark");
});

test("a dark wash over a bright picture turns the text white", () => {
  const pic = rows(200, 200, 200, 200);
  const all = { x: 0, y: 0, w: 400, h: 400 };
  assert.equal(inkFor(pic, frame, all), "dark");
  assert.equal(inkFor(pic, frame, all, 0.5, [0, 0, 0], 0.7), "light");
});
