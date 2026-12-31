import { tick } from "svelte";
import { addQuote, type Quote } from "./quotes";
import { get, writable, type Writable } from "svelte/store";
import { api, terminal, type TerminalInfo } from "./api";
import { dropTabPrompts } from "./browserState";
import { dropDraftAt, sideDraftKey } from "./drafts";
import { readStore, writeStore } from "./storage";
import { ensureComposer, hostOf, pageTab, type ArtifactDoc, type Tab } from "./tabs";
import { bindPaneHooks, tabs } from "./tabStore";
import { paneIdOf } from "./terminalRules";
import { focusOn, opened as terminalOpened, terminalOf } from "./terminals";
import {
  EMPTY_PANE, INFO_TAB, gainedInfo, loadPanes, opened, paneMode, reordered, sessionPaneItem, toggledHome, toggledInfo, toggledPane,
  withFront, withItem, withNewTab, withoutItem, withoutTerminals, type PaneItem, type PaneMode, type PaneState,
} from "./sidePane";

/** The one owner of every tab's side pane: what each holds, how it shows (closed, docked or
 *  maximized, per tab), and the native browser views behind its pages. */

export const panes = writable<Record<string, PaneState>>(loadPanes());
/** Docs of the files open in panes, by item id. */
export const paneDocs = writable<Record<string, ArtifactDoc>>({});

function persistedFlag(key: string, fallback: boolean): Writable<boolean> {
  const raw = readStore(key);
  const s = writable(raw === null ? fallback : raw !== "0");
  s.subscribe((v) => writeStore(key, v ? "1" : "0"));
  return s;
}

function persistedWidth(key: string, fallback: number, min: number, max: number): Writable<number> {
  const n = parseInt(readStore(key) ?? "", 10);
  const s = writable(n >= min && n <= max ? n : fallback);
  s.subscribe((v) => writeStore(key, String(v)));
  return s;
}

/** Whether Session info shows on a session that has not chosen for itself. */
export const infoDefault = persistedFlag("parzi.info.open", true);
export const paneWidth = persistedWidth("parzi.pane.width", 520, 300, 960);
export const infoWidth = persistedWidth("parzi.info.width", 284, 220, 520);
/** Room a drawer leaves at the stage's left, so the stage still shows beside it. */
export const DRAWER_ROOM = 48;
export const PANE_MIN = 300;
export const PANE_MAX = 960;
export const INFO_MIN = 220;
export const INFO_MAX = 520;

/** The tab in front, as the pane sees it: its key, whether it can hold a pane of items, and
 *  whether the pane has the pinned Session info. */
export interface PaneContext {
  key: string;
  here: boolean;
  hasInfo: boolean;
  quiet?: boolean;
}
export const paneContext = writable<PaneContext>({ key: "", here: false, hasInfo: false });
/** The window is too narrow for a pane beside the stage: a docked pane
 *  floats over it as a drawer instead. */
export const narrow = writable(false);


let focusComposer: () => void = () => {};
/** Where focus goes when the pane it was in folds away. */
export function bindComposerFocus(f: () => void) {
  focusComposer = f;
}

const ctx = () => get(paneContext);
const at = (key: string) => get(panes)[key] ?? EMPTY_PANE;

export function setPane(key: string, next: PaneState) {
  if (key) panes.update((all) => ({ ...all, [key]: next }));
}

function update(key: string, change: (p: PaneState) => PaneState) {
  if (key) setPane(key, change(at(key)));
}

/** The pane's mode on tab `key`, as it shows now. */
export function modeOf(key: string, hasInfo: boolean, quiet = false): PaneMode {
  return paneMode(at(key), hasInfo, get(infoDefault) && !quiet);
}

function visible(key: string, hasInfo: boolean, quiet = key === ctx().key && !!ctx().quiet): boolean {
  return modeOf(key, hasInfo, quiet) !== "closed";
}

/** Runs a change to the pane in front and keeps focus where it can be used: into the pane when a
 *  shortcut opened it, back to the composer when the pane it was in folded away. */
function change(next: (p: PaneState, shown: boolean) => PaneState, opts: { focus?: boolean } = {}) {
  const { key, hasInfo, quiet } = ctx();
  if (!key) return;
  const was = visible(key, hasInfo);
  const before = at(key);
  const p = next(before, was);
  setPane(key, p);
  const now = visible(key, hasInfo);
  if (hasInfo && !quiet && p.mode && p.mode !== "maximized" && p.mode !== before.mode) infoDefault.set(p.mode !== "closed");
  if (was && !now) void tick().then(restoreFocus);
  else if (now && opts.focus) void tick().then(focusPane);
}

function restoreFocus() {
  const el = document.activeElement as HTMLElement | null;
  if (!el || el === document.body || el.closest("[inert]") || !el.isConnected) focusComposer();
}

/** Into the pane: its address or search box when it has one, else the pane itself. */
export function focusPane() {
  const card = document.querySelector<HTMLElement>("[data-pane-focus]");
  if (!card) return;
  const field = card.querySelector<HTMLElement>("input:not([disabled])");
  (field ?? card).focus();
}

/** Ctrl+B and the edge handle. A pane that only holds Session info (a page tab's) toggles that. */
export function togglePane(force?: boolean, opts: { focus?: boolean } = {}) {
  const c = ctx();
  if (!c.here) {
    if (c.hasInfo) change((p, shown) => toggledInfo(p, shown, force), opts);
    return;
  }
  if (c.quiet) return change((p, shown) => toggledHome(p, shown, force), opts);
  change((p, shown) => toggledPane(p, shown, force), opts);
}

/** Ctrl+J: Session info where there is one, else the pane as Ctrl+B. */
export function toggleInfo(force?: boolean, opts: { focus?: boolean } = {}) {
  const c = ctx();
  if (!c.hasInfo) return togglePane(force, opts);
  change((p, shown) => toggledInfo(p, shown, force), opts);
}

/** Ctrl+L: a New tab in the pane, its address box ready. */
export function paneLaunch() {
  if (!ctx().here) return;
  change((p) => opened(withNewTab(p)), { focus: true });
}

export function setPaneMode(mode: PaneMode) {
  change((p) => (mode === "maximized" ? { ...withFront(p), mode } : { ...p, mode }));
}

/** Opens tab `key`'s pane without moving focus (something was put in it). */
export function openPane(key: string) {
  update(key, opened);
}

/** A tab in front with Session info takes the info default as its own, so changing the default
 *  later only reaches sessions not yet shown. */
export function paneMeetsInfo(key: string, became: boolean) {
  if (!key) return;
  const cur = at(key);
  if (cur.items.length) return;
  const p = became ? gainedInfo(cur) : cur;
  if (p.mode) {
    if (p !== at(key)) setPane(key, p);
    return;
  }
  setPane(key, { ...p, mode: get(infoDefault) ? "docked" : "closed" });
}

export function pickPane(id: string, key = ctx().key) {
  update(key, (p) => ({ ...p, active: id }));
}

/** A New tab in the pane: it becomes a page, the files list or the plan when you pick. */
export function paneNewTab(key = ctx().key) {
  update(key, (p) => opened(withNewTab(p)));
}

function newPanePage(key: string, url: string, id?: string, owner: string | null = null): Tab {
  const t: Tab = { ...pageTab(url, id, owner, key), pane: true };
  t.composer = ensureComposer(t.composer);
  tabs.update((list) => [...list, t]);
  return t;
}

/** Opens a page, the files list or the plan in the pane; picked from a New tab
 *  (from), it takes that tab's place. There is one files list and one plan. */
export function paneAdd(kind: "browser" | "files" | "plan" | "chat", url = "", from = "", key = ctx().key) {
  if (!key) return;
  if (kind === "files" || kind === "plan") {
    const have = at(key).items.find((i) => i.kind === kind);
    update(key, (p) => withItem(p, have ?? { id: `${kind}-${Date.now().toString(36)}`, kind }, { from }));
    return;
  }
  if (kind === "chat") {
    update(key, (p) => withItem(p, { id: `chat-${Date.now().toString(36)}`, kind: "chat" }, { from }));
    return;
  }
  const t = newPanePage(key, url);
  update(key, (p) => withItem(p, { id: t.id, kind: "browser" }, { from }));
}

/** Text quoted into a side chat, waiting for that chat's composer, by pane item. */
export const sideQuotes = writable<Record<string, Quote[]>>({});

/** Selected text as a quote in the side chat: the one in front, else the
 *  last one opened, else a new one. The pane opens on it. */
export function paneQuote(quote: Quote, key = ctx().key) {
  const said = quote.text.trim();
  if (!key || !said) return;
  const p = at(key);
  const chats = p.items.filter((i) => i.kind === "chat");
  const item = chats.find((i) => i.id === p.active) ?? chats[chats.length - 1] ?? { id: `chat-${Date.now().toString(36)}`, kind: "chat" as const };
  sideQuotes.update((q) => ({ ...q, [item.id]: addQuote(q[item.id] ?? [], { ...quote, text: said }) }));
  update(key, (s) => opened(withItem(s, item)));
}

/** A session docked in tab `key`'s pane: one already docked comes to the front, and the pane opens docked. */
export function paneSession(sessionId: string, title: string, key = ctx().key) {
  if (!key || !sessionId) return;
  const item = sessionPaneItem(sessionId, title);
  update(key, (p) => {
    const have = p.items.find((i) => i.kind === "session" && i.session === sessionId);
    return opened(withItem(p, have ? { ...item, id: have.id, session: sessionId } : item, { from: "" }));
  });
}

/** Puts a ready pane item into tab `key`'s pane in front and opens the pane docked. */
export function panePut(key: string, item: PaneItem) {
  if (!key) return;
  update(key, (p) => opened(withItem(p, item)));
}

/** Takes item `id` out of tab `key`'s pane without touching its browser view, session, or draft. */
export function paneDetach(id: string, key = ctx().key, hasInfo = ctx().hasInfo) {
  const p = at(key);
  if (!p.items.some((i) => i.id === id)) return;
  setPane(key, withoutItem(p, id, hasInfo));
}

/** Moves item `id` to position `to` among tab `key`'s pane tabs. */
export function paneReorder(id: string, to: number, key = ctx().key) {
  update(key, (p) => reordered(p, id, to));
}

/** A subagent in its own pane tab, drawn as a side chat; one already open comes to the front. */
export function paneSubagent(agent: string, title: string, key = ctx().key) {
  if (!key) return;
  const have = at(key).items.find((i) => i.kind === "agent" && i.agent === agent);
  update(key, (p) => opened(withItem(p, have ?? { id: `agent-${Date.now().toString(36)}`, kind: "agent", agent, title })));
}

const terminalItem = (t: TerminalInfo): PaneItem => ({ id: paneIdOf(t), kind: "terminal", terminal: t.id, title: t.title });

/** The person's own shell in the pane, in place of the New tab `from`. */
export async function paneShell(cwd: string, from = "", key = ctx().key) {
  if (!key) return;
  const t = terminalOpened(await terminal.open(cwd));
  update(key, (p) => opened(withItem(p, terminalItem(t), { from: p.items.some((i) => i.id === from) ? from : "" })));
  focusOn.set(t.id);
}

/** A terminal an agent or Parzi opened, in tab `key`'s pane, which opens. In front, unless the
 *  person is typing in what is there now. Those that have finished make room for it. */
export function paneTerminal(t: TerminalInfo, key: string) {
  if (!key) return;
  const el = document.activeElement as HTMLElement | null;
  const typing = key === ctx().key && !!el?.closest("[data-pane-focus]") && el.matches("input, textarea, [contenteditable='true']");
  const over = at(key).items.filter((i) => {
    const old = i.terminal ? terminalOf(i.terminal) : undefined;
    return old && old.kind !== "shell" && !old.running;
  });
  update(key, (p) => {
    const next = opened(withItem(p, terminalItem(t), { front: !typing || get(focusOn) === t.id }));
    return { ...next, items: next.items.filter((i) => i.id === next.active || !over.some((o) => o.id === i.id)) };
  });
  for (const o of over) if (!at(key).items.some((i) => i.id === o.id)) terminal.close(o.terminal ?? "").catch(() => {});
}

/** Brings terminal `id` to the front of the pane it is in, ready to type.
 *  False when it is in none. */
export function showTerminal(id: string): boolean {
  for (const [key, p] of Object.entries(get(panes))) {
    const item = p.items.find((i) => i.terminal === id);
    if (!item) continue;
    update(key, (q) => opened({ ...q, active: item.id }));
    focusOn.set(id);
    return true;
  }
  return false;
}

/** Drops the tabs of terminals that are gone, from an earlier run of the app too. */
export function paneForgetTerminals(there: Set<string>, hasInfo: (key: string) => boolean) {
  for (const [key, p] of Object.entries(get(panes))) {
    const next = withoutTerminals(p, there, hasInfo(key));
    if (next !== p) setPane(key, next);
  }
}

/** Changes one item, in whichever pane holds it: a side chat's answer can
 *  come while another tab is in front. */
function patchItem(id: string, patch: Partial<PaneItem>) {
  const key = Object.entries(get(panes)).find(([, p]) => p.items.some((i) => i.id === id))?.[0];
  if (key) update(key, (p) => ({ ...p, items: p.items.map((i) => (i.id === id ? { ...i, ...patch } : i)) }));
}

/** The session a side chat goes on in: kept, so it reopens on it. "" starts it over. */
export const paneChatStarted = (id: string, session: string) => patchItem(id, { session });

/** A side chat's model choice, kept on its tab. */
export const paneChatModel = (id: string, model: string, effort: string) => patchItem(id, { model, effort });

/** A page in the side pane of tab `key`, made its front tab; one already
 *  there with the same id (or address) is reused. */
export function panePage(key: string, url: string, id?: string, owner: string | null = null): string {
  const existing = get(tabs).find((t) => t.pane && t.group === key && (id ? t.id === id : t.url === url));
  if (existing && url && existing.url !== url) tabs.update((list) => list.map((t) => (t.id === existing.id ? { ...t, url, title: hostOf(url) } : t)));
  const pid = existing?.id ?? newPanePage(key, url, id, owner).id;
  update(key, (p) => withItem(p, { id: pid, kind: "browser" }));
  return pid;
}

/** Shuts a page's native view and forgets its tab. */
function closePage(id: string) {
  api.browserClose(id).catch(() => {});
  dropTabPrompts(id);
  tabs.update((list) => list.filter((t) => t.id !== id));
}

/** Closes item `id`. The last one on a pane without Session info folds the pane away. */
export function paneClose(id: string, key = ctx().key, hasInfo = ctx().hasInfo) {
  const p = at(key);
  const item = p.items.find((i) => i.id === id);
  if (!item) return;
  if (item.kind === "browser") closePage(id);
  if (item.kind === "terminal" && item.terminal) terminal.close(item.terminal).catch(() => {});
  if (item.kind === "file") paneDocs.update(({ [id]: _, ...rest }) => rest);
  if (item.kind === "chat" || item.kind === "agent") dropDraftAt(sideDraftKey(id));
  const was = key === ctx().key && visible(key, hasInfo);
  setPane(key, withoutItem(p, id, hasInfo));
  if (was && !visible(key, hasInfo)) void tick().then(restoreFocus);
}

/** A page tab that is leaving: out of the pane it sits in, if any. */
export function paneForgetPage(id: string, key: string, hasInfo: boolean) {
  const p = get(panes)[key];
  if (p?.items.some((i) => i.id === id)) setPane(key, withoutItem(p, id, hasInfo));
}

/** Tab `key` closed: its pane goes. Its pages are closed with the tab, and
 *  the person's own shells; what an agent runs in a terminal goes on. */
export function dropPane(key: string) {
  const all = get(panes);
  if (!(key in all)) return;
  for (const { id: item, kind, terminal: id } of all[key].items) {
    if (id && terminalOf(id)?.kind === "shell") terminal.close(id).catch(() => {});
    if (kind === "chat" || kind === "agent") dropDraftAt(sideDraftKey(item));
  }
  const { [key]: _, ...rest } = all;
  panes.set(rest);
}

/** A file or note in a tab's side pane, in front unless `front` is false
 *  and something else is; `max` fills the window with it. */
export function paneFile(key: string, doc: ArtifactDoc, path: string, note: boolean, opts: { front?: boolean; max?: boolean } = {}) {
  const id = `file:${path}`;
  paneDocs.update((docs) => {
    const old = docs[id];
    return { ...docs, [id]: old && old.content !== doc.content ? { ...doc, version: old.version + 1 } : (old ?? doc) };
  });
  update(key, (p) => {
    const next = withItem(p, { id, kind: "file", path, note }, { front: opts.front });
    return opts.max === undefined ? next : { ...next, mode: opts.max ? "maximized" : "docked" };
  });
}

/** A file from the files list, opened as a tab beside it. */
export function paneOpenFile(path: string, key = ctx().key) {
  const item: PaneItem = { id: `file:${path}`, kind: "file", path };
  update(key, (p) => withItem(p, item));
}

export function paneDoc(id: string, doc: ArtifactDoc) {
  paneDocs.update((docs) => ({ ...docs, [id]: doc }));
}

let paneShowedPage = false;
/** The pane's page left the screen: its native view must go too, unless a
 *  page tab is showing one. */
export function notePaneView(showsPage: boolean, pageTabVisible: boolean) {
  if (showsPage === paneShowedPage) return;
  paneShowedPage = showsPage;
  if (!showsPage && !pageTabVisible) api.browserHide().catch(() => {});
}

export function resizePane(width: number, info: boolean) {
  if (info) infoWidth.set(Math.min(INFO_MAX, Math.max(INFO_MIN, Math.round(width))));
  else paneWidth.set(Math.min(PANE_MAX, Math.max(PANE_MIN, Math.round(width))));
}

// The tab list hands pane pages and closing tabs to the panes.
bindPaneHooks({
  show(page) {
    if (!page.group) return;
    panePage(page.group, page.url ?? "", page.id);
    openPane(page.group);
  },
  closing(closed, hostHasInfo) {
    if (closed.pane && closed.group) paneForgetPage(closed.id, closed.group, hostHasInfo);
    dropPane(closed.id);
  },
});

export { INFO_TAB };
