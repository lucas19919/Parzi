import { test } from "node:test";
import assert from "node:assert/strict";
import { takeSessionModel } from "../src/lib/composerModel.ts";
import type { TabComposerState } from "../src/lib/tabs.ts";

const composer = (model: string): TabComposerState => ({ input: "", mode: "build", model, effort: "medium", attachments: [] });

test("a model picked and not sent yet survives coming back to the session", () => {
  const c = composer("");
  assert.equal(takeSessionModel(c, "opencode/argon"), true, "opening the session takes its model");
  assert.equal(c.model, "opencode/argon");
  c.model = "antigravity/gemini-helium";
  assert.equal(takeSessionModel(c, "opencode/argon"), false, "shown again, same session model");
  assert.equal(c.model, "antigravity/gemini-helium");
});

test("a session that moved to another model brings the composer along", () => {
  const c = composer("claude/opus");
  takeSessionModel(c, "claude/opus");
  assert.equal(takeSessionModel(c, "codex/gpt"), true);
  assert.equal(c.model, "codex/gpt");
  assert.equal(takeSessionModel(c, undefined), false, "no model on record changes nothing");
});
