import type { ApprovalCall } from "./api";

// What a notification says and which answers it offers, without the window. It offers an answer
// only when it shows everything the answer is about; for the rest the person opens Parzi.

export interface NoticeText {
  /** Under the session's name; two at most, Windows shows no more. */
  lines: string[];
  buttons: { action: string; label: string }[];
  /** Offers a box to answer in, with this as its hint. */
  reply?: string;
}

/** What surely shows whole: Windows cuts the text after about four lines. */
const WHOLE = 110;
const QUESTION = 180;
const OPTION = 24;

const OPEN = { action: "open", label: "Open" };

/** Characters that take no room or turn the text around could hide a part of it. */
const hides = (text: string) => /[\p{Cc}\p{Cf}]/u.test(text.replace(/\n/g, ""));

export function clip(text: string, max: number): string {
  const t = text.replace(/\s+/g, " ").trim();
  return t.length <= max ? t : `${t.slice(0, max - 1).trimEnd()}…`;
}

/** First sentence (or clause) capped to `maxWords` words so OS notifications stay crisp. */
export function clipWords(text: string, maxWords = 10): string {
  const cleaned = text.replace(/\s+/g, " ").trim();
  if (!cleaned) return "";
  const first = cleaned.split(/(?<=[.!?])\s+/)[0] ?? cleaned;
  const words = first.split(" ").filter(Boolean);
  if (words.length <= maxWords) return clip(first, 96);
  return `${words.slice(0, maxWords).join(" ").replace(/[,;:\-]+$/, "")}…`;
}

export function approvalNotice(call: ApprovalCall): NoticeText {
  const label = call.label ? call.label.charAt(0).toLowerCase() + call.label.slice(1) : `use ${call.name}`;
  const first = `Wants to ${call.action || label}`;
  const detail = (call.detail ?? "").trim();
  const note = call.note ? `\n${call.note}` : "";
  const known = call.detail_kind === "command" || call.detail_kind === "paths" || call.detail_kind === "url";
  const whole = known && !!detail && (detail + note).length <= WHOLE && (detail + note).split("\n").length <= 2 && !hides(detail);
  if (!whole) return { lines: [clip(first, 90), clip(detail, 140)].filter(Boolean), buttons: [OPEN, { action: "deny", label: "Deny" }] };
  return {
    lines: [first, detail + note],
    buttons: [{ action: "allow", label: "Allow" }, { action: "deny", label: "Deny" }, OPEN],
  };
}

export function questionNotice(question: string, options: string[], multi = false): NoticeText {
  const lines = [clip(question || "Has a question for you", QUESTION)];
  const whole = question.replace(/\s+/g, " ").trim().length <= QUESTION && !hides(question);
  if (!whole || multi) return { lines, buttons: [OPEN] };
  if (!options.length) return { lines, buttons: [], reply: "Your answer" };
  if (options.length > 3 || options.some((o) => !o.trim() || o.length > OPTION)) return { lines, buttons: [OPEN] };
  return { lines, buttons: [...options.map((label, i) => ({ action: `option:${i}`, label })), OPEN] };
}

/** What the person has to give: text goes into the notification, a file needs Parzi. */
export function requestNotice(request: string, kind: string): NoticeText {
  if (kind === "file" || kind === "image") return { lines: [clip(request || "Needs a file from you", QUESTION)], buttons: [OPEN] };
  return questionNotice(request || "Needs something from you", []);
}

export function terminalNotice(what: string): NoticeText {
  return { lines: ["Needs you in the terminal", clip(what, 140)], buttons: [{ action: "open", label: "Go to terminal" }] };
}

export function endedNotice(end: "done" | "failed" | "paused", about: string): NoticeText {
  const first = end === "done" ? "Finished" : end === "paused" ? "Paused at its spending limit" : "Stopped with an error";
  return { lines: [first, clipWords(plain(about), 10)].filter(Boolean), buttons: [] };
}

/** Markdown's marks say nothing in a notification. */
const plain = (md: string) => md.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/[*_`#>]+/g, "");

/** The session after `now` among those that wait, the first when it is not one of them. */
export function nextOf(waiting: string[], now: string | null): string | null {
  const list = [...new Set(waiting)];
  if (!list.length) return null;
  return list[(list.indexOf(now ?? "") + 1) % list.length];
}
