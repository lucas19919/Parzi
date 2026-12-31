// Text quoted from a thread or a file into a composer.

export type Quote = {
  /** The passage, math as $TeX$. */
  text: string;
  /** Where it came from: "session", a side "chat", or a "file". */
  from: "session" | "chat" | "file";
  /** Who wrote it there (thread quotes). */
  who?: "you" | "agent";
  /** File or note path when from === "file". */
  file?: string;
  /** Nearest markdown heading above the passage. */
  section?: string;
  /** Optional 1-line note from the user ("simplify this", "wrong formula"). */
  note?: string;
};

const BLOCK = /<quoted\b([^>]*)>\n?([\s\S]*?)\n?<\/quoted>\n*/g;

const escapeAttr = (v: string) => v.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const unescapeAttr = (v: string) => v.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&");

/** Where a quote came from, in words: for the agent and for screen readers. */
export function quoteSource(q: Pick<Quote, "from"> & Partial<Pick<Quote, "who" | "file" | "section">>): string {
  if (q.from === "file") {
    const leaf = (q.file ?? "").split(/[\\/]/).filter(Boolean).pop() || q.file || "File";
    const sec = q.section?.trim();
    return sec && sec.toLowerCase() !== leaf.toLowerCase() ? `${leaf} · ${sec}` : leaf;
  }
  if (q.from === "chat") return q.who === "you" ? "You, earlier in this chat" : "Earlier in this chat";
  return q.who === "you" ? "You, in the session" : "From the session";
}

/** The message as sent: each quote as a block, then what was asked. */
export function withQuotes(text: string, quotes: Quote[]): string {
  if (!quotes.length) return text;
  const blocks = quotes.map((q) => {
    const attrs = [`from="${escapeAttr(q.from)}"`];
    if (q.who) attrs.push(`who="${q.who}"`);
    if (q.file) attrs.push(`file="${escapeAttr(q.file)}"`);
    if (q.section) attrs.push(`section="${escapeAttr(q.section)}"`);
    const note = q.note?.replace(/\s+/g, " ").trim();
    if (note) attrs.push(`note="${escapeAttr(note)}"`);
    attrs.push(`title="${escapeAttr(quoteSource(q))}"`);
    return `<quoted ${attrs.join(" ")}>\n${q.text.trim()}\n</quoted>`;
  });
  return [...blocks, text.trim()].filter(Boolean).join("\n\n");
}

/** A sent message's quotes back out of its text. */
export function splitQuoted(text: string): { text: string; quotes: Quote[] } {
  if (!text.includes("<quoted")) return { text, quotes: [] };
  const quotes: Quote[] = [];
  const rest = text.replace(BLOCK, (_, attrs: string, body: string) => {
    const a: Record<string, string> = {};
    for (const m of attrs.matchAll(/([a-z]+)="([^"]*)"/g)) a[m[1]] = unescapeAttr(m[2]);
    const from: Quote["from"] = a.from === "file" ? "file" : a.from === "chat" ? "chat" : "session";
    const q: Quote = { text: body.trim(), from };
    if (from !== "file" || a.who === "you" || a.who === "agent") q.who = a.who === "you" ? "you" : "agent";
    if (a.file) q.file = a.file;
    if (a.section) q.section = a.section;
    if (a.note) q.note = a.note;
    quotes.push(q);
    return "";
  });
  return { text: rest.trim(), quotes };
}

/** A same passage quoted twice is kept once. */
export function addQuote(list: Quote[], q: Quote): Quote[] {
  return list.some((o) => o.text === q.text) ? list : [...list, q];
}
