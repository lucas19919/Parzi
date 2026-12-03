import test from "node:test";
import assert from "node:assert/strict";
import { createSlugger, findHeading, slugifyHeading } from "../src/lib/headings.ts";

test("slugifyHeading matches GitHub-style ToC anchors", () => {
  assert.equal(slugifyHeading("Table of Contents"), "table-of-contents");
  assert.equal(slugifyHeading("1. Getting Started"), "1-getting-started");
  assert.equal(slugifyHeading("A & B"), "a--b");
  assert.equal(slugifyHeading("C++ / Rust (v2.0)"), "c--rust-v20");
  assert.equal(slugifyHeading("foo_bar"), "foo_bar");
  assert.equal(slugifyHeading("🚀 Quick Start"), "quick-start");
  assert.equal(slugifyHeading("Überblick & Übungen"), "überblick--übungen");
});

test("createSlugger deduplicates repeated headings without collisions", () => {
  const slug = createSlugger();
  assert.equal(slug("Setup"), "setup");
  assert.equal(slug("Setup"), "setup-1");
  assert.equal(slug("Setup 1"), "setup-1-1");
  assert.equal(slug("Setup"), "setup-2");
});

test("findHeading matches exact, encoded, loose, and text-only headings", () => {
  const makeEl = (tagName: string, id: string, textContent: string) =>
    ({ tagName, id, textContent }) as unknown as HTMLElement;
  const elements = [
    makeEl("H1", "a--b", "A & B"),
    makeEl("H2", "überblick", "Überblick"),
    makeEl("H2", "", "Plain Heading Without Id"),
  ];
  const root = {
    querySelectorAll: () => elements,
  } as unknown as ParentNode;

  assert.equal(findHeading(root, "#a--b"), elements[0]);
  assert.equal(findHeading(root, "#A--B"), elements[0]);
  assert.equal(findHeading(root, "#a-b"), elements[0]);
  assert.equal(findHeading(root, "#%C3%BCberblick"), elements[1]);
  assert.equal(findHeading(root, "#plain-heading-without-id"), elements[2]);
  assert.equal(findHeading(root, "#does-not-exist"), null);
});
