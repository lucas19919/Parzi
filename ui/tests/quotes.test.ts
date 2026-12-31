import { test } from "node:test";
import assert from "node:assert/strict";
import { addQuote, quoteSource, splitQuoted, withQuotes, type Quote } from "../src/lib/quotes.ts";

const q = (text: string, from: Quote["from"] = "session", who: Quote["who"] = "agent"): Quote => ({ text, from, who });

test("a message without quotes is sent as it is", () => {
  assert.equal(withQuotes("why?", []), "why?");
  assert.deepEqual(splitQuoted("why?"), { text: "why?", quotes: [] });
});

test("quotes go in front of the question and come back out of it", () => {
  const sent = withQuotes("Why is this negative?", [q("The work is $W = -p\\,\\Delta V$."), q("I said \"so\" <here>", "chat", "you")]);
  assert.match(sent, /^<quoted from="session" who="agent" title="From the session">\nThe work is/);
  assert.match(sent, /\n\nWhy is this negative\?$/);
  const back = splitQuoted(sent);
  assert.equal(back.text, "Why is this negative?");
  assert.deepEqual(back.quotes, [q("The work is $W = -p\\,\\Delta V$."), q("I said \"so\" <here>", "chat", "you")]);
});

test("a quote sent on its own leaves no text", () => {
  assert.deepEqual(splitQuoted(withQuotes("", [q("line one\nline two")])), { text: "", quotes: [q("line one\nline two")] });
});

test("file quotes keep their path, section and note through a round trip", () => {
  const fileQuote: Quote = {
    text: "Pure superheated steam has no liquid phase at 1 atm.",
    from: "file",
    file: "C:\\Uni\\notes\\thermo & heat.md",
    section: 'Problem 1 "Steam" > 100°C',
    note: "simplify this & check the claim",
  };
  assert.equal(quoteSource(fileQuote), 'thermo & heat.md · Problem 1 "Steam" > 100°C');
  assert.equal(quoteSource({ from: "file", file: "/tmp/a.md" }), "a.md");
  const sent = withQuotes("Is this right?", [fileQuote]);
  assert.match(sent, /^<quoted from="file" file="C:\\Uni\\notes\\thermo &amp; heat\.md"/);
  assert.deepEqual(splitQuoted(sent), { text: "Is this right?", quotes: [fileQuote] });
  // A note stays on one line in the tag, and file quotes never claim a chat speaker.
  const multi = { ...fileQuote, note: "fix\nthis" };
  const back = splitQuoted(withQuotes("", [multi])).quotes[0];
  assert.equal(back.note, "fix this");
  assert.equal(back.who, undefined);
});

test("the same passage quoted twice is kept once", () => {
  assert.equal(addQuote(addQuote([], q("a")), q("a")).length, 1);
  assert.equal(addQuote([q("a")], q("b")).length, 2);
});
