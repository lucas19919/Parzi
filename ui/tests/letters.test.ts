import assert from "node:assert/strict";
import { test } from "node:test";
import { letterHead, readLetter } from "../src/lib/letters.ts";

test("a message is read as the store keeps it, and nothing else is", () => {
  assert.deepEqual(readLetter('parzi-inter:1 {"from_run":"s1","body":"Hi"}'), { from: "s1", body: "Hi" });
  assert.equal(readLetter("Plan saved: 4 items"), null);
  assert.equal(readLetter("parzi-inter:1 {broken"), null);
});

test("the row says who wrote, or what is over", () => {
  assert.equal(letterHead("s1", false, "Hi", "Side chat").name, "Side chat");
  const wait = letterHead("wait", false, "Waited for PR #12 to merge.\nPR #12: merged.", "");
  assert.deepEqual([wait.before, wait.name, wait.body], ["Done waiting for", "PR #12 to merge", "PR #12: merged."]);
  const child = letterHead("s2", false, 'Session "Write the parser" finished.\nIt works.\nMore: session.read s2', "");
  assert.deepEqual([child.name, child.after, child.body], ["Write the parser", "finished", "It works."]);
});
