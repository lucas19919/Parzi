import test from "node:test";
import assert from "node:assert/strict";
import { bareWebRefs, chipLabel, fileLink, fileRefHref, fileRefs, fileUriPath, gitRefs, isBranchLike, joinPath, localFileSafety, safeDecode, splitHref, vaultRefs, webLink, wholeRef, wikiRefs } from "../src/lib/linkRules.ts";

test("relative links resolve beside the note or file they sit in", () => {
  assert.equal(joinPath("projects/parzi", "mobile-viewers.md"), "projects/parzi/mobile-viewers.md");
  assert.equal(joinPath("projects/parzi", "./a/b.md"), "projects/parzi/a/b.md");
  assert.equal(joinPath("projects/parzi", "../other.md"), "projects/other.md");
  assert.equal(joinPath(".", "inbox.md"), "inbox.md");
  assert.equal(joinPath("D:\\Repos\\Parzi\\docs", "../README.md"), "D:/Repos/Parzi/README.md");
  assert.equal(joinPath("D:/x", "../../../y.md"), "D:/y.md");
  assert.equal(joinPath("/home/me", "../../etc/x"), "/etc/x");
});

test("safeDecode survives malformed escapes", () => {
  assert.equal(safeDecode("a%20b"), "a b");
  assert.equal(safeDecode("100%"), "100%");
  assert.equal(safeDecode("%E0%A4%A"), "%E0%A4%A");
});

test("local file links open after confirm, with the full path", () => {
  assert.deepEqual(fileLink("file:///C:/Users/me/report.pdf"), { kind: "open", path: "C:\\Users\\me\\report.pdf" });
  assert.deepEqual(fileLink("file://C:/Users/me/a%20b.txt#L10-L20"), { kind: "open", path: "C:\\Users\\me\\a b.txt" });
  assert.deepEqual(fileLink("file://localhost/C:/x/y.png"), { kind: "open", path: "C:\\x\\y.png" });
  assert.deepEqual(fileLink("file:///home/me/notes.txt"), { kind: "open", path: "/home/me/notes.txt" });
  assert.deepEqual(fileLink("file:///C:/bad%E0%A4%A.txt"), { kind: "open", path: "C:\\bad%E0%A4%A.txt" });
});

test("UNC and network file links are refused", () => {
  for (const href of [
    "file:////server/share/x.txt",
    "file://server/share/x.txt",
    "file://%5C%5Cserver%5Cshare%5Cx.txt",
    "file:///%5C%5Cserver%5Cshare",
    "file:///\\\\server\\share\\x.txt",
    "file:////?/C:/x.txt",
  ]) {
    assert.equal(fileLink(href).kind, "refuse", href);
  }
});

test("executables and scripts are refused", () => {
  for (const href of [
    "file:///C:/x/setup.exe",
    "file:///C:/x/run.BAT",
    "file:///C:/x/a.ps1",
    "file:///C:/x/a.js",
    "file:///C:/x/a.lnk",
    "file:///C:/x/a.hta",
    "file:///C:/x/a.reg",
    "file:///C:/x/a.cpl",
    "file:///C:/x/run.exe.",
    "file:///C:/x/run.exe%20",
    "file:///C:/x/run.cmd%20.",
    "file:///C:/x/a.txt:evil.exe",
    "file:///C:/x/a.txt:stream",
  ]) {
    assert.equal(fileLink(href).kind, "refuse", href);
  }
  assert.equal(fileLink("file:///C:/x/a.json").kind, "open");
  assert.equal(fileLink("file:///C:/x/a.exe.txt").kind, "open");
});

test("project markdown file links route to notes", () => {
  assert.deepEqual(fileLink("file:///C:/Users/me/.parzi/brain/notes/a.md"), { kind: "note", path: "notes/a.md" });
  assert.deepEqual(fileLink("file:///C:/vault/projects/x/GOALS.md"), { kind: "note", path: "projects/x/GOALS.md" });
  assert.deepEqual(fileLink("file://notes/a.md"), { kind: "note", path: "notes/a.md" });
  assert.deepEqual(fileLink("file:notes/a.md"), { kind: "note", path: "notes/a.md" });
  assert.equal(fileLink("file://server/share/readme.txt").kind, "refuse");
  assert.deepEqual(fileLink("file:///C:/elsewhere/readme.md"), { kind: "open", path: "C:\\elsewhere\\readme.md" });
});

test("bare vault notes in prose are found as link targets", () => {
  assert.deepEqual(vaultRefs("see projects/acme/GOALS.md for the plan"), [
    { path: "projects/acme/GOALS.md", index: 4, length: 22 },
  ]);
  assert.deepEqual(vaultRefs("a is notes/a.md, b is widgets/w.md"), [
    { path: "notes/a.md", index: 5, length: 10 },
    { path: "widgets/w.md", index: 22, length: 12 },
  ]);
  assert.deepEqual(vaultRefs("(see notes/a.md), then notes/b.md."), [
    { path: "notes/a.md", index: 5, length: 10 },
    { path: "notes/b.md", index: 23, length: 10 },
  ]);
  assert.deepEqual(vaultRefs("at projects/acme/plan.md:12 review"), [
    { path: "projects/acme/plan.md:12", index: 3, length: 24 },
  ]);
  assert.deepEqual(vaultRefs("BRAIN://Notes/A.MD"), [{ path: "BRAIN://Notes/A.MD", index: 0, length: 18 }]);
});

test("vault refs ignore code ticks, links-in-words and plain words", () => {
  assert.deepEqual(vaultRefs("`notes/a.md`"), []);
  assert.deepEqual(vaultRefs("**notes/a.md**"), [{ path: "notes/a.md", index: 2, length: 10 }]);
  assert.deepEqual(vaultRefs("footnotes/foo.md"), []);
  assert.deepEqual(vaultRefs("release notes for fun"), []);
  assert.deepEqual(vaultRefs("no refs here.txt"), []);
});

test("commit shas and ranges are found with their kind", () => {
  assert.deepEqual(gitRefs("pushed 1f0a4718..da9f463f live"), [
    { path: "1f0a4718..da9f463f", index: 7, length: 18, kind: "sha" },
  ]);
  assert.deepEqual(gitRefs("see abc1234...def5678 and cafe010"), [
    { path: "abc1234...def5678", index: 4, length: 17, kind: "sha" },
    { path: "cafe010", index: 26, length: 7, kind: "sha" },
  ]);
  assert.deepEqual(gitRefs("no hex here, just words"), []);
  assert.deepEqual(gitRefs("deadbeef is 8 hex chars"), [
    { path: "deadbeef", index: 0, length: 8, kind: "sha" },
  ]);
});

test("uuids copy like shas, and shas inside uuids never match", () => {
  assert.deepEqual(gitRefs("see 123e4567-e89b-12d3-a456-426614174000 done"), [
    { path: "123e4567-e89b-12d3-a456-426614174000", index: 4, length: 36, kind: "sha" },
  ]);
  assert.deepEqual(gitRefs("123e4567-e89b-12d3-a456-426614174000"), [
    { path: "123e4567-e89b-12d3-a456-426614174000", index: 0, length: 36, kind: "sha" },
  ]);
  // No bare 8-hex fragment from inside the UUID.
  assert.equal(gitRefs("123e4567-e89b-12d3-a456-426614174000").length, 1);
});

test("dashes do not smuggle refs out of longer words", () => {
  assert.deepEqual(vaultRefs("my-notes/a.md"), []);
  assert.deepEqual(
    gitRefs("foo-plan/sidebar-polish").map((r) => r.path),
    ["foo-plan/sidebar-polish"],
  );
  assert.deepEqual(wholeRef("  notes/a.md  "), { path: "notes/a.md", vault: true });
  assert.deepEqual(wholeRef("`plan/sidebar-polish`"), { path: "plan/sidebar-polish", vault: false });
  assert.deepEqual(wholeRef("123e4567-e89b-12d3-a456-426614174000"), {
    path: "123e4567-e89b-12d3-a456-426614174000",
    vault: false,
  });
  assert.equal(wholeRef("two refs notes/a.md"), null);
  assert.equal(wholeRef("not a ref"), null);
});

test("vault chips show just the file name", () => {
  assert.equal(chipLabel("projects/zombie/random-open-test.md", true), "random-open-test.md");
  assert.equal(chipLabel("notes/a.md:12", true), "a.md:12");
  assert.equal(chipLabel("plan/sidebar-polish", false), "plan/sidebar-polish");
  assert.equal(chipLabel("1f0a4718..da9f463f", false), "1f0a4718..da9f463f");
});

test("branch-like paths are found, files and noise are not", () => {
  assert.deepEqual(gitRefs("on plan/sidebar-polish now").map((r) => r.path), ["plan/sidebar-polish"]);
  assert.deepEqual(gitRefs("on release/42 now").map((r) => r.path), ["release/42"]);
  assert.deepEqual(gitRefs("open src/main.rs"), []);
  assert.deepEqual(gitRefs("either/or is prose"), []);
  assert.deepEqual(gitRefs("read/write the docs"), []);
  assert.deepEqual(gitRefs("backtick `a/bc12` stays plain"), []);
  assert.deepEqual(gitRefs("notes/a.md stays a vault ref"), []);
  assert.ok(isBranchLike("plan/sidebar-polish"));
  assert.ok(isBranchLike("release/42"));
  assert.ok(!isBranchLike("src/main.rs"));
  assert.ok(!isBranchLike("notes/a.md"));
  assert.ok(!isBranchLike("a/b"));
  assert.ok(!isBranchLike("either/or"));
  assert.ok(!isBranchLike("a/b/../c"));
});

test("web links: plain http upgrades, local http opens in a tab", () => {
  assert.deepEqual(webLink("https://example.com/a?b=1"), { kind: "open", url: "https://example.com/a?b=1" });
  assert.deepEqual(webLink("http://example.com/a"), { kind: "open", url: "https://example.com/a" });
  assert.deepEqual(webLink("HTTP://Example.com"), { kind: "open", url: "https://Example.com" });
  for (const href of ["http://localhost:5173/", "http://127.0.0.1:8080", "http://[::1]:3000/x", "http://app.localhost/", "http://user@localhost/"]) {
    const link = webLink(href);
    assert.equal(link.kind, "tab", href);
    if (link.kind === "tab") assert.ok(link.url.startsWith("http://"), link.url);
  }
  assert.equal(webLink("https://localhost:8443/").kind, "open");
});

test("web links never hand the backend a character it rejects", () => {
  const link = webLink("https://en.wikipedia.org/wiki/Rust_(programming_language)");
  assert.deepEqual(link, { kind: "open", url: "https://en.wikipedia.org/wiki/Rust_%28programming_language%29" });
  const odd = webLink("https://x.test/a'b*c$d;e|f^g\"h<i>j`k\\l");
  assert.equal(odd.kind, "open");
  if (odd.kind === "open") assert.doesNotMatch(odd.url, /[\\"<>`|^$;'()*]/);
  assert.equal(webLink("https://x.test/a b").kind, "refuse");
  assert.equal(webLink("https://").kind, "refuse");
  assert.equal(webLink(`https://x.test/${"a".repeat(9000)}`).kind, "refuse");
  assert.equal(webLink("javascript:alert(1)").kind, "refuse");
});


test("schemeless hosts with a port or path become links", () => {
  assert.deepEqual(bareWebRefs("open localhost:3000 now"), [
    { href: "http://localhost:3000", index: 5, length: 14 },
  ]);
  assert.deepEqual(bareWebRefs("at 127.0.0.1:5173/x."), [
    { href: "http://127.0.0.1:5173/x", index: 3, length: 16 },
  ]);
  assert.deepEqual(bareWebRefs("see foo.lan:8080/a?b=c"), [
    { href: "http://foo.lan:8080/a?b=c", index: 4, length: 18 },
  ]);
  assert.deepEqual(bareWebRefs("(see foo.bar/baz)"), [
    { href: "http://foo.bar/baz", index: 5, length: 11 },
  ]);
  assert.deepEqual(bareWebRefs("en.wikipedia.org/wiki/X_(Y)"), [
    { href: "http://en.wikipedia.org/wiki/X_(Y)", index: 0, length: 27 },
  ]);
});

test("filenames, file:line refs and full URLs stay untouched", () => {
  for (const text of [
    "README.md and main.rs",
    "see md.ts:435",
    "ui/src/lib/md.ts",
    "http://localhost:3000/x",
    "docs/v2.0/setup",
    "mail user@example.com now",
    "just localhost",
  ]) assert.deepEqual(bareWebRefs(text), [], text);
});

test("intranet http links keep their scheme in a tab", () => {
  assert.deepEqual(webLink("http://foo.lan:8080/x"), { kind: "tab", url: "http://foo.lan:8080/x" });
  assert.deepEqual(webLink("http://printer/status"), { kind: "tab", url: "http://printer/status" });
  assert.deepEqual(webLink("http://example.com/a"), { kind: "open", url: "https://example.com/a" });
});


test("wikilinks parse targets, aliases, and default .md extensions", () => {
  assert.deepEqual(wikiRefs("See [[projects/parzi/mobile-viewers.md]] next."), [
    { path: "brain://projects/parzi/mobile-viewers.md", label: "mobile-viewers.md", index: 4, length: 36 },
  ]);
  assert.deepEqual(wikiRefs("Check [[notes/plan|The Plan]] and [[inbox]]."), [
    { path: "brain://notes/plan.md", label: "The Plan", index: 6, length: 23 },
    { path: "brain://inbox.md", label: "inbox.md", index: 34, length: 9 },
  ]);
  assert.deepEqual(wikiRefs("Ignore `[[notes/a]]` in backticks."), []);
  assert.deepEqual(wholeRef("[[projects/parzi/mobile-viewers.md]]"), {
    path: "brain://projects/parzi/mobile-viewers.md",
    vault: true,
    label: "mobile-viewers.md",
  });
});

test("workspace file paths and root configs are linked cleanly", () => {
  assert.deepEqual(
    fileRefs("Edit ui/src/lib/md.ts:42 and src-tauri/src/files.rs.").map((r) => r.path),
    ["ui/src/lib/md.ts:42", "src-tauri/src/files.rs"],
  );
  assert.deepEqual(
    fileRefs("Check Cargo.toml:12 and README.md now.").map((r) => r.path),
    ["Cargo.toml:12", "README.md"],
  );
  assert.deepEqual(fileRefs("Ignore https://example.com/a/b.ts and v1.4.2."), []);
  assert.deepEqual(fileRefs("Ignore `src/main.rs` in backticks."), []);
  assert.equal(fileRefHref("Cargo.toml:12"), "./Cargo.toml:12");
  assert.equal(fileRefHref("D:\\Repos\\Parzi\\src\\main.rs"), "file:///D:/Repos/Parzi/src/main.rs");
  assert.deepEqual(wholeRef("`ui/src/App.svelte:10-20`"), {
    path: "ui/src/App.svelte:10-20",
    vault: false,
    label: "ui/src/App.svelte:10-20",
  });
});

test("splitHref preserves anchors, strips queries, decodes once, and keeps drive letters", () => {
  assert.deepEqual(splitHref("other.md#getting-started"), { path: "other.md", hash: "getting-started" });
  assert.deepEqual(splitHref("C%23.md?raw=1#part%201"), { path: "C#.md", hash: "part 1" });
  assert.deepEqual(splitHref("D:\\Repos\\Parzi\\README.md:12-20#intro"), {
    path: "D:/Repos/Parzi/README.md",
    hash: "intro",
  });
  assert.deepEqual(splitHref("#toc-item"), { path: "", hash: "toc-item" });
});

test("localFileSafety allows disk markdown under projects/ or brain/ and refuses executables or UNC", () => {
  assert.deepEqual(localFileSafety("D:/Projects/app/docs/guide.md"), {
    ok: true,
    path: "D:\\Projects\\app\\docs\\guide.md",
  });
  assert.deepEqual(localFileSafety("D:/brain/notes/a.md"), {
    ok: true,
    path: "D:\\brain\\notes\\a.md",
  });
  assert.equal(localFileSafety("//server/share/a.md").ok, false);
  assert.equal(localFileSafety("C:/tools/run.exe").ok, false);
  assert.equal(fileUriPath("file:///D:/Projects/app/README.md#top"), "D:\\Projects\\app\\README.md");
  assert.equal(fileUriPath("file://server/share/a.md"), null);
});