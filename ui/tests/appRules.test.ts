import { test } from "node:test";
import assert from "node:assert/strict";
import {
  ABS_PATH,
  IS_MD,
  familyActive,
  heldRowsOf,
  hostSessionOf,
  keepThread,
  pagePatch,
  problemReportUrl,
  recentFolderOf,
  restedThreads,
  sameDocId,
  settingsSectionFor,
  whereNow,
} from "../src/lib/appRules.ts";
import { pageTab, sessionTab } from "../src/lib/tabs.ts";

const meta = (id: string, over: Record<string, unknown> = {}) =>
  ({ id, title: id, status: "idle", cwd: "", parent_id: null, updated: "2026-01-01", model: "", ...over }) as never;

test("familyActive counts running or queued sessions below the shown one, at any depth", () => {
  const threads = [
    meta("root"),
    meta("a", { parent_id: "root", status: "active" }),
    meta("b", { parent_id: "a", status: "queued" }),
    meta("c", { parent_id: "a" }),
    meta("d", { parent_id: "c" }),
    meta("other", { status: "active" }),
  ];
  assert.equal(familyActive(threads, "root", new Set()), 2);
  assert.equal(familyActive(threads, "root", new Set(["d"])), 3);
  assert.equal(familyActive(threads, "a", new Set()), 1);
  assert.equal(familyActive(threads, null, new Set(["d"])), 0);
});

test("familyActive does not count the shown session itself, and stops on a loop", () => {
  const threads = [meta("x", { parent_id: "y", status: "active" }), meta("y", { parent_id: "x", status: "active" })];
  assert.equal(familyActive(threads, "x", new Set()), 1);
  assert.equal(familyActive(threads, "z", new Set()), 0);
});

test("hostSessionOf finds the nearest ancestor with a session tab", () => {
  const threads = [meta("root"), meta("a", { parent_id: "root" }), meta("b", { parent_id: "a" })];
  const tabs = [sessionTab("root"), pageTab("https://example.com")];
  assert.equal(hostSessionOf(threads, tabs, "b"), "root");
  assert.equal(hostSessionOf(threads, [...tabs, sessionTab("a")], "b"), "a");
  assert.equal(hostSessionOf(threads, tabs, "root"), null);
  assert.equal(hostSessionOf(threads, [], "b"), null);
});

test("recentFolderOf takes the newest top-level session outside scratch folders", () => {
  const threads = [
    meta("old", { cwd: "C:/old", updated: "2026-01-01" }),
    meta("new", { cwd: "C:/new", updated: "2026-03-01" }),
    meta("scratch", { cwd: "C:/tmp/Scratch-1", updated: "2026-05-01" }),
    meta("child", { cwd: "C:/child", updated: "2026-06-01", parent_id: "new" }),
    meta("none", { updated: "2026-07-01" }),
  ];
  assert.equal(recentFolderOf(threads), "C:/new");
  assert.equal(recentFolderOf([]), undefined);
});

test("sameDocId ignores slash style and drive-path case", () => {
  assert.equal(sameDocId("C:\\Src\\a.md", "c:/src/a.md"), true);
  assert.equal(sameDocId("notes/a.md", "notes/A.md"), false);
  assert.equal(sameDocId(undefined, "a.md"), false);
});

test("IS_MD and ABS_PATH tell markdown and disk paths", () => {
  assert.equal(IS_MD.test("README.MD"), true);
  assert.equal(IS_MD.test("notes.markdown"), true);
  assert.equal(IS_MD.test("a.txt"), false);
  assert.equal(ABS_PATH.test("C:\\x\\a.md"), true);
  assert.equal(ABS_PATH.test("/home/a.md"), true);
  assert.equal(ABS_PATH.test("\\\\server\\share"), true);
  assert.equal(ABS_PATH.test("projects/a.md"), false);
});

test("heldRowsOf labels held messages and counts their files", () => {
  assert.deepEqual(
    heldRowsOf([
      { id: "1", text: "  hi  ", files: [] },
      { id: "2", text: "x", files: ["a"] },
      { id: "3", text: "y", files: ["a", "b"] },
    ]),
    [
      { id: "1", text: "hi", detail: "" },
      { id: "2", text: "x", detail: "1 file" },
      { id: "3", text: "y", detail: "2 files" },
    ],
  );
});

test("settingsSectionFor sends retired sections to General", () => {
  for (const s of ["system", "remote", "skills"]) assert.equal(settingsSectionFor(s), "general");
  assert.equal(settingsSectionFor("providers"), "providers");
});

test("whereNow says what the window shows", () => {
  const home = sessionTab();
  const base = { cover: null, settingsSection: "general", hasSession: false, infoShown: false };
  assert.equal(whereNow({ ...base, tab: home }), 'Window: Home tab "New session".');
  assert.equal(
    whereNow({ ...base, tab: { ...sessionTab("s", "Fix"), title: "Fix" }, hasSession: true, infoShown: true }),
    'Window: session tab "Fix", side column open.',
  );
  assert.equal(whereNow({ ...base, tab: home, cover: "settings", settingsSection: "look" }), 'Window: Home tab "New session", showing Settings, look.');
  assert.equal(whereNow({ ...base, tab: home, cover: "sessions" }), 'Window: Home tab "New session", showing Sessions.');
  assert.match(whereNow({ ...base, tab: pageTab("https://example.com") }), /^Window: web page tab/);
});

test("problemReportUrl fills in the version and the system", () => {
  const url = problemReportUrl("2.0.1", "Mozilla/5.0 (Windows NT 10.0)");
  assert.ok(url.startsWith("https://github.com/lucas19919/Parzi/issues/new?body="));
  const body = decodeURIComponent(url.split("body=")[1]);
  assert.match(body, /\*\*What happened\*\*/);
  assert.match(body, /Parzi 2\.0\.1 · Windows$/);
  assert.match(decodeURIComponent(problemReportUrl("", "Macintosh").split("body=")[1]), /Parzi \? · macOS$/);
  assert.match(decodeURIComponent(problemReportUrl("1", "X11").split("body=")[1]), /· Linux$/);
});

test("pagePatch takes what a page event changes", () => {
  const t = { ...pageTab("https://a.example/x"), favicon: "old.ico" };
  assert.deepEqual(pagePatch({ tab: t.id, loading: true, favicon: "new.ico" }, t), { loading: true, ready: false, favicon: undefined });
  assert.deepEqual(pagePatch({ tab: t.id, loading: false, ready: true }, t), { loading: false, ready: true });
  assert.deepEqual(pagePatch({ tab: t.id, zoom: 1.001 }, t), { zoom: undefined });
  assert.deepEqual(pagePatch({ tab: t.id, zoom: 1.25, canGoBack: true, canGoForward: false }, t), { canGoBack: true, canGoForward: false, zoom: 1.25 });
  assert.deepEqual(pagePatch({ tab: t.id, title: "x".repeat(100) }, t), { title: "x".repeat(80) });
});

test("pagePatch titles a new address by the title heard while loading, else its host", () => {
  const t = pageTab("https://a.example/x");
  assert.deepEqual(pagePatch({ tab: t.id, url: "https://b.example/y" }, t), { url: "https://b.example/y", title: "b.example" });
  assert.deepEqual(pagePatch({ tab: t.id, url: "https://b.example/y" }, t, "Bee"), { url: "https://b.example/y", title: "Bee" });
  assert.deepEqual(pagePatch({ tab: t.id, url: "https://b.example/y", title: "Own" }, t, "Bee"), { title: "Own", url: "https://b.example/y" });
  assert.deepEqual(pagePatch({ tab: t.id, url: t.url }, t), { url: t.url });
});

test("keepThread keeps a few threads, the one in front first, and quiets the one left behind", () => {
  type P = { n: number; approval?: unknown; question?: unknown; proposal?: unknown; request?: unknown };
  const kept: Record<string, P> = {};
  let ids: string[] = [];
  ids = keepThread(ids, kept, "a", { n: 1, approval: "ask" }, 2);
  assert.deepEqual(ids, ["a"]);
  const same = keepThread(ids, kept, "a", { n: 2, approval: "ask" }, 2);
  assert.equal(same, ids);
  assert.equal(kept.a.n, 2);
  ids = keepThread(ids, kept, "b", { n: 3 }, 2);
  assert.deepEqual(ids, ["b", "a"]);
  assert.deepEqual(kept.a, { n: 2, approval: null, question: null, proposal: null, request: null });
  const bProps = kept.b;
  ids = keepThread(ids, kept, "c", { n: 4 }, 2);
  assert.deepEqual(ids, ["c", "b"]);
  assert.equal("a" in kept, false);
  assert.notEqual(kept.b, bProps);
  const cProps = kept.c;
  ids = keepThread(ids, kept, "b", { n: 5 }, 2);
  assert.deepEqual(ids, ["b", "c"]);
  assert.deepEqual(Object.keys(kept).sort(), ["b", "c"]);
  assert.notEqual(kept.c, cProps);
});

test("restedThreads lets go of threads hidden long enough, never the shown one", () => {
  const left = new Map([["a", 100], ["b", 500], ["c", 50]]);
  assert.deepEqual(restedThreads(["a", "b", "c"], left, "c", 200), ["a"]);
  assert.deepEqual(restedThreads(["a", "b", "c"], left, null, 500), ["a", "b", "c"]);
  // One that was never in front has no time to count from.
  assert.deepEqual(restedThreads(["d"], left, null, 1000), []);
});
