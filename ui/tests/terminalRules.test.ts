import test from "node:test";
import assert from "node:assert/strict";
import { bytesOf, homeless, isAppKey, paneIdOf, stateOf, unseenPart, waitingFor, wants, type TerminalInfo } from "../src/lib/terminalRules.ts";

const term = (over: Partial<TerminalInfo> = {}): TerminalInfo => ({
  id: "tm-1", kind: "ask", session: "s1", title: "gh auth login", reason: "", cmd: "gh auth login", cwd: "C:/x",
  running: true, exit: null, stopped: false, started: 5, waiting: null, ...over,
});

test("output is drawn once, however the first read and the events overlap", () => {
  const abc = new Uint8Array([1, 2, 3]);
  assert.deepEqual([...unseenPart(0, 0, abc)], [1, 2, 3]);
  assert.deepEqual([...unseenPart(2, 0, abc)], [3], "the read had two of them already");
  assert.deepEqual([...unseenPart(3, 0, abc)], []);
  assert.deepEqual([...unseenPart(9, 0, abc)], []);
  assert.deepEqual([...unseenPart(3, 8, abc)], [1, 2, 3], "a gap: what is there is still drawn");
  assert.deepEqual([...bytesOf("AP+A")], [0, 255, 128]);
});

test("its state in words", () => {
  assert.equal(stateOf(term({ waiting: "Password:" })).text, "Waiting for you");
  assert.equal(stateOf(term()).text, "Running");
  assert.equal(stateOf(term({ running: false, exit: 0 })).text, "Finished");
  assert.equal(stateOf(term({ running: false, exit: 3 })).text, "Ended with code 3");
  assert.equal(stateOf(term({ running: false, exit: 1, stopped: true })).text, "Stopped");
  assert.equal(wants(term({ waiting: "Password:" })), "Password:");
  assert.equal(wants(term({ waiting: "Password:", reason: "Sign in" })), "Sign in");
  assert.equal(waitingFor([term(), term({ waiting: "?" }), term({ waiting: "?", running: false })]).length, 1);
});

test("what agents and setups open finds a pane, the person's own does not", () => {
  const ask = term();
  const all = [ask, term({ id: "tm-2", kind: "setup", session: null }), term({ id: "tm-3", kind: "shell" }), term({ id: "tm-4", running: false })];
  assert.deepEqual(homeless(all, new Set()).map((t) => t.id), ["tm-1", "tm-2"]);
  assert.deepEqual(homeless(all, new Set([paneIdOf(ask)])).map((t) => t.id), ["tm-2"]);
  assert.notEqual(paneIdOf(ask), paneIdOf(term({ started: 6 })), "tm-1 of the next run of the app is another one");
});

test("a terminal gets its keys, Parzi keeps the few that are not a program's", () => {
  const key = (k: string, over = {}) => isAppKey({ key: k, ctrlKey: false, shiftKey: false, metaKey: false, altKey: false, ...over });
  for (const k of ["c", "b", "j", "l", "w", "r"]) assert.equal(key(k, { ctrlKey: true }), false, `Ctrl+${k}`);
  assert.equal(key("Escape"), false);
  assert.equal(key("Tab"), false);
  assert.equal(key("Tab", { ctrlKey: true }), true);
  assert.equal(key("N", { ctrlKey: true, shiftKey: true }), true);
  assert.equal(key("F11"), true);
  assert.equal(key("@", { ctrlKey: true, altKey: true }), false, "AltGr types");
});
