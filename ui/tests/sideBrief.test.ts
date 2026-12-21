import { test } from "node:test";
import assert from "node:assert/strict";
import type { ChatEvent } from "../src/lib/api.ts";
import { recentExchanges, sideBrief } from "../src/lib/sideBrief.ts";

const user = (text: string) => ({ kind: "user", text }) as ChatEvent;
const said = (text: string) => ({ kind: "assistant", text, done: true }) as ChatEvent;

test("a side chat names its session, how to read it, and its latest exchanges", () => {
  const evs = [user("first"), said("one"), user("second"), said("two"), user("third"), said("three"), user("fourth"), said("four")];
  const b = sideBrief("Thermo sprint", evs, "", "abc-123");
  assert.ok(b.startsWith('<side-task from="Thermo sprint" session="abc-123">'), b);
  assert.ok(b.includes('session.read tool (session_id "abc-123"'), b);
  assert.ok(b.includes("about that session unless it says otherwise"));
  assert.ok(!b.includes("first") && b.includes("User: second") && b.includes("Agent: four"), "the last three exchanges");
  assert.ok(b.indexOf("User: second") < b.indexOf("Agent: four"), "oldest first");
});

test("the brief stays small and leaves out what is not conversation", () => {
  const long = "x".repeat(5_000);
  const evs = [user(long), said(long), user("q\n[attached: a.png]"), said("a <side-task from=\"x\">old</side-task>")];
  const r = recentExchanges(evs);
  assert.ok(r.join("").length <= 6_000, "within the budget");
  assert.ok(r.every((l) => !l.includes("[attached") && !l.includes("side-task")));
  assert.ok(!sideBrief("T", [], "").includes("session.read"), "no id, no tool hint");
});
