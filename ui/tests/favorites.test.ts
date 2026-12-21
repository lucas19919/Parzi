import { test } from "node:test";
import assert from "node:assert/strict";
import { toggled } from "../src/lib/favorites.ts";

test("starring adds a model at the end, starring again takes it off", () => {
  assert.deepEqual(toggled([], "claude/opus"), ["claude/opus"]);
  assert.deepEqual(toggled(["claude/opus"], "codex/gpt"), ["claude/opus", "codex/gpt"]);
  assert.deepEqual(toggled(["claude/opus", "codex/gpt"], "claude/opus"), ["codex/gpt"]);
});
