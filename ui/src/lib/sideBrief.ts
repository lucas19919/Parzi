import type { ChatEvent } from "./api";
import { splitQuotes } from "./oldQuotes.ts";

// What a side chat (or a side task) is told about the session it sits beside,
// with its first message: which session, its latest exchanges, and how to
// read the rest of it. A side chat is mostly questions about that session,
// so it should not have to ask what was going on.

const RECENT_TURNS = 3;
const RECENT_CHARS = 6_000;
const EACH_CHARS = 1_500;

const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n).trimEnd()}…` : s);

function plain(e: ChatEvent): string {
  if (e.kind !== "user" && e.kind !== "assistant") return "";
  return splitQuotes(e.text)
    .text.replace(/\n?\[attached: [^\]]+\]/, "")
    .replace(/\n*<side-task[^>]*>[\s\S]*?<\/side-task>\n*/g, "")
    .trim();
}

/** The last few exchanges, oldest first, each clipped, within a budget. */
export function recentExchanges(evs: ChatEvent[]): string[] {
  const out: string[] = [];
  let users = 0;
  let used = 0;
  for (let i = evs.length - 1; i >= 0 && users < RECENT_TURNS; i--) {
    const e = evs[i];
    const text = plain(e);
    if (!text) continue;
    const line = `${e.kind === "user" ? "User" : "Agent"}: ${clip(text, EACH_CHARS)}`;
    if (used + line.length > RECENT_CHARS && out.length) break;
    out.unshift(line);
    used += line.length;
    if (e.kind === "user") users++;
  }
  return out;
}

export function sideBrief(title: string, evs: ChatEvent[], elsewhere: string, sessionId = ""): string {
  const from = title.replace(/["<>]/g, "");
  const id = sessionId.replace(/["<>\s]/g, "");
  const recent = recentExchanges(evs);
  return [
    `<side-task from="${from}"${id ? ` session="${id}"` : ""}>`,
    `This is a side task, started from the session "${from}"${id ? ` (session id ${id})` : ""}, which keeps working on its own. Leave that session's work alone${elsewhere ? `, and work in the project ${elsewhere}` : ""}.`,
    "What you are asked here is about that session unless it says otherwise.",
    id ? `For more of that session than the exchanges below, read it with the session.read tool (session_id "${id}", tail_events up to 60) before answering from memory.` : "",
    recent.length ? `Its latest exchanges:\n\n${recent.join("\n\n")}` : "",
    "</side-task>",
  ]
    .filter(Boolean)
    .join("\n");
}
