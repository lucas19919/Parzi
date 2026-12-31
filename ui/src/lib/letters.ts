import type { IconName } from "./icons";

const TAG = "parzi-inter:1";

/** A message between sessions as the store keeps it (parzi-core, context.rs). */
export function readLetter(text: string): { from: string; body: string } | null {
  if (!text.startsWith(TAG)) return null;
  try {
    const m = JSON.parse(text.slice(TAG.length)) as { from_run?: unknown; body?: unknown };
    return typeof m.body === "string" && m.body.trim() ? { from: String(m.from_run ?? ""), body: m.body } : null;
  } catch {
    return null;
  }
}

export interface LetterHead {
  icon: IconName;
  before: string;
  name: string;
  after: string;
  body: string;
  /** People and agents talking is worth reading at once; the rest is one row. */
  open: boolean;
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** The row over a message and what goes under it. */
export function letterHead(who: string, sent: boolean, text: string, title: string): LetterHead {
  const body = text.replace(/\n?More: session\.read \S+\s*$/, "").trim();
  if (sent) return { icon: "send", before: "Sent to", name: title || "another session", after: "", body, open: true };
  if (who === "wait") {
    const over = /^Waited for (.+)\.\n([\s\S]+)$/.exec(body);
    if (over) return { icon: "check", before: "Done waiting for", name: over[1], after: "", body: over[2], open: false };
    return { icon: "close", before: "You stopped the wait", name: "", after: "", body, open: false };
  }
  if (who.startsWith("tm-")) return { icon: "terminal", before: "A terminal ended", name: "", after: "", body, open: false };
  const report = /^Session "(.*?)" ([^.\n]+)\.\s*([\s\S]*)$/.exec(body);
  if (report) return { icon: "sessions", before: "", name: title || report[1], after: report[2], body: cap(report[3] || body), open: false };
  return { icon: "chat", before: "Message from", name: title || "another session", after: "", body, open: true };
}
