import { readJSON, writeJSON } from "./storage.ts";

/** What a session's side pane holds: pages, files, notes, the plan, Session info, and New tabs. */
export type PaneKind = "browser" | "files" | "file" | "plan" | "chat" | "session" | "agent" | "terminal" | "info" | "new";

export interface PaneItem {
  id: string;
  kind: PaneKind;
  /** A file item's path on disk. */
  path?: string;
  /** A file item that is a brain note, read from the vault. */
  note?: boolean;
  /** A side chat's own session, once its first message went. */
  session?: string;
  /** A subagent's tab: the tool call that started it, and what it was asked to do. */
  agent?: string;
  /** A terminal's id in the backend; the tab's own id says which run of it. */
  terminal?: string;
  title?: string;
  /** A side chat's own model and effort, kept so a redraw does not reset them. */
  model?: string;
  effort?: string;
}

/** How a tab's pane shows: folded away, beside the stage, or filling it. */
export type PaneMode = "closed" | "docked" | "maximized";

export interface PaneState {
  items: PaneItem[];
  /** The item in front, or "" when the pane is empty. */
  active: string;
  /** This tab's own choice: closed, docked, or maximized. */
  mode?: PaneMode;
}

/** Stable item id for the Session info sidebar app when opened in a pane. */
export const INFO_TAB = "__info__";

export const EMPTY_PANE: PaneState = { items: [], active: "" };

const KEY = "parzi.pane.v1";
const MODES = new Set<PaneMode>(["closed", "docked", "maximized"]);

/** Reads a saved pane and migrates older layouts where Session info was pinned with no items. */
export function readPane(raw: unknown): PaneState | null {
  if (!raw || typeof raw !== "object") return null;
  const v = raw as { items?: unknown; active?: unknown; mode?: unknown; max?: unknown; open?: unknown };
  const items = Array.isArray(v.items)
    ? v.items.filter((i): i is PaneItem => !!i && typeof i === "object" && typeof (i as PaneItem).id === "string" && typeof (i as PaneItem).kind === "string")
    : [];
  const rawActive = typeof v.active === "string" ? v.active : "";
  const active = items.some((i) => i.id === rawActive) ? rawActive : (items[0]?.id ?? "");
  const rawMode = MODES.has(v.mode as PaneMode) ? (v.mode as PaneMode) : v.max === true ? "maximized" : v.open === true ? "docked" : undefined;
  const mode = items.length ? rawMode : rawMode === "closed" ? "closed" : undefined;
  return mode ? { items, active, mode } : { items, active };
}

export function loadPanes(): Record<string, PaneState> {
  const v = readJSON<Record<string, unknown>>(KEY, {}, (x) => !!x && typeof x === "object" && !Array.isArray(x));
  const out: Record<string, PaneState> = {};
  for (const [k, raw] of Object.entries(v)) {
    const p = readPane(raw);
    if (p) out[k] = p;
  }
  return out;
}

export function savePanes(panes: Record<string, PaneState>) {
  writeJSON(KEY, panes);
}

/** Worth keeping across a restart: it holds something or made a choice. */
export function keepsPane(p: PaneState): boolean {
  return p.items.length > 0 || p.mode !== undefined;
}

/** How the pane shows on a tab. An empty pane is always closed. */
export function paneMode(p: PaneState, _hasInfo = false, _infoDefault = false): PaneMode {
  if (!p.items.length) return "closed";
  const m = p.mode ?? "closed";
  if (m === "maximized" && p.active === INFO_TAB) return "docked";
  return m;
}

/** An empty pane folds away so an open pane is never without a tab. */
export function settle(p: PaneState, _hasInfo = false): PaneState {
  if (p.items.length) return p;
  return p.mode === "closed" && p.active === "" ? p : { ...p, active: "", mode: "closed" };
}

/** Shown, unless it fills the window already. */
export function opened(p: PaneState): PaneState {
  return p.mode === "maximized" || p.mode === "docked" ? p : { ...p, mode: "docked" };
}

/** `item` in the pane: in place of the New tab `from` it was picked in,
 *  else at the end. In front unless `front` is false and something else is. */
export function withItem(p: PaneState, item: PaneItem, opts: { from?: string; front?: boolean } = {}): PaneState {
  const has = p.items.some((i) => i.id === item.id);
  const filling = !!opts.from && p.items.some((i) => i.id === opts.from);
  const items = has
    ? filling
      ? p.items.filter((i) => i.id !== opts.from)
      : p.items
    : filling
      ? p.items.map((i) => (i.id === opts.from ? item : i))
      : [...p.items, item];
  const active = opts.front === false && p.items.length ? p.active : item.id;
  return { ...p, items, active };
}

/** The pane without item `id`; its neighbour comes to the front, or the pane closes when empty. */
export function withoutItem(p: PaneState, id: string, _hasInfo = false): PaneState {
  const at = p.items.findIndex((i) => i.id === id);
  if (at < 0) return p;
  const items = p.items.filter((i) => i.id !== id);
  const fallback = items[Math.min(at, items.length - 1)]?.id ?? "";
  return settle({ ...p, items, active: p.active === id ? fallback : p.active });
}

/** The pane without the terminals that are no longer there. */
export function withoutTerminals(p: PaneState, there: Set<string>, hasInfo = false): PaneState {
  return p.items.filter((i) => i.kind === "terminal" && !there.has(i.id)).reduce((q, i) => withoutItem(q, i.id, hasInfo), p);
}

/** A New tab in front; an untouched one is reused, not stacked. */
export function withNewTab(p: PaneState, id = `new-${Date.now().toString(36)}`): PaneState {
  const blank = p.items.find((i) => i.kind === "new");
  return blank ? { ...p, active: blank.id } : { ...p, items: [...p.items, { id, kind: "new" }], active: id };
}

/** The pane's first tab in front, or a New tab when it has none. */
export function withFront(p: PaneState): PaneState {
  return p.items.length ? { ...p, active: p.items[0].id } : withNewTab(p);
}

/** Whether the pane's front is one of its items. */
function itemInFront(p: PaneState): boolean {
  return !!p.active && p.items.some((i) => i.id === p.active);
}

/** Ctrl+B and the edge handle: open the pane (its active tab or a New tab), or close it. */
export function toggledPane(p: PaneState, shown: boolean, force?: boolean): PaneState {
  const open = force ?? !shown;
  if (!open) return { ...p, mode: "closed" };
  return opened(itemInFront(p) ? p : withFront(p));
}

/** Ctrl+J: open or jump to the Session sidebar app; close when it is already in front. */
export function toggledInfo(p: PaneState, shown: boolean, force?: boolean): PaneState {
  const open = force ?? (!shown || p.active !== INFO_TAB);
  if (!open) return { ...p, mode: "closed" };
  return opened(withItem(p, { id: INFO_TAB, kind: "info" }));
}

/** A file under the session folder, as a path the reader can open. */
export function underFolder(folder: string, rel: string): string {
  return `${folder.replace(/[\\/]+$/, "")}/${rel}`;
}

export function leafName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

/** A session docked in a side pane: one item per session. */
export function sessionPaneItem(sessionId: string, title = ""): PaneItem {
  return { id: `session-${sessionId}`, kind: "session", session: sessionId, ...(title ? { title } : {}) };
}

/** Moves item `id` to position `to` in the pane's tabs, leaving the front tab alone. */
export function reordered(p: PaneState, id: string, to: number): PaneState {
  const from = p.items.findIndex((i) => i.id === id);
  if (from < 0 || from === to) return p;
  const items = [...p.items];
  const [moved] = items.splice(from, 1);
  items.splice(Math.max(0, Math.min(to, items.length)), 0, moved);
  return { ...p, items };
}
