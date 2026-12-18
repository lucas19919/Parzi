import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EMPTY_PANE, INFO_TAB, canSplit, columnView, gainedInfo, keepsPane, merged, movedTo, opened, paneMode, picked, readPane, settle,
  toggledInfo, toggledPane,
  withFront, withItem, withNewTab, withoutItem, type PaneState,
} from "../src/lib/sidePane.ts";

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

// Split columns

const plan = { id: "plan-1", kind: "plan" as const };
const two: PaneState = { items: [page, plan], active: "p1", mode: "docked" };

test("a tab moved to a split leaves its neighbour in front of the main column", () => {
  const p = movedTo(two, "p1", "split", true);
  assert.deepEqual(p.split, { ids: ["p1"], active: "p1" });
  assert.equal(p.active, "plan-1");
  assert.deepEqual(columnView(p, "main", true).items.map((i) => i.id), ["plan-1"]);
  assert.deepEqual(columnView(p, "split", true).items.map((i) => i.id), ["p1"]);
});

test("Session info can sit beside a page", () => {
  const p = movedTo({ ...withPage, active: INFO_TAB }, INFO_TAB, "split", true);
  assert.deepEqual(p.split, { ids: [INFO_TAB], active: INFO_TAB });
  assert.equal(p.active, "p1");
  assert.equal(columnView(p, "split", true).hasInfo, true);
  assert.equal(columnView(p, "main", true).hasInfo, false);
  // Ctrl+J finds it there and leaves the page in front of the main column.
  const j = toggledInfo({ ...p, split: { ids: [INFO_TAB], active: INFO_TAB } }, true);
  assert.equal(j.mode, "closed");
});

test("the main column always keeps something", () => {
  assert.equal(canSplit(withPage, "p1", false), false);
  assert.equal(canSplit(withPage, "p1", true), true);
  assert.equal(canSplit(withPage, INFO_TAB, false), false);
  assert.equal(movedTo(withPage, "p1", "split", false), withPage);
});

test("closing the last tab of a split closes the split", () => {
  const p = withoutItem(movedTo(two, "p1", "split", false), "p1", false);
  assert.equal(p.split, undefined);
  assert.equal(p.active, "plan-1");
});

test("emptying the main column takes the split's tabs back", () => {
  const p = withoutItem(movedTo(two, "p1", "split", false), "plan-1", false);
  assert.equal(p.split, undefined);
  assert.equal(p.active, "p1");
  assert.equal(p.mode, "docked");
});

test("a tab dragged back to the main column comes to its front", () => {
  const s = movedTo({ ...two, items: [page, plan, files] }, "p1", "split", false);
  const both = movedTo(s, "files-1", "split", false);
  const back = movedTo(both, "p1", "main", false);
  assert.deepEqual(back.split, { ids: ["files-1"], active: "files-1" });
  assert.equal(back.active, "p1");
});

test("a pick in a split's New tab stays in the split", () => {
  const s = withNewTab(movedTo(two, "p1", "split", false), "n1", "split");
  assert.deepEqual(s.split?.ids, ["p1", "n1"]);
  const filled = withItem(s, files, { from: "n1" });
  assert.deepEqual(filled.split, { ids: ["p1", "files-1"], active: "files-1" });
  assert.equal(filled.active, "plan-1");
});

test("picking a tab fronts it in its own column", () => {
  const s = movedTo({ ...two, items: [page, plan, files] }, "p1", "split", false);
  assert.equal(picked(s, "files-1").active, "files-1");
  assert.equal(picked(s, "p1").split?.active, "p1");
});

test("a split is saved and read back, dropping what is gone", () => {
  const r = readPane({ items: [page, plan], active: "plan-1", split: { ids: ["p1", "gone"], active: "gone" } });
  assert.deepEqual(r?.split, { ids: ["p1"], active: "p1" });
  assert.equal(readPane({ items: [page], active: "p1", split: { ids: ["gone"] } })?.split, undefined);
});

test("merging puts every tab back in one column", () => {
  const m = merged(movedTo(two, "p1", "split", false));
  assert.equal(m.split, undefined);
  assert.deepEqual(columnView(m, "main", false).items.map((i) => i.id), ["p1", "plan-1"]);
});
