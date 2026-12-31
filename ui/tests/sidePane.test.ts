import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EMPTY_PANE, INFO_TAB, gainedInfo, keepsPane, opened, paneMode, readPane, reordered, sessionPaneItem, settle, toggledInfo, toggledPane,
  withFront, withItem, withNewTab, withoutItem, withoutTerminals, type PaneState,
} from "../src/lib/sidePane.ts";
import { keyName } from "../src/lib/keys.ts";

const page = { id: "p1", kind: "browser" as const };
const files = { id: "files-1", kind: "files" as const };
const withPage: PaneState = { items: [page], active: "p1" };

test("an old saved pane maps max and open onto one mode", () => {
  assert.equal(readPane({ items: [page], active: "p1", max: true, open: true })?.mode, "maximized");
  assert.equal(readPane({ items: [page], active: "p1", open: true })?.mode, "docked");
  assert.equal(readPane({ items: [], active: INFO_TAB })?.mode, undefined);
  assert.equal(readPane({ items: [], active: INFO_TAB, mode: "closed" })?.mode, "closed");
  assert.equal(readPane("nope"), null);
  assert.deepEqual(readPane({ items: [null, { id: 3 }, page] })?.items, [page]);
});

test("a pane is kept across restarts once it holds something or chose", () => {
  assert.equal(keepsPane(EMPTY_PANE), false);
  assert.equal(keepsPane({ ...EMPTY_PANE, mode: "closed" }), true);
  assert.equal(keepsPane(withPage), true);
});

test("Home and file panes default closed, sessions follow the info default", () => {
  assert.equal(paneMode(withPage, false, true), "closed");
  assert.equal(paneMode(EMPTY_PANE, true, true), "docked");
  assert.equal(paneMode(EMPTY_PANE, true, false), "closed");
  assert.equal(paneMode({ ...EMPTY_PANE, mode: "closed" }, true, true), "closed");
});

test("a pane with no tabs and no info is never open", () => {
  assert.equal(paneMode({ items: [], active: INFO_TAB, mode: "docked" }, false, true), "closed");
  assert.equal(paneMode({ items: [], active: INFO_TAB, mode: "maximized" }, false, true), "closed");
});

test("Session info never fills the window", () => {
  assert.equal(paneMode({ items: [page], active: INFO_TAB, mode: "maximized" }, true, true), "docked");
  assert.equal(paneMode({ items: [page], active: "p1", mode: "maximized" }, true, true), "maximized");
  assert.equal(paneMode({ items: [], active: INFO_TAB, mode: "maximized" }, true, true), "docked");
});

test("closing the last tab on Home folds the pane away", () => {
  const p = withoutItem({ ...withPage, mode: "maximized" }, "p1", false);
  assert.deepEqual(p, { items: [], active: INFO_TAB, mode: "closed" });
});

test("closing the last tab on a session shows its info, docked", () => {
  assert.deepEqual(withoutItem({ ...withPage, mode: "maximized" }, "p1", true), { items: [], active: INFO_TAB, mode: "docked" });
  assert.deepEqual(withoutItem({ ...withPage, mode: "closed" }, "p1", true), { items: [], active: INFO_TAB, mode: "closed" });
});

test("closing the tab in front brings its neighbour forward", () => {
  const p: PaneState = { items: [page, files, { id: "n", kind: "new" }], active: "files-1", mode: "docked" };
  assert.equal(withoutItem(p, "files-1", false).active, "n");
  assert.equal(withoutItem({ ...p, active: "n" }, "n", false).active, "files-1");
  assert.equal(withoutItem(p, "p1", false).active, "files-1");
  assert.equal(withoutItem(p, "missing", false), p);
});

test("a pick in a New tab takes its place", () => {
  const p = withNewTab(withPage, "n1");
  assert.deepEqual(p.items.map((i) => i.id), ["p1", "n1"]);
  const filled = withItem(p, files, { from: "n1" });
  assert.deepEqual(filled.items.map((i) => i.id), ["p1", "files-1"]);
  assert.equal(filled.active, "files-1");
  // There is one files list: picking it again only drops the New tab.
  const again = withItem(withNewTab(filled, "n2"), files, { from: "n2" });
  assert.deepEqual(again.items.map((i) => i.id), ["p1", "files-1"]);
});

test("an untouched New tab is reused", () => {
  const p = withNewTab(withNewTab(withPage, "n1"), "n2");
  assert.deepEqual(p.items.map((i) => i.id), ["p1", "n1"]);
  assert.equal(p.active, "n1");
});

test("an item added in the background leaves the front alone", () => {
  assert.equal(withItem(withPage, files, { front: false }).active, "p1");
  assert.equal(withItem(EMPTY_PANE, files, { front: false }).active, "files-1");
});

test("the front is the first tab, or a fresh New tab", () => {
  assert.equal(withFront({ items: [page, files], active: INFO_TAB }).active, "p1");
  const p = withFront(EMPTY_PANE);
  assert.equal(p.items.length, 1);
  assert.equal(p.items[0].kind, "new");
});

test("Ctrl+B opens to the workspace, jumps from info, closes from a tab", () => {
  const shut: PaneState = { items: [page], active: INFO_TAB, mode: "closed" };
  const open = toggledPane(shut, false);
  assert.deepEqual([open.mode, open.active], ["docked", "p1"]);
  const fromInfo = toggledPane({ ...open, active: INFO_TAB }, true);
  assert.deepEqual([fromInfo.mode, fromInfo.active], ["docked", "p1"]);
  assert.equal(toggledPane(open, true).mode, "closed");
  // On Home with nothing in it, opening brings a New tab, never an empty pane.
  const home = toggledPane({ ...EMPTY_PANE, mode: "closed" }, false);
  assert.equal(home.items[0].kind, "new");
  assert.equal(paneMode(home, false, false), "docked");
});

test("Ctrl+B keeps a full pane full", () => {
  assert.equal(toggledPane({ ...withPage, mode: "maximized" }, false, true).mode, "maximized");
  assert.equal(toggledPane({ ...withPage, mode: "maximized" }, true).mode, "closed");
});

test("Ctrl+J opens to info, jumps to it, closes from it", () => {
  const shut: PaneState = { items: [page], active: "p1", mode: "closed" };
  const open = toggledInfo(shut, false);
  assert.deepEqual([open.mode, open.active], ["docked", INFO_TAB]);
  assert.equal(toggledInfo({ ...open, active: "p1" }, true).active, INFO_TAB);
  assert.equal(toggledInfo(open, true).mode, "closed");
  assert.equal(toggledInfo(open, true, true).mode, "docked");
  assert.equal(toggledInfo(shut, false, false).mode, "closed");
});

test("settle leaves a pane with tabs alone", () => {
  const p = { ...withPage, mode: "docked" as const };
  assert.equal(settle(p, false), p);
});

test("opening keeps a full pane full and opens a closed one", () => {
  assert.equal(opened({ ...withPage, mode: "maximized" }).mode, "maximized");
  assert.equal(opened({ ...withPage, mode: "closed" }).mode, "docked");
  assert.equal(opened(withPage).mode, "docked");
});

test("a fold made on Home is not carried into the session", () => {
  assert.equal(gainedInfo({ ...withPage, mode: "closed" }).mode, undefined);
  assert.equal(gainedInfo({ ...withPage, mode: "docked" }).mode, "docked");
});

test("terminals that are gone leave the pane, from an earlier run of the app too", () => {
  const page: PaneItem = { id: "p1", kind: "browser" };
  const old: PaneItem = { id: "term-tm-1-5", kind: "terminal", terminal: "tm-1" };
  const now: PaneItem = { id: "term-tm-1-9", kind: "terminal", terminal: "tm-1" };
  const p = { items: [page, old, now], active: old.id, mode: "docked" as const };
  const next = withoutTerminals(p, new Set([now.id]), true);
  assert.deepEqual(next.items.map((i) => i.id), ["p1", now.id]);
  assert.equal(next.active, now.id);
  assert.equal(withoutTerminals(next, new Set([now.id]), true), next, "nothing to drop changes nothing");
  assert.equal(withoutTerminals({ items: [old], active: old.id, mode: "docked" }, new Set(), false).mode, "closed");
});

test("a session pane item is one per session and docks open", () => {
  const item = sessionPaneItem("s1", "Fix the parser");
  assert.deepEqual(item, { id: "session-s1", kind: "session", session: "s1", title: "Fix the parser" });
  const p = opened(withItem({ ...EMPTY_PANE, active: INFO_TAB }, item));
  assert.equal(p.mode, "docked");
  assert.equal(p.active, item.id);
  assert.equal(paneMode(p, false, false), "docked");
  assert.equal(sessionPaneItem("s1").title, undefined);
});

test("detaching from the pane keeps every item and reference intact", () => {
  const chat = { id: "chat-1", kind: "chat" as const, session: "side-s" };
  const sess = sessionPaneItem("main-s", "Docked session");
  const p: PaneState = { items: [sess, page, chat], active: sess.id, mode: "docked" };
  const next = withoutItem(p, sess.id, true);
  assert.deepEqual(next.items, [page, chat]);
  assert.equal(next.items[1], chat, "untouched items keep identity (session and draft state)");
  assert.equal(chat.session, "side-s");
  assert.equal(sess.session, "main-s", "the detached item still knows its session to reopen in Main");
  assert.equal(next.mode, "docked");
  assert.equal(next.active, page.id);
});

test("reordering pane items moves only position and keeps the front tab", () => {
  const p: PaneState = { items: [page, files, sessionPaneItem("s1")], active: page.id, mode: "docked" };
  const moved = reordered(p, page.id, 2);
  assert.deepEqual(moved.items.map((i) => i.id), ["files-1", "session-s1", "p1"]);
  assert.equal(moved.active, page.id);
  assert.equal(reordered(p, "missing", 1), p);
  assert.equal(reordered(p, page.id, 0), p);
  assert.deepEqual(reordered(p, files.id, 99).items.map((i) => i.id), ["p1", "session-s1", "files-1"]);
});

test("ctrl+shift+x names the main/side swap shortcut", () => {
  assert.equal(keyName({ key: "X", ctrlKey: true, metaKey: false, shiftKey: true }), "ctrl+shift+x");
  assert.equal(keyName({ key: "x", ctrlKey: false, metaKey: true, shiftKey: true }), "ctrl+shift+x");
  assert.equal(keyName({ key: "x", ctrlKey: true, metaKey: false, shiftKey: false }), "");
  assert.equal(keyName({ key: "X", ctrlKey: false, metaKey: false, shiftKey: true }), "");
});
