// The window's ears: what the backend, the native browser, the OS and the
// rest of the UI (document events) tell it, handed to App.svelte's handlers.
// Each function returns its own undo.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { onBrowser, onBrowserAsk, onBrowserKey, onBrowserOpen, onDesk, onOpenFiles, onResync, onRunEvent, type PageEvent } from "./api";
import { IS_MD } from "./appRules";
import { addPrompt } from "./browserState";
import type { DeskCmd } from "./desk";
import type { OpenFileDetail, OpenNoteDetail } from "./links";
import type { OpenFileOpts, OpenNoteOpts } from "./openers";
import { refreshUsage } from "./providerStore";
import { isRemote, onRemoteStatus, refreshRemoteBoard } from "./remote";
import { onEvent, refreshThreads, reload } from "./sessionController";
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
  // Markdown files dropped on the window open on their own.
  let unDrop: Unlisten | null = null;
  try {
    unDrop = getCurrentWebview().onDragDropEvent((ev) => {
      if (ev.payload.type !== "drop") return;
      for (const p of ev.payload.paths) {
        if (IS_MD.test(p)) h.openFile(p, { standalone: true });
      }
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

/** Plan limits for the composer's ring: read now, then every 5 minutes while the window shows. */
export function pollUsage(): () => void {
  void refreshUsage();
  const every = setInterval(() => {
    if (!document.hidden) void refreshUsage();
  }, 5 * 60_000);
  return () => clearInterval(every);
}

/** Follows the remote machine: says what it is doing, and reloads what it changed. */
export function watchRemote(h: { remoteOn(): boolean; shown(): string | null; settingsChanged(): void }): () => void {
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
      if (isRemote(h.shown())) void reload();
    }
    if (s.state === "synced") void refreshThreads();
    if (s.state === "settings") h.settingsChanged();
  });
  return () => drop(un);
}
