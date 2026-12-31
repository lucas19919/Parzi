import { test } from "node:test";
import assert from "node:assert/strict";
import { cycledTab, keyName, tabNamed } from "../src/lib/keys.ts";

const press = (key: string, mods: { ctrl?: boolean; meta?: boolean; shift?: boolean } = {}) =>
  keyName({ key, ctrlKey: !!mods.ctrl, metaKey: !!mods.meta, shiftKey: !!mods.shift });

test("shortcuts need Ctrl or Cmd, except F11", () => {
  assert.equal(press("b"), "");
  assert.equal(press("b", { ctrl: true }), "ctrl+b");
  assert.equal(press("B", { meta: true }), "ctrl+b");
  assert.equal(press("F11"), "f11");
  assert.equal(press("x", { ctrl: true }), "");
});

test("shifted shortcuts and the odd keys get their own names", () => {
  assert.equal(press("T", { ctrl: true, shift: true }), "ctrl+shift+t");
  assert.equal(press("A", { ctrl: true, shift: true }), "ctrl+shift+a");
  assert.equal(press("N", { ctrl: true, shift: true }), "ctrl+shift+n");
  assert.equal(press("X", { ctrl: true, shift: true }), "ctrl+shift+x");
  assert.equal(press("x", { meta: true, shift: true }), "ctrl+shift+x");
  assert.equal(press("n", { ctrl: true }), "");
  assert.equal(press("Tab", { ctrl: true }), "ctrl+tab");
  assert.equal(press("Tab", { ctrl: true, shift: true }), "ctrl+shift+tab");
  assert.equal(press(",", { ctrl: true }), "ctrl+comma");
});

test("Ctrl+Tab wraps around the strip both ways", () => {
  const strip = [{ id: "a" }, { id: "b" }, { id: "c" }];
  assert.equal(cycledTab(strip, "c", 1), "a");
  assert.equal(cycledTab(strip, "a", -1), "c");
  assert.equal(cycledTab(strip, "gone", 1), "a");
  assert.equal(cycledTab(strip, "gone", -1), "c");
  assert.equal(cycledTab([], "a", 1), null);
});

test("a tab is found by id, then whole title, then part of one", () => {
  const t = (id: string, title: string, sessionId?: string) => ({ id, title, sessionId, kind: "session" }) as Parameters<typeof tabNamed>[2];
  const list = [t("t1", "Fix the composer", "s1"), t("t2", "Composer"), t("t3", "Release notes")];
  assert.equal(tabNamed("", list, list[2])?.id, "t3");
  assert.equal(tabNamed("s1", list, list[0])?.id, "t1");
  assert.equal(tabNamed("composer", list, list[0])?.id, "t2");
  assert.equal(tabNamed("notes", list, list[0])?.id, "t3");
  assert.equal(tabNamed("nothing", list, list[0]), undefined);
});
