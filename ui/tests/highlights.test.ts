import { test } from "node:test";
import assert from "node:assert/strict";
import { get } from "svelte/store";
import {
  addHighlight,
  clearHighlights,
  findPassage,
  highlights,
  removeHighlight,
  setHighlightNote,
} from "../src/lib/highlights.ts";

test("highlights accumulate per document, dedupe by passage, and keep notes", () => {
  highlights.set({});
  const id = addHighlight("doc-a.md", { id: "h1", text: "  Steam is dry.  ", section: "Problem 1" });
  assert.equal(id, "h1");
  addHighlight("doc-a.md", { id: "h2", text: "Steam is dry." });
  assert.equal(get(highlights)["doc-a.md"].length, 1);

  setHighlightNote("doc-a.md", "h1", "  simplify\nthis  ");
  assert.deepEqual(get(highlights)["doc-a.md"], [{ id: "h1", text: "Steam is dry.", section: "Problem 1", note: "simplify this" }]);

  addHighlight("doc-b.md", { id: "b1", text: "Second document passage" });
  removeHighlight("doc-a.md", "h1");
  assert.equal(get(highlights)["doc-a.md"], undefined);
  assert.equal(get(highlights)["doc-b.md"].length, 1);

  addHighlight("doc-b.md", { id: "b2", text: "Another" });
  clearHighlights("doc-b.md");
  assert.deepEqual(get(highlights), {});
});

test("clearing a note removes the field and caps each document's highlights", () => {
  highlights.set({});
  for (let i = 0; i < 45; i++) addHighlight("cap.md", { id: `h${i}`, text: `Passage ${i}` });
  const list = get(highlights)["cap.md"];
  assert.equal(list.length, 40);
  assert.equal(list[0].id, "h0");

  addHighlight("n.md", { id: "n1", text: "Keep", note: "old" });
  setHighlightNote("n.md", "n1", "   ");
  assert.deepEqual(get(highlights)["n.md"], [{ id: "n1", text: "Keep" }]);
});

test("findPassage anchors exact text and passages broken across line breaks", () => {
  const text = "Heading\nThe first law of thermodynamics\n  keeps energy constant.\nThe first law elsewhere.";
  const exact = findPassage(text, "thermodynamics");
  assert.ok(exact);
  assert.equal(text.slice(exact.start, exact.end), "thermodynamics");
  const wrapped = findPassage(text, "first law of thermodynamics keeps energy constant");
  assert.ok(wrapped);
  assert.equal(text.slice(wrapped.start, wrapped.end), "first law of thermodynamics\n  keeps energy constant");
  assert.equal(findPassage(text, "missing words"), null);
  assert.equal(findPassage("a a a", "a", 5), null);
});
