// The window's own rules (App.svelte), as plain functions: what it counts,
// where things open and what it says about itself, given what it shows.

import type { PageEvent, SessionMeta } from "./api";
import { heldLabel } from "./held.ts";
import { IMAGE } from "./omnibar/logic.ts";
import { scrollKey } from "./readerScroll.ts";
import { hostOf, type Tab } from "./tabs.ts";

/** Paths Parzi reads as Markdown. */
export const IS_MD = /\.(md|markdown)$/i;
/** A path on disk; anything else is a brain note. */
export const ABS_PATH = /^([a-zA-Z]:[\\/]|\/|\\\\)/;

/** How many sessions below `shown` (children, grandchildren…) are running or queued. */
export function familyActive(threads: SessionMeta[], shown: string | null, working: Set<string>): number {
  if (!shown) return 0;
  const parent = new Map(threads.map((t) => [t.id, t.parent_id]));
  let n = 0;
  for (const t of threads) {
    if (t.id === shown || !(t.status === "active" || t.status === "queued" || working.has(t.id))) continue;
    let cur = t.parent_id;
    let guard = 0;
    while (cur && guard++ < 50) {
      if (cur === shown) {
        n++;
        break;
      }
      cur = parent.get(cur);
    }
  }
  return n;
}

/** The nearest ancestor of session `id` that has a session tab open, if any. */
export function hostSessionOf(threads: SessionMeta[], tabs: Tab[], id: string): string | null {
  let cur = threads.find((t) => t.id === id)?.parent_id ?? null;
  for (let guard = 0; cur && guard < 50; guard++) {
    if (tabs.some((t) => t.kind === "session" && t.sessionId === cur)) return cur;
    cur = threads.find((t) => t.id === cur)?.parent_id ?? null;
  }
  return null;
}

/** The folder of the top-level session last worked on, leaving out throwaway scratch folders. */
export function recentFolderOf(threads: SessionMeta[]): string | undefined {
  const recent = threads
    .filter((t) => t.cwd && !/scratch/i.test(t.cwd) && !t.parent_id)
    .reduce<SessionMeta | null>((a, t) => (!a || t.updated > a.updated ? t : a), null);
  return recent?.cwd;
}

/** Two doc ids for the same file (Windows paths compare without case or slash style). */
export function sameDocId(a: string | undefined, b: string): boolean {
  return !!a && scrollKey(a) === scrollKey(b);
}

/** The messages held for a session, as the composer's queue lists them. */
export function heldRowsOf(items: { id: string; text: string; files: string[] }[]): { id: string; text: string; detail: string }[] {
  return items.map((item) => ({
    id: item.id,
    text: heldLabel(item) || (item.files.some((f) => IMAGE.test(f)) ? "Picture" : "File"),
    detail: item.files.length ? `${item.files.length} file${item.files.length === 1 ? "" : "s"}` : "",
  }));
}

/** Settings opens on General for the sections that now live there. */
export function settingsSectionFor(section: string): string {
  return section === "system" || section === "remote" || section === "skills" ? "general" : section;
}

/** Where the window is, in a line, for an agent looking at it. `cover` is
 *  the cover in front, if one is. */
export function whereNow(v: { tab: Tab; cover: "settings" | "sessions" | null; settingsSection: string; hasSession: boolean; infoShown: boolean }): string {
  const { tab, cover } = v;
  const page = cover ? (cover === "settings" ? `Settings, ${v.settingsSection}` : "Sessions") : "";
  const kind = tab.kind === "page" ? "web page" : tab.kind === "session" ? (v.hasSession ? "session" : "Home") : tab.file ? "file" : tab.kind;
  return `Window: ${kind} tab "${tab.title || "New session"}"${page ? `, showing ${page}` : ""}${v.infoShown ? ", side column open" : ""}.`;
}

/** A new GitHub issue, its form laid out and the version and system filled in. */
export function problemReportUrl(version: string, userAgent: string): string {
  const body = [
    "**What happened**",
    "",
    "",
    "**What you did just before**",
    "",
    "",
    "**What you expected**",
    "",
    "",
    "---",
    `Parzi ${version || "?"} · ${userAgent.includes("Windows") ? "Windows" : userAgent.includes("Mac") ? "macOS" : "Linux"}`,
  ].join("\n");
  return `https://github.com/lucas19919/Parzi/issues/new?body=${encodeURIComponent(body)}`;
}

/** What a page event changes on its tab. `pending` is the title heard
 *  while the page loaded, if any. */
export function pagePatch(e: PageEvent, t: Tab, pending?: string): Partial<Tab> {
  const patch: Partial<Tab> = {};
  if (e.loading !== undefined) patch.loading = e.loading;
  if (e.loading !== undefined) patch.ready = !e.loading;
  if (e.ready) patch.ready = true;
  if (e.canGoBack !== undefined) patch.canGoBack = e.canGoBack;
  if (e.canGoForward !== undefined) patch.canGoForward = e.canGoForward;
  if (e.zoom !== undefined) patch.zoom = Math.abs(e.zoom - 1) < 0.005 ? undefined : e.zoom;
  if (e.bg) patch.bg = e.bg;
  if (e.crashed) patch.crashed = e.crashed;
  if (e.favicon) patch.favicon = e.favicon;
  if (e.loading === true && t.favicon) patch.favicon = undefined;
  if (e.title) patch.title = e.title.slice(0, 80);
  if (e.url) {
    patch.url = e.url;
    if (e.url !== t.url && !e.title) patch.title = (pending ?? hostOf(e.url)).slice(0, 80);
  }
  return patch;
}

/** What a hidden thread's question cards are set to: a hidden thread asks nothing. */
type Asking = { approval?: unknown; question?: unknown; proposal?: unknown; request?: unknown };

/** Keeps `props` as what session `id`'s thread shows, in front of at most
 *  `max` kept threads. Changes `kept` in place: the one that was in front
 *  loses its question cards, threads that fall off go. Returns the kept
 *  ids, the same array when `id` was in front already. */
export function keepThread<P extends Asking>(ids: string[], kept: Record<string, P>, id: string, props: P, max: number): string[] {
  let next = ids;
  if (next[0] !== id) {
    const before = next[0];
    next = [id, ...next.filter((k) => k !== id)].slice(0, max);
    // Hidden, a thread asks nothing: a question card there would take keys.
    if (before && kept[before]) kept[before] = { ...kept[before], approval: null, question: null, proposal: null, request: null };
    for (const k of Object.keys(kept)) if (!next.includes(k)) delete kept[k];
  }
  // Only the shown one gets a new object; the rest keep theirs (KeptThread
  // compares by identity), so a streaming reply doesn't touch them.
  kept[id] = props;
  return next;
}

/** The kept threads to let go of: hidden since `cutoff` or longer. `left`
 *  says when each was last in front; the shown one always stays. */
export function restedThreads(ids: string[], left: ReadonlyMap<string, number>, shown: string | null, cutoff: number): string[] {
  return ids.filter((id) => id !== shown && (left.get(id) ?? Infinity) <= cutoff);
}
