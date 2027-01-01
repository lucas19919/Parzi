import type { CoverKind } from "./appRules";
import { get } from "svelte/store";
import type { AppAction } from "./actions";
import { api } from "./api";
import { togglePane, toggleInfo, paneLaunch, setPaneMode } from "./paneStore";
import { board } from "./providerStore";
import { effortsFor } from "./providerRows";
import { compact, permissionMode, stop, threadList } from "./sessionController";
import { activeId, closeTab, reopenClosed, selectTab, stripTabs, tabs } from "./tabStore";
import { toAddress, type Tab, type TabComposerState } from "./tabs";
import { cycledTab, keyName, tabNamed } from "./keys";

export { cycledTab, keyName, tabNamed };
import { applyThemeCss, refreshBackground } from "./theme";

/** Parzi's keyboard shortcuts and the actions agents (and the command line) run by name. */

export interface CommandHost {
  tab(): Tab;
  /** The tab in front has a side pane (its key), and one of tabs (here). */
  paneKey(): string;
  paneHere(): boolean;
  paneMax(): boolean;
  paneDrawer(): boolean;
  canFind(): boolean;
  findOpen(): boolean;
  openFind(): void;
  closeFind(): void;
  immersive(): boolean;
  setImmersive(on: boolean): Promise<void> | void;
  focusAddress(): void;
  coverOn(): boolean;
  clearCover(): void;
  /** An overlay (a menu, a dialog) is open and takes Escape itself. */
  covered(): boolean;
  toggleManager(): void;
  toggleSettings(): void;
  newSession(): void;
  /** Goes to the next session that waits for the person, or ended unseen; false when none does. */
  nextWaiting(): boolean;
  swapMainAndSide(): void;
  dockToSide(): void;
  // For the named actions:
  hasSession(): boolean;
  infoShown(): boolean;
  openPage(url: string): void;
  openSession(id: string): void;
  openFile(path: string): Promise<void>;
  openSettings(section: string): void;
  showCover(kind: CoverKind): void;
  composer(): TabComposerState;
  composerChanged(): void;
}

/** Runs shortcut `name`; false when it does nothing here. */
export function shortcut(name: string, h: CommandHost): boolean {
  if (name === "ctrl+p" || name === "ctrl+k") h.toggleManager();
  else if (name === "ctrl+f") {
    if (!h.canFind()) return false;
    h.openFind();
  } else if (name === "ctrl+t") h.newSession();
  else if (name === "ctrl+w") closeTab(get(activeId));
  else if (name === "ctrl+comma") h.toggleSettings();
  else if (name === "ctrl+j" || name === "ctrl+shift+a") toggleInfo(undefined, { focus: true });
  else if (name === "ctrl+b" && h.paneKey()) togglePane(undefined, { focus: true });
  else if (name === "ctrl+shift+t") reopenClosed();
  else if (name === "ctrl+shift+n") h.nextWaiting();
  else if (name === "ctrl+shift+x") h.swapMainAndSide();
  else if (name === "ctrl+shift+m") h.dockToSide();
  else if (name === "f11") void h.setImmersive(!h.immersive());
  else if (name === "ctrl+l") {
    if (h.tab().kind === "page") {
      void h.setImmersive(false);
      h.focusAddress();
    } else if (h.paneHere()) paneLaunch();
  } else if (name === "ctrl+tab" || name === "ctrl+shift+tab") {
    const next = cycledTab(get(stripTabs), get(activeId), name === "ctrl+tab" ? 1 : -1);
    if (next) selectTab(next);
  } else return false;
  return true;
}

/** Escape, when nothing nearer took it: the drawer, find, full screen, a full pane, a cover, in that order. */
export function escape(h: CommandHost) {
  if (h.paneDrawer() && !h.findOpen()) return setPaneMode("closed");
  if (h.covered()) return;
  if (h.findOpen()) h.closeFind();
  else if (h.immersive()) void h.setImmersive(false);
  else if (h.paneMax()) setPaneMode("docked");
  else if (h.coverOn()) h.clearCover();
}

export function onKey(e: KeyboardEvent, h: CommandHost) {
  const name = keyName(e);
  if (name && shortcut(name, h)) e.preventDefault();
  else if (e.key === "Escape" && !e.defaultPrevented) escape(h);
}

/** What Parzi can do by name. A surface that is not here an agent still
 *  reaches with app_screen and app_click. */
export function appActions(h: CommandHost): AppAction[] {
  const onOff = (v: unknown, now: boolean) => (typeof v === "boolean" ? v : !now);
  const named = (raw: unknown) => tabNamed(raw, get(tabs), h.tab());
  const composer = (change: (c: TabComposerState) => void) => {
    change(h.composer());
    h.composerChanged();
  };
  const theme = async (change: (t: Awaited<ReturnType<typeof api.getTheme>>) => void) => {
    const t = await api.getTheme();
    change(t);
    await api.saveTheme(t);
    applyThemeCss(await api.getThemeCss());
    document.dispatchEvent(new CustomEvent("parzi:theme"));
  };
  return [
    { id: "tabs.list", title: "List the open tabs", run: () => get(tabs).map((t) => `${t.id === get(activeId) ? "* " : ""}${t.kind} "${t.title || "New session"}" (${t.id})${t.url ? ` ${t.url}` : ""}`).join("\n") },
    { id: "tabs.new", title: "Open a new session tab (Home)", run: () => void h.newSession() },
    {
      id: "page.open",
      title: "Open a web page in a browser tab",
      args: [{ name: "url", type: "string", required: true, about: "an address or words to search" }],
      run: (a) => {
        const url = toAddress(String(a.url ?? ""));
        if (!url) throw new Error("Say which page to open.");
        h.openPage(url);
        return `Opened ${url}.`;
      },
    },
    {
      id: "tabs.select",
      title: "Switch to a tab by title or id",
      args: [{ name: "tab", type: "string", required: true }],
      run: (a) => {
        const t = named(a.tab);
        if (!t) throw new Error(`No tab "${a.tab}".`);
        selectTab(t.id);
        return `Switched to "${t.title || "New session"}".`;
      },
    },
    {
      id: "tabs.close",
      title: "Close a tab (the current one if none is named)",
      args: [{ name: "tab", type: "string" }],
      run: (a) => {
        const t = named(a.tab);
        if (!t) throw new Error(`No tab "${a.tab}".`);
        closeTab(t.id);
        return `Closed "${t.title || "the tab"}".`;
      },
    },
    { id: "tabs.reopen", title: "Reopen the last closed tab", run: () => void reopenClosed() },
    { id: "sessions.show", title: "Show the list of sessions", run: () => void h.showCover("sessions") },
    {
      id: "sessions.open",
      title: "Open a session by id or title",
      args: [{ name: "session", type: "string", required: true }],
      run: (a) => {
        const want = String(a.session).toLowerCase();
        const list = get(threadList);
        const hit = list.find((t) => t.id === a.session || t.id.startsWith(want) || t.title.toLowerCase() === want) ?? list.find((t) => t.title.toLowerCase().includes(want));
        if (!hit) throw new Error(`No session "${a.session}".`);
        h.openSession(hit.id);
        return `Opened "${hit.title}".`;
      },
    },
    { id: "sessions.next", title: "Go to the next session that waits for the person", run: () => (h.nextWaiting() ? "Opened it." : "No session waits.") },
    { id: "session.stop", title: "Stop the current session's run", when: () => h.hasSession(), run: async () => { await stop(); return "Stopped."; } },
    { id: "session.compact", title: "Summarise the current session to free context", when: () => h.hasSession(), run: async () => { await compact(); return "Compacting the session."; } },
    {
      id: "settings.open",
      title: "Open Settings at a page",
      args: [{ name: "section", type: "string", choices: ["general", "setup", "projects", "providers", "connections", "appearance"] }],
      run: (a) => {
        h.openSettings(String(a.section ?? "general"));
        return `Opened Settings, ${a.section ?? "general"}. Use app_screen to see its controls.`;
      },
    },
    { id: "settings.close", title: "Close Settings or the sessions list", when: () => h.coverOn(), run: () => void h.clearCover() },
    {
      id: "sidebar.toggle",
      title: "Show or hide the session's side column",
      args: [{ name: "open", type: "boolean" }],
      run: (a) => {
        const open = onOff(a.open, h.infoShown());
        toggleInfo(open);
        return open ? "The side column is open." : "The side column is hidden.";
      },
    },
    {
      id: "pane.swap",
      title: "Swap the main tab with the tab in front in the side pane",
      run: () => {
        h.swapMainAndSide();
        return "Swapped the main and side tabs.";
      },
    },
    {
      id: "files.open",
      title: "Open a file in a tab under the current session",
      args: [{ name: "path", type: "string", required: true }],
      run: async (a) => {
        await h.openFile(String(a.path));
        return `Opened ${a.path}.`;
      },
    },
    {
      id: "window.fullscreen",
      title: "Turn full screen on or off",
      args: [{ name: "on", type: "boolean" }],
      run: async (a) => {
        await h.setImmersive(onOff(a.on, h.immersive()));
        return h.immersive() ? "Full screen is on." : "Full screen is off.";
      },
    },
    {
      id: "composer.model",
      title: "Pick the model for the next message",
      args: [{ name: "model", type: "string", required: true, choices: () => get(board).flatMap((b) => b.models.map((m) => `${b.provider}/${m.id}`)) }],
      run: (a) => {
        composer((c) => (c.model = String(a.model)));
        return `The next message goes to ${a.model}.`;
      },
    },
    {
      id: "composer.effort",
      title: "Set the reasoning effort",
      args: [{ name: "effort", type: "string", required: true, choices: () => effortsFor(h.composer().model, get(board)) }],
      run: (a) => {
        composer((c) => (c.effort = String(a.effort)));
        return `Effort is ${a.effort}.`;
      },
    },
    {
      id: "composer.permission",
      title: "Set what agents may do without asking",
      args: [{ name: "mode", type: "string", required: true, choices: ["supervised", "auto", "full"] }],
      run: (a) => {
        permissionMode.set(String(a.mode));
        return `Permission is ${a.mode}.`;
      },
    },
    {
      id: "composer.draft",
      title: "Write text into the composer for the person to send",
      args: [{ name: "text", type: "string", required: true }],
      run: (a) => {
        composer((c) => (c.input = String(a.text)));
        return "The text is in the composer; the person sends it.";
      },
    },
    {
      id: "appearance.theme",
      title: "Apply a theme pack",
      args: [{ name: "pack", type: "string", required: true }],
      run: async (a) => {
        const packs = await api.listPackInfos();
        const p = packs.find((x) => x.name.toLowerCase() === String(a.pack).toLowerCase());
        if (!p) throw new Error(`No theme "${a.pack}"; the themes are ${packs.map((x) => x.name).join(", ")}.`);
        applyThemeCss(await api.applyPack(p.name));
        await refreshBackground();
        document.dispatchEvent(new CustomEvent("parzi:theme"));
        return `Applied the ${p.name} theme.`;
      },
    },
    {
      id: "appearance.wallpaper",
      title: "Show the Home wallpaper as a band or the full window",
      args: [{ name: "show", type: "string", required: true, choices: ["band", "full"] }],
      run: async (a) => {
        await theme((t) => (t.background.fill = a.show === "full" ? "full" : "band"));
        return `The wallpaper shows as ${a.show === "full" ? "the full window" : "a band"}.`;
      },
    },
  ];
}
