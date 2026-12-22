import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MAX_ATTACH,
  mentionQuery,
  mergeAttachments,
  placeholderFor,
  slashMatches,
  slashQueryOf,
  stepIndex,
  usageRow,
  withMention,
} from "../src/lib/omnibar/logic.ts";

test("a slash alone in the field asks for a command, anything more doesn't", () => {
  assert.equal(slashQueryOf("/"), "");
  assert.equal(slashQueryOf("  /Comp "), "comp");
  assert.equal(slashQueryOf("/compact now"), null);
  assert.equal(slashQueryOf("hello /new"), null);
  assert.deepEqual(slashMatches(null), []);
  assert.deepEqual(slashMatches("f").map((c) => c.name), ["fork"]);
  assert.equal(slashMatches("").length, 7);
});

test("arrow keys wrap round the list both ways", () => {
  assert.equal(stepIndex(3, 2, 1), 0);
  assert.equal(stepIndex(3, 0, -1), 2);
  assert.equal(stepIndex(3, 1, 1), 2);
  assert.equal(stepIndex(0, 0, 1), 0);
});

test("an @ at the field's end looks up the last part of the path typed", () => {
  assert.equal(mentionQuery("see @src/li"), "li");
  assert.equal(mentionQuery("see @"), "");
  assert.equal(mentionQuery("see @src/"), "");
  assert.equal(mentionQuery("see @src then"), null);
  assert.equal(mentionQuery("no mention"), null);
  assert.equal(withMention("see @src/li", "src/lib/a.ts"), "see @src/lib/a.ts ");
});

test("attachments come in relative to the folder, once each, up to the limit", () => {
  assert.deepEqual(mergeAttachments([], ["C:/p/a.ts", "C:/p\\b.ts", "D:/o.ts"], "C:/p"), { next: ["a.ts", "b.ts", "D:/o.ts"], over: false });
  assert.deepEqual(mergeAttachments(["a.ts"], ["C:/p/a.ts"], "C:/p"), { next: null, over: false });
  const full = Array.from({ length: MAX_ATTACH - 1 }, (_, i) => `f${i}`);
  const r = mergeAttachments(full, ["x", "y"], "");
  assert.equal(r.over, true);
  assert.equal(r.next?.length, MAX_ATTACH);
  assert.equal(r.next?.at(-1), "x");
});

test("the usage tooltip names each window with its reset", () => {
  const now = 1_000_000_000_000;
  assert.equal(usageRow({ label: "Session", used_percent: 41.6 }, now), "Session 42%");
  assert.equal(usageRow({ label: "Weekly", used_percent: 80, resets_at: now / 1000 + 7200 }, now), "Weekly 80% · resets in 2 h");
});

test("the placeholder says what sending does now", () => {
  const base = { hint: "", quotes: 0, streaming: false, where: false };
  assert.equal(placeholderFor({ ...base, hint: "Answer the plan" }), "Answer the plan");
  assert.equal(placeholderFor({ ...base, quotes: 1, streaming: true }), "Ask about this");
  assert.equal(placeholderFor({ ...base, quotes: 2 }), "Ask about these");
  assert.equal(placeholderFor({ ...base, streaming: true }), "Queue a message for when it's done");
  assert.equal(placeholderFor({ ...base, where: true }), "Describe a task or ask a question");
  assert.equal(placeholderFor(base), "Ask anything");
});
