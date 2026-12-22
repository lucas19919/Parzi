// Where pages, sessions, files and notes open in the window: a tab of their
// own, a tab stacked under a session, or the side pane of the tab in front.
// App.svelte lends what it shows (the tab in front, its pane, its folder)
// through an OpenHost; the tab and pane lists are read from their stores.

import { get } from "svelte/store";
import { api, brain, type SessionMeta } from "./api";
import { ABS_PATH, IS_MD, hostSessionOf, sameDocId } from "./appRules";
import { fileDoc as diskDoc, imageDoc, isImagePath } from "./FileReader.svelte";
import { openPane, paneClose, paneDoc, paneFile, panePage, panes } from "./paneStore";
import type { PaneItem } from "./sidePane";
import { activeId, addTab, closeTab, patchTab, selectTab, tabs } from "./tabStore";
import { artifactTab, displayTitle, ensureComposer, hostOf, pageTab, placeTab, sessionTab, type ArtifactDoc, type Tab } from "./tabs";
import { toast, toastError } from "./toast";

/** What the window shows now, as the openers need it. */
export interface OpenHost {
  /** The tab in front. */
  tab(): Tab;
  /** The session the tab in front belongs to: its own, or the one it is stacked under. */
  group(): string | null;
  /** The tab whose side pane shows, or "". */
  paneKey(): string;
  /** The tab in front has a pane of tabs (a session, Home or a file). */
  paneHere(): boolean;
  /** The tab in front is a session (or a cover) with its Session info. */
  sessionHasInfo(): boolean;
  /** The folder the tab in front works in. */
  folder(): string;
  /** The folder of the session last worked on, for a new tab. */
  recentFolder(): string | undefined;
  threads(): SessionMeta[];
  /** The tab in front shows a conversation already. */
  hasEvents(): boolean;
  coverOn(): boolean;
  clearCover(): void;
}

export type OpenFileOpts = { hash?: string; standalone?: boolean; fallbackNote?: string };
export type OpenNoteOpts = { hash?: string; fallbackDisk?: string };

export function createOpeners(host: OpenHost) {
  let anchorSeq = 0;
  const paneLoading = new Set<string>();

  /** A file or brain note as a doc; `null` when it can't be read as text. */
  async function readDoc(path: string, note: boolean): Promise<ArtifactDoc | null> {
    if (note) {
      const content = await brain.read(path).catch(() => null);
      if (content == null) return null;
      const title = path.split("/").pop()?.replace(/\.md$/i, "") || path;
      return { id: path, title, kind: "markdown", content, version: 1 };
    }
    if (isImagePath(path)) return imageDoc(path);
    const content = await api.readTextFile(path).catch(() => null);
    return content == null ? null : diskDoc(path, content);
  }

  /** A page opens in a side pane: an agent's own (owner) in its session
   *  tab's, one the person opens in the pane of the tab they're on. Only
   *  with no such tab (a page tab is open) does it get a tab of its own. */
  function openPage(url: string, id?: string, owner?: string | null, background = false) {
    if (!url) return;
    const tab = host.tab();
    const list = get(tabs);
    const paneTab = owner ? list.find((t) => t.kind === "session" && t.sessionId === owner && !t.pane) : host.paneHere() ? tab : undefined;
    if (paneTab) {
      panePage(paneTab.id, url, id, owner ?? null);
      if (!background && paneTab.id !== get(activeId)) selectTab(paneTab.id);
      if (!background || paneTab.id === get(activeId)) openPane(paneTab.id);
      return;
    }
    if (!background && host.coverOn()) host.clearCover();
    const at = owner ?? host.group();
    const existing = get(tabs).find((t) => (id ? t.id === id : t.kind === "page" && t.url === url && (t.owner ?? t.group ?? null) === at));
    if (existing) {
      if (url && existing.url !== url) patchTab(existing.id, { url, title: hostOf(url) });
      if (owner !== undefined && existing.owner !== owner) patchTab(existing.id, { owner: owner ?? null });
      if (!background) selectTab(existing.id);
      return;
    }
    const t = pageTab(url, id, owner ?? null, owner ? null : host.group());
    t.composer = ensureComposer(t.composer);
    tabs.set(placeTab(get(tabs), t, get(activeId), at));
    if (!background) selectTab(t.id);
  }

  /** A new window a page opens: beside it in its side pane, or a tab after it. */
  function openFromPage(opener: string, url: string) {
    const from = get(tabs).find((t) => t.id === opener) ?? null;
    const owner = from?.owner ?? null;
    // A page in a side pane opens its new windows beside it, in the same pane.
    if (from?.pane && from.group) {
      const pid = panePage(from.group, url, undefined, owner);
      api.browserPrepare(pid, url, owner).catch(() => {});
      return;
    }
    const t = pageTab(url, undefined, owner);
    tabs.set(placeTab(get(tabs), t, opener));
    if (!owner) selectTab(t.id);
    api.browserPrepare(t.id, url, owner).catch(() => {});
  }

  function openSession(id: string) {
    const existing = get(tabs).find((t) => t.sessionId === id);
    if (existing) {
      selectTab(existing.id);
      return;
    }
    const threads = host.threads();
    const title = displayTitle(threads.find((t) => t.id === id)?.title, "Session");
    const parent = hostSessionOf(threads, get(tabs), id);
    if (parent) {
      const t = { ...sessionTab(id, title), group: parent };
      t.composer = ensureComposer(t.composer);
      tabs.set(placeTab(get(tabs), t, get(activeId), parent));
      selectTab(t.id);
      return;
    }
    const tab = host.tab();
    if (tab.kind === "session" && !tab.sessionId && !host.hasEvents()) {
      patchTab(tab.id, { sessionId: id, title });
      selectTab(tab.id);
    } else {
      addTab(sessionTab(id, title));
    }
  }

  /** A doc in a tab stacked under `at`; an open one is refreshed, not doubled. */
  function openDocTab(doc: ArtifactDoc, at: string | null, file: boolean, background = false, hash?: string) {
    const list = get(tabs);
    const existing =
      list.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id) && (t.group ?? null) === at) ??
      (at === null ? list.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id)) : undefined);
    const nextAnchor = hash ? { hash, seq: ++anchorSeq } : undefined;
    if (existing) {
      const changed = existing.doc?.content !== doc.content;
      const nextDoc = changed ? { ...doc, version: (existing.doc?.version ?? 0) + 1 } : existing.doc;
      const patch: Partial<Tab> = { doc: nextDoc, title: doc.title };
      if (nextAnchor) patch.anchor = nextAnchor;
      patchTab(existing.id, patch);
      if (!background) selectTab(existing.id);
      return;
    }
    const t = artifactTab(doc, at, file);
    if (nextAnchor) t.anchor = nextAnchor;
    tabs.set(placeTab(get(tabs), t, get(activeId), at));
    if (!background) selectTab(t.id);
  }

  /** A file or note shown as a tab in the session's side pane; false
   *  when there is no session pane to show it in. */
  function paneShowDoc(doc: ArtifactDoc, path: string, note = false): boolean {
    const key = host.paneKey();
    if (!key || !host.sessionHasInfo()) return false;
    paneFile(key, doc, path, note);
    openPane(key);
    return true;
  }

  /** A file opened on its own: a session tab whose side pane fills the
   *  window with it. Folding the pane back gives the composer beside it. */
  function openFileSession(doc: ArtifactDoc, path: string, note = false) {
    const id = `file:${path}`;
    const paneOf = get(panes);
    const at = get(tabs).find((t) => t.kind === "session" && !t.sessionId && t.filePath === path && paneOf[t.id]?.items.some((i) => i.id === id));
    if (at) {
      paneFile(at.id, doc, path, note, { max: true });
      selectTab(at.id);
      return;
    }
    const t: Tab = { ...sessionTab(null, doc.title), filePath: path, cwd: host.folder() || host.recentFolder() };
    t.composer = ensureComposer(t.composer);
    tabs.set(placeTab(get(tabs), t, get(activeId), null));
    paneFile(t.id, doc, path, note, { max: true });
    selectTab(t.id);
  }

  /** Reads the file a pane tab shows; one that can't be read closes with a word. */
  async function loadPaneDoc(item: PaneItem) {
    if (!item.path || paneLoading.has(item.id)) return;
    const key = host.paneKey();
    const info = host.sessionHasInfo();
    paneLoading.add(item.id);
    const doc = await readDoc(item.path, !!item.note).catch(() => null);
    paneLoading.delete(item.id);
    if (doc) paneDoc(item.id, doc);
    else {
      toast(`Couldn't open ${item.path.split(/[\/]/).pop()}`, true);
      paneClose(item.id, key, info);
    }
  }

  /** A linked file opens in a tab stacked under the session; one that isn't
   *  text opens outside Parzi. */
  async function openFile(path: string, opts: OpenFileOpts = {}) {
    const at = opts.standalone ? null : host.group();
    if (isImagePath(path)) {
      openDocTab(imageDoc(path), at, true, false, opts.hash);
      return;
    }
    let content: string | null = null;
    let readErr: unknown = null;
    try {
      content = await api.readTextFile(path);
    } catch (e) {
      readErr = e;
    }
    if (content !== null) {
      // Markdown opens in the browser side bar on a session, beside the chat.
      if (!opts.standalone && IS_MD.test(path) && paneShowDoc(diskDoc(path, content), path)) return;
      openFileSession(diskDoc(path, content), path);
      return;
    }
    if (opts.fallbackNote) {
      const noteDoc = await readDoc(opts.fallbackNote, true);
      if (noteDoc) {
        if (!opts.standalone && paneShowDoc(noteDoc, opts.fallbackNote, true)) return;
        openFileSession(noteDoc, opts.fallbackNote, true);
        return;
      }
    }
    if (IS_MD.test(path)) {
      const leaf = path.split(/[\\/]/).pop() || path;
      const msg = String(readErr ?? "");
      toast(/too large/i.test(msg) ? msg : `Couldn't find ${leaf}`, true);
      return;
    }
    await api.openFilePath(path).catch(toastError);
  }

  async function openNote(path: string, opts: OpenNoteOpts = {}) {
    const doc = await readDoc(path, true);
    if (doc) {
      if (paneShowDoc(doc, path, true)) return;
      openFileSession(doc, path, true);
      return;
    }
    if (opts.fallbackDisk) {
      await openFile(opts.fallbackDisk, { hash: opts.hash });
      return;
    }
    toast("That note can't be read.", true);
  }

  function openArtifact(doc: ArtifactDoc) {
    openDocTab(doc, host.group(), doc.kind === "markdown" || doc.kind === "md");
  }

  /** Files the OS asked Parzi to open (a double-click, "Open with"). */
  async function drainPendingFiles() {
    const paths = await api.takePendingFiles().catch(() => [] as string[]);
    for (const p of paths) {
      if (p) await openFile(p, { standalone: true });
    }
  }

  /** File tabs restored from the last run read their files again. */
  async function hydrateRestoredFiles() {
    const pending = get(tabs).filter((t) => t.kind === "artifact" && t.file && t.filePath && !t.doc);
    for (const t of pending) {
      const path = t.filePath!;
      const doc = await readDoc(path, !ABS_PATH.test(path));
      if (!get(tabs).some((x) => x.id === t.id)) continue;
      if (!doc) {
        closeTab(t.id);
        continue;
      }
      // A file tab from before files opened as sessions becomes one, in place.
      const next: Tab = { ...sessionTab(null, doc.title), id: t.id, filePath: path, cwd: t.cwd ?? host.recentFolder(), composer: ensureComposer(t.composer) };
      tabs.set(get(tabs).map((x) => (x.id === t.id ? next : x)));
      paneFile(t.id, doc, path, !ABS_PATH.test(path), { max: true });
    }
  }

  function updateDocContent(tabId: string, docId: string, content: string) {
    const t = get(tabs).find((x) => x.id === tabId);
    if (!t?.doc || t.doc.id !== docId || t.doc.content === content) return;
    patchTab(tabId, { doc: { ...t.doc, content } });
  }

  /** An agent's ui.show_file: the file or note opens in a tab under its
   *  session, in the background. Errors go back to the agent. */
  async function showFileFor(session: string, path: string, note: boolean): Promise<{ text: string }> {
    const at = session || host.group();
    const doc = await readDoc(path, note);
    if (!doc) {
      if (note) throw new Error(`There is no note ${path} in the brain, and no file of that name in the session's folder.`);
      throw new Error(`${path} can't be read as text.`);
    }
    // Into the session's own side pane, beside its chat, without taking focus.
    const tab = get(tabs).find((t) => t.kind === "session" && !t.pane && t.sessionId === session);
    if (tab) {
      paneFile(tab.id, doc, path, note);
      if (tab.id === get(activeId)) openPane(tab.id);
      return { text: `${path} is open in the session's side pane.` };
    }
    openDocTab(doc, at, true, true);
    return { text: `${path} is open in a tab under the session.` };
  }

  return {
    openPage,
    openFromPage,
    openSession,
    openFile,
    openNote,
    openArtifact,
    loadPaneDoc,
    drainPendingFiles,
    hydrateRestoredFiles,
    updateDocContent,
    showFileFor,
  };
}
