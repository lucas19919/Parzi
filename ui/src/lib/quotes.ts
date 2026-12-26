// Text quoted from a thread into a side chat. In the composer each quote is
// a card of its own; sent, it travels as a <quoted> block in front of the
// message, which the agent reads as the passage being asked about and the
// thread draws as the same card again.

export type Quote = {
  /** The passage, math as $TeX$. */
  text: string;
  /** Where it came from: "session" (the session beside the chat) or "chat" (this side chat). */
  from: "session" | "chat";
  /** Who wrote it there. */
  who: "you" | "agent";
};

const BLOCK = /<quoted\b([^>]*)>\n?([\s\S]*?)\n?<\/quoted>\n*/g;

const escapeAttr = (v: string) => v.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
const unescapeAttr = (v: string) => v.replace(/&lt;/g, "<").replace(/&quot;/g, '"').replace(/&amp;/g, "&");

/** Where a quote came from, in words: for the agent and for screen readers. */
export function quoteSource(q: Pick<Quote, "from" | "who">): string {
  if (q.from === "chat") return q.who === "you" ? "You, earlier in this chat" : "Earlier in this chat";
  return q.who === "you" ? "You, in the session" : "From the session";
}

/** The message as sent: each quote as a block, then what was asked. */
export function withQuotes(text: string, quotes: Quote[]): string {
  if (!quotes.length) return text;
  const blocks = quotes.map((q) => `<quoted from="${q.from}" who="${q.who}" title="${escapeAttr(quoteSource(q))}">\n${q.text.trim()}\n</quoted>`);
  return [...blocks, text.trim()].filter(Boolean).join("\n\n");
}

/** A sent message's quotes back out of its text. */
export function splitQuoted(text: string): { text: string; quotes: Quote[] } {
  if (!text.includes("<quoted")) return { text, quotes: [] };
  const quotes: Quote[] = [];
  const rest = text.replace(BLOCK, (_, attrs: string, body: string) => {
    const a: Record<string, string> = {};
    for (const m of attrs.matchAll(/([a-z]+)="([^"]*)"/g)) a[m[1]] = unescapeAttr(m[2]);
    quotes.push({ text: body.trim(), from: a.from === "chat" ? "chat" : "session", who: a.who === "you" ? "you" : "agent" });
    return "";
  });
  return { text: rest.trim(), quotes };
}

/** A same passage quoted twice is kept once. */
export function addQuote(list: Quote[], q: Quote): Quote[] {
  return list.some((o) => o.text === q.text) ? list : [...list, q];
}
