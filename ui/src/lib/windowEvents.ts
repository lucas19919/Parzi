// The window's ears: what the backend, the native browser, the OS and the rest of the UI
// (document events) tell it, handed to App.svelte's handlers.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { onBrowser, onBrowserAsk, onBrowserKey, onBrowserOpen, onDesk, onOpenFiles, onResync, onRunEvent, type PageEvent } from "./api";
import { IS_MD } from "./appRules";
import { addPrompt } from "./browserState";
import type { DeskCmd } from "./desk";
import { boxAt, taking } from "./dropFiles";
import type { OpenFileDetail, OpenNoteDetail } from "./links";
import type { OpenFileOpts, OpenNoteOpts } from "./openers";
import { refreshUsage } from "./providerStore";
import { onRemoteStatus, refreshRemoteBoard } from "./remote";
import { onEvent, refreshThreads, reloadRemote } from "./sessionController";
import type { ArtifactDoc } from "./tabs";
import { toast } from "./toast";

export interface WindowHandlers {
  desk(cmd: DeskCmd): void;
  page(e: PageEvent): void;
  /** A page asked for a new window. */
  openFromPage(opener: string, url: string): void;
  /** A shortcut pressed while a native page had the keys. */
  shortcut(name: string): void;
  /** The OS has files for Parzi to open. */
  pendingFiles(): void;
  /** A new wallpaper (document event parzi:bg). */
  background(url: string): void;
  openPage(url: string): void;
  openArtifact(doc: ArtifactDoc): void;
  openNote(path: string, opts?: OpenNoteOpts): void;
  openFile(path: string, opts?: OpenFileOpts): void;
}

type Unlisten = Promise<() => void>;

function drop(un: Unlisten) {
  un.then((f) => f()).catch(() => {});
}

/** Listens for the backend's and the document's events. */
export function listenWindow(h: WindowHandlers): () => void {
  const unRun = onRunEvent(onEvent);
  const unResync = onResync(() => void refreshThreads());
  const unDesk = onDesk((cmd) => h.desk(cmd));
  const unPage = onBrowser((e) => h.page(e));
  const unOpen = onBrowserOpen((e) => h.openFromPage(e.tab, e.url));
  const unKey = onBrowserKey((name) => h.shortcut(name));
  const unAsk = onBrowserAsk((a) => addPrompt({ ...a }));
  const unOpenFiles = onOpenFiles(() => h.pendingFiles());
  // Files dropped on the window go to a composer. Markdown dropped beside
  // the composers opens on its own instead.
  let unDrop: Unlisten | null = null;
  try {
    unDrop = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      if (p.type === "leave") return taking.set(null);
      const at = boxAt(p.position.x / devicePixelRatio, p.position.y / devicePixelRatio);
      if (p.type !== "drop") return taking.set(at?.box ?? null);
      taking.set(null);
      const opens = p.paths.filter((path) => IS_MD.test(path) && !at?.exact);
      for (const path of opens) h.openFile(path, { standalone: true });
      const goes = p.paths.filter((path) => !opens.includes(path));
      if (goes.length) at?.box.add(goes);
    });
  } catch {}
  const onBg = (e: Event) => h.background((e as CustomEvent<string>).detail);
  const onOpenPage = (e: Event) => {
    const url = (e as CustomEvent<string>).detail ?? "";
    if (!url) return;
    h.openPage(url);
  };
  const onOpenArtifact = (e: Event) => {
    const doc = (e as CustomEvent<ArtifactDoc>).detail;
    if (doc?.content) h.openArtifact(doc);
  };
  const onOpenNote = (e: Event) => {
    const detail = (e as CustomEvent<string | OpenNoteDetail>).detail;
    if (typeof detail === "string") {
      if (detail) h.openNote(detail);
    } else if (detail?.path) {
      h.openNote(detail.path, { hash: detail.hash, fallbackDisk: detail.fallbackDisk });
    }
  };
  const onOpenFile = (e: Event) => {
    const detail = (e as CustomEvent<string | OpenFileDetail>).detail;
    if (typeof detail === "string") {
      if (detail) h.openFile(detail);
    } else if (detail?.path) {
      h.openFile(detail.path, { hash: detail.hash, fallbackNote: detail.fallbackNote });
    }
  };
  document.addEventListener("parzi:bg", onBg);
  document.addEventListener("parzi:open-page", onOpenPage);
  document.addEventListener("parzi:open-artifact", onOpenArtifact);
  document.addEventListener("parzi:open-note", onOpenNote);
  document.addEventListener("parzi:open-file", onOpenFile);
  return () => {
    document.removeEventListener("parzi:open-page", onOpenPage);
    document.removeEventListener("parzi:open-artifact", onOpenArtifact);
    document.removeEventListener("parzi:open-note", onOpenNote);
    document.removeEventListener("parzi:open-file", onOpenFile);
    for (const un of [unRun, unDesk, unResync, unPage, unOpen, unKey, unAsk, unOpenFiles]) drop(un);
    if (unDrop) drop(unDrop);
    document.removeEventListener("parzi:bg", onBg);
  };
}

/** Plan limits for the composer's ring: read now, after each turn ends, and every 5 minutes. */
export function pollUsage(): () => void {
  void refreshUsage();
  const un = onRunEvent((e) => {
    if (e.kind === "done" || e.kind === "error" || e.kind === "paused") void refreshUsage(true);
  });
  const every = setInterval(() => {
    if (!document.hidden) void refreshUsage();
  }, 5 * 60_000);
  return () => {
    clearInterval(every);
    drop(un);
  };
}

/** Follows the remote machine: says what it is doing, and reloads what it changed. */
export function watchRemote(h: { remoteOn(): boolean; settingsChanged(): void }): () => void {
  let remoteDown = false;
  const un = onRemoteStatus((s) => {
    if (s.state === "updating" || s.state === "ready") toast(s.detail);
    // Sync retries every two minutes and after each run: say a failure
    // once, until the remote comes back.
    else if (s.state === "error") {
      if (!remoteDown) toast(s.detail, true);
      remoteDown = true;
    }
    if (s.state === "up" || s.state === "synced" || s.state === "ready") remoteDown = false;
    if (s.state === "up" || s.state === "resync" || s.state === "ready") {
      void refreshThreads();
      if (h.remoteOn()) void refreshRemoteBoard().catch(() => {});
      reloadRemote();
    }
    if (s.state === "synced") void refreshThreads();
    if (s.state === "settings") h.settingsChanged();
  });
  return () => drop(un);
}
