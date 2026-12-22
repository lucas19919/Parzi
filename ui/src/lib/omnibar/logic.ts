import type { UsageWindow } from "../api";
import type { IconName } from "../icons";
import { resetsIn } from "../format.ts";
import { relativeTo } from "../paths.ts";

/** The composer's pure parts: what its menus offer, what the field's
 *  "/" and "@" bring up, and how attachments add up. No component state. */

export const PERMS: { id: string; title: string; label: string; icon: IconName }[] = [
  { id: "supervised", title: "Ask", label: "Ask", icon: "lock" },
  { id: "auto", title: "Auto", label: "Auto", icon: "spark" },
  { id: "full", title: "Full", label: "Full", icon: "unlock" },
];

export const SLASH = [
  { name: "new", hint: "New session" },
  { name: "fork", hint: "Branch this session" },
  { name: "compact", hint: "Summarize to free context" },
  { name: "stop", hint: "Stop the run" },
  { name: "model", hint: "Pick a model" },
  { name: "effort", hint: "Cycle effort" },
  { name: "settings", hint: "Open settings" },
];

export const IMAGE = /\.(png|jpe?g|gif|webp|bmp|svg|avif)$/i;
export const MAX_ATTACH = 8;
export const TOO_MANY = `Up to ${MAX_ATTACH} files a message: the rest were left out.`;

/** "/com" typed alone in the field: the command asked for, else null. */
export function slashQueryOf(input: string): string | null {
  return /^\/\w*$/.test(input.trim()) ? input.trim().slice(1).toLowerCase() : null;
}

export function slashMatches(query: string | null): typeof SLASH {
  return query === null ? [] : SLASH.filter((c) => c.name.startsWith(query));
}

/** The next row of a list of `length`, wrapping round both ends. */
export function stepIndex(length: number, i: number, delta: number): number {
  return (i + delta + length) % Math.max(1, length);
}

/** "see @src/li" at the field's end: the file name typed so far ("li"),
 *  else null. */
export function mentionQuery(input: string): string | null {
  const at = /@([\w./-]*)$/.exec(input);
  if (!at) return null;
  return at[1].split("/").pop() ?? "";
}

/** The field with its trailing "@..." replaced by the file picked. */
export function withMention(input: string, item: string): string {
  return input.replace(/@[\w./-]*$/, `@${item} `);
}

/** Paths added to the attachments: `next` is the new list, or null when
 *  nothing new came; `over` says some were left out past the limit. */
export function mergeAttachments(current: string[], paths: string[], folder: string): { next: string[] | null; over: boolean } {
  const fresh = paths.map((p) => relativeTo(p, folder)).filter((p) => p && !current.includes(p));
  return {
    next: fresh.length ? [...current, ...fresh].slice(0, MAX_ATTACH) : null,
    over: current.length + fresh.length > MAX_ATTACH,
  };
}

/** One plan-limit line of the usage ring's tooltip: "Session 42% · resets in 2 h". */
export function usageRow(w: UsageWindow, now?: number): string {
  const left = resetsIn(w.resets_at, now);
  return `${w.label} ${Math.round(w.used_percent)}%${left ? ` · ${left}` : ""}`;
}

/** What the empty field says: the hint first, then what sending does. */
export function placeholderFor(o: { hint: string; quotes: number; streaming: boolean; where: boolean }): string {
  return o.hint
    ? o.hint
    : o.quotes
    ? o.quotes > 1 ? "Ask about these" : "Ask about this"
    : o.streaming
    ? "Queue a message for when it's done"
    : o.where
        ? "Describe a task or ask a question"
        : "Ask anything";
}

export function readDataUrl(file: File): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result ?? ""));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}
