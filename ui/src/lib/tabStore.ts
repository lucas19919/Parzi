import { derived, get, writable } from "svelte/store";
import { api } from "./api";
import { closedTabs, loadTabs, saveTabs } from "./browserData";
import { dropTabPrompts } from "./browserState";
import { popReopenable, pushClosed } from "./pageRules";
import { displayTitle, ensureComposer, sessionTab, type Tab } from "./tabs";

/** The window's tabs: the top strip's sessions, pages and files, and the
 *  pages that live in a tab's side pane. Which one is in front, the order,
 *  closing and reopening, and keeping them across restarts. What opening a
 *  tab shows (a session's thread, a draft) is the window's, told through
 *  bindTabHooks; what a side pane does with its own pages is paneStore's,
 *  told through bindPaneHooks. */

const isDraft = (t: Tab) => t.kind === "session" && !t.sessionId;
const emptyDraft = (t: Tab) => isDraft(t) && !t.composer?.input?.trim() && !t.composer?.attachments?.length;

/** At most one empty Home tab: restarts and closes do not pile them up. */
export function oneEmptyDraft(list: Tab[]): Tab[] {
  let kept = false;
  return list.filter((t) => {
    if (!emptyDraft(t)) return true;
    if (kept) return false;
    kept = true;
    return true;
  });
}

function restoredList(): { list: Tab[]; active: string } {
  const restored = loadTabs();
  const saved = restored?.tabs ?? [];
  const list = oneEmptyDraft(
    (saved.length ? saved : [sessionTab()]).map((t) => {
      const c = ensureComposer((t as Partial<Tab>).composer);
      if (c.model === "auto") c.model = "";
      return { ...t, title: displayTitle((t as Partial<Tab>).title, (t as Partial<Tab>).kind === "page" ? "New page" : "New session"), composer: c };
    }),
  );
  const active = restored?.active && list.some((t) => t.id === restored.active) ? restored.active : list[0].id;
  return { list, active };
}

const start = restoredList();
export const tabs = writable<Tab[]>(start.list);
export const activeId = writable<string>(start.active);
/** The top strip: pane pages show in their tab's side pane instead. */
export const stripTabs = derived(tabs, (list) => list.filter((t) => !t.pane));

/** The tab list as it is saved: only what a restart needs, so a page's
 *  loading spinner or zoom does not write the list again. */
export function tabsKey(list: Tab[], active: string): string {
  return JSON.stringify([active, list.map((t) => [t.id, t.kind, t.title, t.url ?? "", t.sessionId ?? "", t.owner ?? "", t.group ?? "", t.cwd ?? "", t.filePath ?? ""])]);
}

let savedKey = "";
derived([tabs, activeId], (pair) => pair).subscribe(([list, active]) => {
  const key = tabsKey(list, active);
  if (key === savedKey) return;
  savedKey = key;
  saveTabs(list, active);
});

export interface TabHooks {
  /** A tab came to the front: show what it holds. */
  selected(t: Tab): void;
  /** Whether a session is still there to reopen. */
  sessionExists(id: string): boolean;
  openSession(id: string): void;
  openPage(url: string): void;
  /** Whether tab `t`'s side pane has the pinned Session info. */
  hasInfo(t: Tab): boolean;
}
let hooks: TabHooks = {
  selected: () => {},
  sessionExists: () => true,
  openSession: () => {},
  openPage: () => {},
  hasInfo: (t) => t.kind === "page" || (t.kind === "session" && !!t.sessionId),
};
export function bindTabHooks(h: Partial<TabHooks>) {
  hooks = { ...hooks, ...h };
}

export interface PaneHooks {
  /** Bring a pane page forward in its tab's pane, instead of as a tab. */
  show(page: Tab): void;
  /** Tab `closed` is going: out of a pane it sits in, and its own pane goes. */
  closing(closed: Tab, hostHasInfo: boolean): void;
}
let paneHooks: PaneHooks = { show: () => {}, closing: () => {} };
export function bindPaneHooks(h: PaneHooks) {
  paneHooks = h;
}

export function hasInfoOf(t: Tab | undefined): boolean {
  return !!t && hooks.hasInfo(t);
}

export const activeTab = (): Tab | undefined => {
  const id = get(activeId);
  return get(tabs).find((t) => t.id === id);
};

export function patchTab(id: string, patch: Partial<Tab>) {
  tabs.update((list) => list.map((t) => (t.id === id ? { ...t, ...patch } : t)));
}

export function selectTab(id: string) {
  const list = get(tabs);
  const next = list.find((t) => t.id === id);
  if (!next) return;
  // A pane page shows in its tab's side pane, not as a tab of its own.
  if (next.pane && next.group && list.some((t) => t.id === next.group)) {
    paneHooks.show(next);
    if (get(activeId) !== next.group) selectTab(next.group);
    return;
  }
  activeId.set(id);
  hooks.selected(next);
}

export function addTab(t: Tab) {
  t.composer = ensureComposer(t.composer);
  tabs.update((list) => [...list, t]);
  selectTab(t.id);
}

export function moveTab(id: string, to: number) {
  const list = [...get(tabs)];
  const from = list.findIndex((t) => t.id === id);
  if (from < 0 || from === to) return;
  const [moved] = list.splice(from, 1);
  list.splice(Math.max(0, Math.min(to, list.length)), 0, moved);
  tabs.set(list);
}

/** The top strip leaves pane pages out, so its places map back to the full list. */
export function moveStripTab(id: string, to: number) {
  const target = get(stripTabs)[to];
  const list = get(tabs);
  moveTab(id, target ? list.findIndex((t) => t.id === target.id) : list.length);
}

/** Closes a tab, with the pages its session opened and those in its side
 *  pane, and brings forward the tab it belonged to or its neighbour. */
export function closeTab(id: string) {
  const list = get(tabs);
  const idx = list.findIndex((t) => t.id === id);
  if (idx < 0) return;
  const closed = list[idx];
  paneHooks.closing(closed, hasInfoOf(list.find((t) => t.id === closed.group)));
  const under = closed.kind === "page" ? (closed.owner ?? closed.group ?? null) : null;
  const doomed = new Set([id]);
  const closingSession = closed.kind === "session" ? closed.sessionId : null;
  for (const t of list) {
    if (t.kind === "page" && t.owner && closingSession && t.owner === closingSession) doomed.add(t.id);
    if (t.pane && t.group === id) doomed.add(t.id);
  }
  for (const dead of doomed) {
    const t = list.find((x) => x.id === dead);
    if (t?.kind === "page") {
      api.browserClose(dead).catch(() => {});
      dropTabPrompts(dead);
      const url = t.url;
      if (url) closedTabs.update((all) => pushClosed(all, { url, title: t.title, at: Date.now() }));
    }
  }
  // Pushed last, so the tab the person closed is the first one Ctrl+Shift+T brings back.
  if (closed.kind === "session" && closed.sessionId) {
    const sessionId = closed.sessionId;
    closedTabs.update((all) => pushClosed(all, { url: "", title: closed.title, at: Date.now(), sessionId }));
  }
  const kept = list.filter((t) => !doomed.has(t.id));
  if (!kept.length) {
    const fresh = sessionTab();
    tabs.set([fresh]);
    selectTab(fresh.id);
    return;
  }
  tabs.set(kept);
  if (!doomed.has(get(activeId))) return;
  const home = under ? kept.find((t) => t.kind === "session" && t.sessionId === under) : undefined;
  if (home) return selectTab(home.id);
  if (closed.kind === "artifact" && closed.group) {
    const g = closed.group;
    const parent = kept.find((t) => t.id === g) ?? kept.find((t) => t.kind === "session" && t.sessionId === g);
    if (parent) return selectTab(parent.id);
  }
  selectTab(kept[Math.max(0, Math.min(idx, kept.length - 1))].id);
}

/** Ctrl+Shift+T: the last closed session or page that can still be opened. */
export function reopenClosed() {
  const [last, rest] = popReopenable(get(closedTabs), hooks.sessionExists);
  closedTabs.set(rest);
  if (!last) return;
  if (last.sessionId) hooks.openSession(last.sessionId);
  else hooks.openPage(last.url);
}
