import { test } from "node:test";
import assert from "node:assert/strict";
import { approvalNotice, clip, endedNotice, nextOf, questionNotice, requestNotice } from "../src/lib/noticeRules.ts";
import type { ApprovalCall } from "../src/lib/api.ts";

const call = (over: Partial<ApprovalCall> = {}): ApprovalCall => ({
  id: "c", name: "shell.exec", session: "s", args: {}, action: "run a command", detail: "npm test", detail_kind: "command", ...over,
});
const actions = (n: { buttons: { action: string }[] }) => n.buttons.map((b) => b.action);

test("a command that shows whole can be allowed from the notification", () => {
  const n = approvalNotice(call());
  assert.deepEqual(n.lines, ["Wants to run a command", "npm test"]);
  assert.deepEqual(actions(n), ["allow", "deny", "open"]);
  assert.match(approvalNotice(call({ note: "Outside this session's folder." })).lines[1], /Outside/);
});

test("what does not show whole can only be opened or denied", () => {
  const partly = [
    call({ detail: `echo ok; ${"x".repeat(200)}` }),
    call({ detail: "a\nb\nc" }),
    call({ detail: "" }),
    call({ detail: "some words", detail_kind: "text" }),
    call({ detail: "echo \u202egnp.exe" }),
    call({ detail: "echo a\u200bb" }),
    call({ detail: "x".repeat(100), note: "Outside this session's folder." }),
  ];
  for (const c of partly) assert.deepEqual(actions(approvalNotice(c)), ["open", "deny"], JSON.stringify(c.detail));
});

test("a question offers its few short options, a box when it has none, or Parzi", () => {
  const n = questionNotice("Which one?", ["Blue", "Red"]);
  assert.deepEqual(n.buttons.map((b) => [b.action, b.label]), [["option:0", "Blue"], ["option:1", "Red"], ["open", "Open"]]);
  assert.equal(n.reply, undefined);
  assert.equal(questionNotice("What is it called?", []).reply, "Your answer");
  assert.deepEqual(actions(questionNotice("Which?", ["a", "b"], true)), ["open"]);
  assert.deepEqual(actions(questionNotice("Which?", ["a", "b", "c", "d"])), ["open"]);
  assert.deepEqual(actions(questionNotice("Which?", ["a", "x".repeat(40)])), ["open"]);
  const long = questionNotice("why ".repeat(80), []);
  assert.equal(long.reply, undefined);
  assert.deepEqual(actions(long), ["open"]);
});

test("a file needs Parzi, text does not", () => {
  assert.equal(requestNotice("The logo", "image").reply, undefined);
  assert.equal(requestNotice("The name", "text").reply, "Your answer");
});

test("an end says how, and the reply's start without its marks, capped to 10 words", () => {
  assert.deepEqual(endedNotice("done", "**Fixed** the [test](x.ts)\nand `more`").lines, ["Finished", "Fixed the test and more"]);
  assert.deepEqual(endedNotice("done", "").lines, ["Finished"]);
  assert.deepEqual(
    endedNotice("done", "One two three four five six seven eight nine ten eleven twelve.").lines,
    ["Finished", "One two three four five six seven eight nine ten…"],
  );
  assert.deepEqual(
    endedNotice("done", "Built the sidebar. Here is a huge second paragraph with lots of detail.").lines,
    ["Finished", "Built the sidebar."],
  );
  assert.equal(clip("a".repeat(10), 5), "aaaa…");
});

test("the next one waiting goes round, from anywhere", () => {
  assert.equal(nextOf([], "a"), null);
  assert.equal(nextOf(["a", "b", "a"], null), "a");
  assert.equal(nextOf(["a", "b"], "a"), "b");
  assert.equal(nextOf(["a", "b"], "b"), "a");
  assert.equal(nextOf(["a"], "a"), "a");
  assert.equal(nextOf(["a", "b"], "elsewhere"), "a");
});
