import test from "node:test";
import assert from "node:assert/strict";
import {
  flushReaderScroll,
  loadReaderScroll,
  pruneScrollMap,
  resetReaderScrollCache,
  saveReaderScroll,
  scrollKey,
} from "../src/lib/readerScroll.ts";

function withMockStorage(fn: () => void) {
  const store = new Map<string, string>();
  const prev = (globalThis as { localStorage?: unknown }).localStorage;
  (globalThis as { localStorage: unknown }).localStorage = {
    getItem: (k: string) => (store.has(k) ? store.get(k)! : null),
    setItem: (k: string, v: string) => store.set(k, String(v)),
    removeItem: (k: string) => store.delete(k),
  };
  resetReaderScrollCache();
  try {
    fn();
  } finally {
    resetReaderScrollCache();
    (globalThis as { localStorage?: unknown }).localStorage = prev;
  }
}

test("scrollKey normalizes slashes and Windows drive case", () => {
  assert.equal(scrollKey("D:\\Repos\\Parzi\\README.md"), "d:/repos/parzi/readme.md");
  assert.equal(scrollKey("d:/repos/parzi/readme.md"), "d:/repos/parzi/readme.md");
  assert.equal(scrollKey("/home/me/Notes/A.md"), "/home/me/Notes/A.md");
  assert.equal(scrollKey("notes\\plan.md"), "notes/plan.md");
});

test("reader scroll persists across reloads and clears at top", () => {
  withMockStorage(() => {
    saveReaderScroll("D:\\Docs\\Guide.md", 420.6, 1000);
    flushReaderScroll();
    resetReaderScrollCache();
    assert.equal(loadReaderScroll("d:/docs/guide.md"), 421);

    saveReaderScroll("D:\\Docs\\Guide.md", 0, 2000);
    flushReaderScroll();
    resetReaderScrollCache();
    assert.equal(loadReaderScroll("D:\\Docs\\Guide.md"), 0);
  });
});

test("pruneScrollMap keeps only the newest entries", () => {
  const map = {
    a: { top: 10, at: 1 },
    b: { top: 20, at: 3 },
    c: { top: 30, at: 2 },
  };
  assert.deepEqual(Object.keys(pruneScrollMap(map, 2)).sort(), ["b", "c"]);
});
