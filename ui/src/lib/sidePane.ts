import { readJSON, writeJSON } from "./storage.ts";

/** What a session's side pane holds: browser pages (page tabs kept out of
 *  the top strip), the files list, files and notes opened in it, the
 *  session's plan, and a New tab that becomes one of them when you pick. */
export type PaneKind = "browser" | "files" | "file" | "plan" | "new";

export interface PaneItem {
  id: string;
  kind: PaneKind;
  /** A file item's path on disk. */
  path?: string;
  /** A file item that is a brain note, read from the vault. */
  note?: boolean;
}

/** How a tab's pane shows: folded away, beside the stage, or filling it. */
export type PaneMode = "closed" | "docked" | "maximized";

/** A pane is one column, or two side by side: the main one at the window's
 *  edge and a split to its left, each with its own tabs and its own front. */
export type PaneColumn = "main" | "split";

export interface PaneSplit {
  /** The items moved into the split, in order; INFO_TAB for Session info. */
  ids: string[];
  /** The one in front there. */
  active: string;
}

export interface PaneState {
  /** Every item, whichever column it is in. */
  items: PaneItem[];
  /** The main column's front: INFO_TAB for session info, or an item id. */
  active: string;
  /** This tab's own choice. Unset, the tab follows its default: closed on
   *  Home and files, the person's Session info preference on a session. */
  mode?: PaneMode;
  /** A second column, when something was moved beside the main one. */
  split?: PaneSplit;
}

/** Reserved active id for the pinned Session overview tab inside the unified right pane. */
export const INFO_TAB = "__info__";

export const EMPTY_PANE: PaneState = { items: [], active: INFO_TAB };

const KEY = "parzi.pane.v1";
const MODES = new Set<PaneMode>(["closed", "docked", "maximized"]);

/** A saved pane, from this version or the one before it, which kept
 *  `max` and `open` flags where `mode` is now. */
export function readPane(raw: unknown): PaneState | null {
  if (!raw || typeof raw !== "object") return null;
  const v = raw as { items?: unknown; active?: unknown; mode?: unknown; max?: unknown; open?: unknown; split?: unknown };
  const items = Array.isArray(v.items)
    ? v.items.filter((i): i is PaneItem => !!i && typeof i === "object" && typeof (i as PaneItem).id === "string" && typeof (i as PaneItem).kind === "string")
    : [];
  const active = typeof v.active === "string" ? v.active : INFO_TAB;
  const mode = MODES.has(v.mode as PaneMode) ? (v.mode as PaneMode) : v.max === true ? "maximized" : v.open === true ? "docked" : undefined;
  const p: PaneState = mode ? { items, active, mode } : { items, active };
  const s = v.split as { ids?: unknown; active?: unknown } | undefined;
  if (s && Array.isArray(s.ids)) {
    const ids = s.ids.filter((id): id is string => typeof id === "string" && (id === INFO_TAB || items.some((i) => i.id === id)));
    if (ids.length) p.split = { ids, active: typeof s.active === "string" && ids.includes(s.active) ? s.active : ids[0] };
  }
  return p;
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

const inSplit = (p: PaneState, id: string) => !!p.split?.ids.includes(id);
const mainItems = (p: PaneState) => p.items.filter((i) => !inSplit(p, i.id));
const without = <T extends object, K extends keyof T>(o: T, k: K): Omit<T, K> => {
  const { [k]: _, ...rest } = o;
  return rest;
};

export function columnOf(p: PaneState, id: string): PaneColumn {
  return inSplit(p, id) ? "split" : "main";
}

/** What one column shows: its items in order, its front, and whether the
 *  pinned Session info is in it. */
export interface ColumnView {
  items: PaneItem[];
  active: string;
  hasInfo: boolean;
}

export function columnView(p: PaneState, col: PaneColumn, hasInfo: boolean): ColumnView {
  if (col === "split") {
    const ids = p.split?.ids ?? [];
    const items = ids.map((id) => p.items.find((i) => i.id === id)).filter((i): i is PaneItem => !!i);
    return { items, active: p.split?.active ?? "", hasInfo: hasInfo && ids.includes(INFO_TAB) };
  }
  return { items: mainItems(p), active: p.active, hasInfo: hasInfo && !inSplit(p, INFO_TAB) };
}

/** How the pane shows on a tab. A pane with nothing in it and no Session
 *  info is closed, whatever was chosen; Session info never fills the
 *  window, so a full pane showing it sits docked until a page is in front. */
export function paneMode(p: PaneState, hasInfo: boolean, infoDefault: boolean): PaneMode {
  if (!hasInfo && !p.items.length) return "closed";
  const m = p.mode ?? (hasInfo && infoDefault ? "docked" : "closed");
  if (m === "maximized" && (!p.items.length || (hasInfo && p.active === INFO_TAB))) return "docked";
  return m;
}

/** Keeps the two columns whole: what is gone leaves the split, an empty
 *  split goes, a main column left with nothing takes the split's tabs back,
 *  and each column's front is one of its own. */
export function settleSplit(p: PaneState, hasInfo: boolean): PaneState {
  if (!p.split) return p;
  const ids = p.split.ids.filter((id) => (id === INFO_TAB ? hasInfo : p.items.some((i) => i.id === id)));
  if (!ids.length) return without(p, "split");
  const mainHas = p.items.some((i) => !ids.includes(i.id)) || (hasInfo && !ids.includes(INFO_TAB));
  if (!mainHas) return { ...without(p, "split"), active: ids.includes(p.split.active) ? p.split.active : ids[0] };
  const active = ids.includes(p.split.active) ? p.split.active : ids[0];
  const main = p.items.filter((i) => !ids.includes(i.id));
  const mainOk = p.active === INFO_TAB ? !(hasInfo && ids.includes(INFO_TAB)) : main.some((i) => i.id === p.active);
  const next = mainOk ? p : { ...p, active: main[0]?.id ?? INFO_TAB };
  if (ids.length === p.split.ids.length && active === p.split.active) return next;
  return { ...next, split: { ids, active } };
}

/** A pane after its items changed: one left empty on Home or a file folds
 *  away, so no open pane is ever without a tab; an empty one with Session
 *  info shows the info, docked. */
export function settle(p: PaneState, hasInfo: boolean): PaneState {
  if (p.items.length) return settleSplit(p, hasInfo);
  const q = without(p, "split");
  if (!hasInfo) return q.mode === "closed" && q.active === INFO_TAB && !p.split ? p : { ...q, active: INFO_TAB, mode: "closed" };
  if (q.active !== INFO_TAB || q.mode === "maximized" || p.split) {
    const r: PaneState = { ...q, active: INFO_TAB };
    if (q.mode === "maximized") r.mode = "docked";
    return r;
  }
  return p;
}

/** Shown, unless it fills the window already. */
export function opened(p: PaneState): PaneState {
  return p.mode === "maximized" || p.mode === "docked" ? p : { ...p, mode: "docked" };
}

/** Item `id` in front of whichever column holds it. */
export function picked(p: PaneState, id: string): PaneState {
  return p.split && inSplit(p, id) ? { ...p, split: { ...p.split, active: id } } : { ...p, active: id };
}

/** `item` in the pane: in place of the New tab `from` it was picked in (in
 *  that tab's column), else at the end of column `col`. In front unless
 *  `front` is false and something else is. */
export function withItem(p: PaneState, item: PaneItem, opts: { from?: string; front?: boolean; col?: PaneColumn } = {}): PaneState {
  const has = p.items.some((i) => i.id === item.id);
  const from = opts.from && p.items.some((i) => i.id === opts.from) ? opts.from : "";
  const items = has
    ? from
      ? p.items.filter((i) => i.id !== from)
      : p.items
    : from
      ? p.items.map((i) => (i.id === from ? item : i))
      : [...p.items, item];
  let split = p.split;
  if (split && from && split.ids.includes(from)) {
    const ids = has ? split.ids.filter((x) => x !== from) : split.ids.map((x) => (x === from ? item.id : x));
    split = ids.length ? { ids, active: split.active === from ? (has ? ids[0] : item.id) : split.active } : undefined;
  } else if (split && !has && !from && opts.col === "split") {
    split = { ...split, ids: [...split.ids, item.id] };
  }
  const next: PaneState = split ? { ...p, items, split } : { ...without(p, "split"), items };
  if (opts.front === false && p.items.length) return next;
  return picked(next, item.id);
}

/** The pane without item `id`; its neighbour in the same column comes to
 *  the front if it was. */
export function withoutItem(p: PaneState, id: string, hasInfo: boolean): PaneState {
  if (!p.items.some((i) => i.id === id)) return p;
  const items = p.items.filter((i) => i.id !== id);
  if (p.split && inSplit(p, id)) {
    const k = p.split.ids.indexOf(id);
    const ids = p.split.ids.filter((x) => x !== id);
    const active = p.split.active === id ? (ids[Math.min(k, ids.length - 1)] ?? "") : p.split.active;
    return settle({ ...p, items, split: { ids, active } }, hasInfo);
  }
  const main = mainItems(p);
  const k = main.findIndex((i) => i.id === id);
  const rest = main.filter((i) => i.id !== id);
  const fallback = rest[Math.min(k, rest.length - 1)]?.id ?? INFO_TAB;
  return settle({ ...p, items, active: p.active === id ? fallback : p.active }, hasInfo);
}

/** A New tab in front of column `col`; an untouched one there is reused, not stacked. */
export function withNewTab(p: PaneState, id = `new-${Date.now().toString(36)}`, col: PaneColumn = "main"): PaneState {
  const where: PaneColumn = col === "split" && p.split ? "split" : "main";
  const blank = p.items.find((i) => i.kind === "new" && columnOf(p, i.id) === where);
  if (blank) return picked(p, blank.id);
  return withItem(p, { id, kind: "new" }, { col: where });
}

/** The main column's first tab in front, or a New tab when it has none. */
export function withFront(p: PaneState): PaneState {
  const main = mainItems(p);
  return main.length ? { ...p, active: main[0].id } : withNewTab(p);
}

/** Whether the main column's front is one of its items (not info, not nothing). */
function itemInFront(p: PaneState): boolean {
  return p.active !== INFO_TAB && mainItems(p).some((i) => i.id === p.active);
}

/** Ctrl+B and the edge handle: open the workspace (its first tab, or a New
 *  tab), or jump to it from Session info; close it when it is in front.
 *  `shown` is whether the person sees the pane now. */
export function toggledPane(p: PaneState, shown: boolean, force?: boolean): PaneState {
  const open = force ?? (!shown || !itemInFront(p));
  if (!open) return { ...p, mode: "closed" };
  return opened(itemInFront(p) ? p : withFront(p));
}

/** Ctrl+J: open or jump to Session info, in whichever column it is; close
 *  the pane when it is in front. */
export function toggledInfo(p: PaneState, shown: boolean, force?: boolean): PaneState {
  const front = p.split && inSplit(p, INFO_TAB) ? p.split.active === INFO_TAB : p.active === INFO_TAB;
  const open = force ?? (!shown || !front);
  if (!open) return { ...p, mode: "closed" };
  return opened(picked(p, INFO_TAB));
}

/** Whether `id` (an item, or INFO_TAB) can go to a split beside the main
 *  column: the main column must keep something to show. */
export function canSplit(p: PaneState, id: string, hasInfo: boolean): boolean {
  if (inSplit(p, id)) return false;
  const info = id === INFO_TAB;
  if (info ? !hasInfo : !p.items.some((i) => i.id === id)) return false;
  const left = mainItems(p).filter((i) => i.id !== id).length + (hasInfo && !info && !inSplit(p, INFO_TAB) ? 1 : 0);
  return left > 0;
}

/** Moves `id` to column `col`, in front there. Out of the main column, it
 *  opens a split when there is none; back into it, an emptied split goes. */
export function movedTo(p: PaneState, id: string, col: PaneColumn, hasInfo: boolean): PaneState {
  if (columnOf(p, id) === col) return picked(p, id);
  if (col === "split") {
    if (!canSplit(p, id, hasInfo)) return p;
    const main = mainItems(p);
    const k = main.findIndex((i) => i.id === id);
    const rest = main.filter((i) => i.id !== id);
    const next: PaneState = { ...p, split: { ids: [...(p.split?.ids ?? []), id], active: id } };
    if (p.active !== id) return next;
    return { ...next, active: rest[Math.min(Math.max(k, 0), rest.length - 1)]?.id ?? INFO_TAB };
  }
  const split = p.split as PaneSplit;
  const k = split.ids.indexOf(id);
  const ids = split.ids.filter((x) => x !== id);
  const active = split.active === id ? (ids[Math.min(k, ids.length - 1)] ?? "") : split.active;
  return settleSplit({ ...p, active: id, split: { ids, active } }, hasInfo);
}

/** The split's tabs back in the main column, each where it was. */
export function merged(p: PaneState): PaneState {
  return p.split ? without(p, "split") : p;
}

/** A Home tab turning into a session (its first message, or a cover over
 *  it): a pane folded on Home goes back to the person's info default. */
export function gainedInfo(p: PaneState): PaneState {
  if (p.mode !== "closed") return p;
  return without(p, "mode");
}

/** A file under the session folder, as a path the reader can open. */
export function underFolder(folder: string, rel: string): string {
  return `${folder.replace(/[\\/]+$/, "")}/${rel}`;
}

export function leafName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}
