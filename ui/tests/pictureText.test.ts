import { test } from "node:test";
import assert from "node:assert/strict";
import { pictureAt, picturesWritten, samePath, withoutHalfPicture } from "../src/lib/pictureText.ts";

test("a picture's path may hold spaces, brackets and backslashes", () => {
  const src = "![Diesel [1], $p$](C:\\TUM\\WS 2026 (new)\\.out\\p_128.png) next";
  assert.deepEqual(pictureAt(src, 0), { caption: "Diesel [1], $p$", path: "C:\\TUM\\WS 2026 (new)\\.out\\p_128.png", length: src.length - 5 });
  assert.equal(pictureAt('![a](shots/a.svg "Title")', 0)?.path, "shots/a.svg");
  assert.equal(pictureAt("![b](<file:///C:/x%20y/b.JPG>)", 0)?.path, "file:///C:/x%20y/b.JPG");
});

test("pictures from the web and links are not local pictures", () => {
  assert.equal(pictureAt("![a](https://example.com/x.png)", 0), null);
  assert.equal(pictureAt("![a](https://example.com/x.png) and [b](C:\\c.png)", 0), null);
  assert.equal(pictureAt("![a](data:image/png;base64,x.png)", 0), null);
  assert.equal(pictureAt("![an aside] and [a link](C:\\e.png)", 0), null);
});

test("the pictures in a text are listed in one spelling, code left out", () => {
  const text = "![a](C:\\X\\A b.png) ![b](shots/b.png)\n\n```md\n![no](C:/no.png)\n```\n\n![c](file:///C:/x/c%20d.png)";
  assert.deepEqual(picturesWritten(text), ["c:/x/a b.png", "shots/b.png", "c:/x/c d.png"]);
  assert.equal(samePath("C:\\X\\A b.png"), samePath("file:///c:/x/a%20b.png"));
});

test("a picture still being written does not show its brackets", () => {
  assert.equal(withoutHalfPicture("Look:\n\n![The loop](C:\\TUM\\WS (new)\\pa"), "Look:\n\n");
  assert.equal(withoutHalfPicture("Look: ![The"), "Look: ");
  const whole = "![The loop](C:/a.png)";
  assert.equal(withoutHalfPicture(whole), whole);
  assert.equal(withoutHalfPicture("![web](https://example.com/a.png)"), "![web](https://example.com/a.png)");
  assert.equal(withoutHalfPicture("![odd\nnext line"), "![odd\nnext line");
});
