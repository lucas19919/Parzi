<script lang="ts">
  import { DUR, EASE_OUT, MOVE, easeOut } from "./lib/motion";
  import { onMount, tick, type ComponentProps } from "svelte";
  import { fade } from "svelte/transition";
  import { api, brain, deskSync, terminal, type ChatEvent } from "./lib/api";
  import { defineActions } from "./lib/actions";
  import { ABS_PATH, familyActive as familyActiveOf, heldRowsOf, keepThread, problemReportUrl, recentFolderOf, restedThreads, settingsSectionFor, whereNow as whereNowOf, type CoverKind } from "./lib/appRules";
  import { runDeskCmd, type DeskHost } from "./lib/deskCommands";
  import { createOpeners } from "./lib/openers";
  import { navigatePage, pageEventHandler, recoverPage } from "./lib/pageEvents";
  import { listenWindow, pollUsage, watchRemote } from "./lib/windowEvents";
  import Toasts from "./lib/Toasts.svelte";
  import { readStore, writeStore } from "./lib/storage";
  import TopBar from "./lib/TopBar.svelte";
  import DefaultArt from "./lib/DefaultArt.svelte";
  import Omnibar from "./lib/Omnibar.svelte";
  import PanelHeader from "./lib/PanelHeader.svelte";
  import SessionInfo from "./lib/SessionInfo.svelte";
  import SidePane from "./lib/SidePane.svelte";
  import TerminalView from "./lib/TerminalView.svelte";
  import FilesBrowser from "./lib/FilesBrowser.svelte";
  import LauncherActions from "./lib/LauncherActions.svelte";
  import QuoteSelection from "./lib/QuoteSelection.svelte";
  import { bindMainComposer } from "./lib/composerQuotes";
  import { addQuote } from "./lib/quotes";
  import PaneStrip from "./lib/PaneStrip.svelte";
  import { EMPTY_PANE, INFO_TAB, keepsPane, paneMode, savePanes, sessionPaneItem, type PaneItem } from "./lib/sidePane";
  import {
    bindComposerFocus, infoDefault, infoWidth, narrow, notePaneView, openPane, paneAdd, paneClose,
    paneDetach, paneDoc, paneFile, panePage, paneReorder, paneSession,
    panePut, paneSubagent, paneContext, paneDocs, paneForgetTerminals, paneMeetsInfo, paneNewTab, paneOpenFile, panes,
    paneShell, paneTerminal, showTerminal,
    paneWidth, pickPane, resizePane, setPaneMode, togglePane, DRAWER_ROOM, INFO_MAX, INFO_MIN, PANE_MAX, PANE_MIN,
  } from "./lib/paneStore";
  import { nextOf, terminalNotice } from "./lib/noticeRules";
  import { forget, showWaiting, watchNotices } from "./lib/notices";
  import { homeless, paneIdOf, waitingFor, wants } from "./lib/terminalRules";
  import { focusOn, opened as terminalOpened, terminalList, terminalsById, terminalsKnown, watchTerminals } from "./lib/terminals";
  import FileReader from "./lib/FileReader.svelte";
  import FindBar from "./lib/FindBar.svelte";
  import ImageViewer from "./lib/ImageViewer.svelte";
  import Thread from "./lib/Thread.svelte";
  import KeptThread from "./lib/KeptThread.svelte";
  import { settledHeight } from "./lib/settledHeight";
  import PageView from "./lib/PageView.svelte";
  import BackCorner from "./lib/BackCorner.svelte";
  import ArtifactCard from "./lib/widgets/ArtifactCard.svelte";
  import { onboarded } from "./lib/browserData";
  import { activeId, addTab, bindTabHooks, closeTab, moveStripTab, patchTab, selectTab, tabs, tabsKey } from "./lib/tabStore";
  import StageCover from "./lib/StageCover.svelte";
  import { board, ensureBoard } from "./lib/providerStore";
  import { isRemote, loadRemoteInfo, refreshRemoteBoard, remote, remoteBoard, remoteInfo } from "./lib/remote";
  import { permissionFor } from "./lib/permission";
  import { provideClearSessions } from "./lib/sessions";
  import { applyThemeCss } from "./lib/theme";

  import { checkForUpdatesSoon } from "./lib/updateStore";
  import { artifactTab, ensureComposer, filesTab, hostOf, pageTab, placeTab, sessionTab, terminalTab, type Tab, type TabComposerState } from "./lib/tabs";
  import { subagentsOf } from "./lib/timeline";

  import { sessionWaits, waitsOf, watchWaits } from "./lib/waits";
  import { sessionMarks, watchActivity, type SessionMark } from "./lib/activity";

  import { keyedToast, toast, toastError } from "./lib/toast";
  import { nameOf } from "./lib/providerRows";
  import { follower, type Place } from "./lib/follow";
  import { asksOf, waits } from "./lib/live";
  import ToEnd from "./lib/ToEnd.svelte";

  import { echoOf, isPaused, phaseOf, tabKey, workingSet } from "./lib/sendState";
  import { covered, setOverlay } from "./lib/overlay";

  import { deskRows } from "./lib/desk";
  import { rise, sink } from "./lib/rise";
  import { appActions, onKey, shortcut, type CommandHost } from "./lib/commands";
  import { announce, answerProposal, bindSessionHost, clearFinishedSessions, compact, dropQueued, fillDraft, keepDraft, moveQueued, noteBranch, noteThreads, permissionMode, persistDrafts, pinSession, relocated, remove, resumeQueue, retryLast, rewindTo, send, sendHeldNow, sendReply, session, settle, showDraft, showSession, sideTask, startDraft, stop, threadList, unhold } from "./lib/sessionController";

  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const motion = reduced ? { duration: 0 } : { duration: DUR, easing: easeOut };

  // The last wallpaper, shown at once on a reload; the backend's answer replaces it.
  let bg = readStore("parzi.bg.last") ?? "";
  $: writeStore("parzi.bg.last", bg);
  // Surfaces are glass over a picture and matte without one (theme.css).
  // A web page's tab shows no picture, so there they are matte too.
  $: document.documentElement.toggleAttribute("data-wallpaper", !!bg && tab.kind !== "page");

  $: sessionMarks.set(
    Object.fromEntries<SessionMark>([
      ...Object.entries(unseen),
      ...[...working].map((id) => [id, "running"] as const),
      ...[...approvals, ...questions, ...requests, ...askingTerminals].map((x) => [x.session, "waiting"] as const),
    ]),
  );
  let branch = "";

  let model = "";
  const warmed = new Set<string>();
  let policy = "";
  $: working = workingSet(sends);
  $: sending = phaseOf(sends, tab.sessionId ?? tabKey(tab.id)) === "sending";
  $: heldRows = heldRowsOf(tab.kind === "session" && shown ? sends.queue[shown] ?? [] : []);
  $: queueIsPaused = !!shown && isPaused(sends, shown);
  // The message just sent shows until the store has it.
  $: echoText = echoOf(sends, shown ?? (tab.kind === "session" && !tab.sessionId ? tabKey(tab.id) : ""))?.text ?? null;
  $: events = echoText === null ? stored : [...stored, { kind: "user", text: echoText } as ChatEvent];
  let comp: TabComposerState = $tabs.find((t) => t.id === $activeId)?.composer ?? $tabs[0].composer;
  let compFor = "";
  let liveModel = "";
  $: if (comp.model !== liveModel) liveModel = comp.model;

  function syncComposer(t: Tab) {
    t.composer = ensureComposer(t.composer);
    if (compFor === t.id && comp === t.composer) return;
    compFor = t.id;
    fillDraft(t);
    comp = t.composer;
  }

  $: keepDraft(
    $tabs.find((t) => t.id === compFor && t.composer === comp),
    { input: comp.input, attachments: comp.attachments, quotes: comp.quotes ?? [] },
  );

  $: familyActive = familyActiveOf(threads, shown, working);

  let innerWidth = 1280;
  let settingsSection = "general";
  let scrollEl: HTMLElement | null = null;
  let readerRef: FileReader | null = null;
  let findBar: FindBar | null = null;
  let findOpen = false;
  let dockHeight = 90;
  let omnibar: Omnibar;
  let page: PageView;
  let immersive = false;
  // The session lifecycle lives in lib/sessionController; the window shows
  // its state and lends it the composer, scrolling and what is in view.
  $: ({ shown, meta, stored, live, approvals, questions, requests, unseen, context, compacting, closing, sends } = $session);
  $: threads = $threadList;
  $: permission = $permissionMode;
  bindSessionHost({
    composerChanged: () => (comp = comp),
    focusComposer: () => omnibar?.focus(),
    openModels: () => omnibar?.openModels(),
    scrollToBottom: (smooth) => scrollToBottom(smooth),
    keepPlace,
    restorePlace,
    contextFile: () => contextFile,
    infoShown: () => infoShown,
    folder: () => folder,
    remoteOn: () => remoteOn,
    preferRemote: () => preferRemote,
  });
  let preferRemote = false;
  try {
    preferRemote = localStorage.getItem("parzi.remote.prefer") !== "0";
  } catch {}

  async function setRemote(on: boolean) {
    comp.remote = on;
    comp = comp;
    preferRemote = on;
    writeStore("parzi.remote.prefer", on ? "1" : "0");
    if (!on) return;
    try {
      remoteInfo.set(await remote.connect());
      await refreshRemoteBoard();
    } catch (e) {
      toast(`Can't reach the remote, so this stays on this PC: ${e}`, true);
      comp.remote = false;
      comp = comp;
      preferRemote = false;
      writeStore("parzi.remote.prefer", "0");
    }
  }
  let project: { slug: string; title: string; tokens: number } | null = null;
  let deskRev = 0;

  $: tab = $tabs.find((t) => t.id === $activeId) ?? $tabs[0];
  $: syncComposer(tab);
  $: model = comp.model;
  $: streaming = !!shown && (working.has(shown) || closing === shown);
  $: hasSession = tab.kind === "session" && (!!shown || sending || events.length > 0);
  $: remoteOn = tab.kind === "session" && tab.sessionId ? isRemote(tab.sessionId) : !!$remoteInfo && (comp.remote ?? preferRemote);
  $: folder = remoteOn ? "" : tab.kind === "session" && tab.sessionId ? (meta?.cwd ?? "") : (tab.cwd ?? "");
  // What the session on screen waits on the person for.
  $: openAsks = asksOf(shown, { approvals, questions, requests, terminals: $terminalList, meta });
  // Terminals an agent opened that wait for the person.
  $: askingTerminals = waitingFor($terminalList).flatMap((t) => (t.session ? [{ ...t, session: t.session }] : []));
  $: asks = [
    ...questions,
    ...requests.map((r) => ({ key: r.key, session: r.session, question: r.request, options: [] })),
    ...askingTerminals.map((t) => ({ key: t.id, session: t.session, question: wants(t), options: [] })),
  ];
  $: parent = meta?.parent_id ? (threads.find((t) => t.id === meta?.parent_id) ?? null) : null;
  let lastFolder = "@@none@@";
  $: if (folder !== lastFolder) {
    lastFolder = folder;
    void loadBranch(folder);
    void loadProject(folder);
  }
  // The tab list saves itself (lib/tabStore); the desk hears of each change.
  $: deskKey = tabsKey($tabs, $activeId);
  $: deskKey, syncDesk($tabs, $activeId);
  $: pageVisible = tab.kind === "page";
  $: toastsUp = pageVisible && !immersive;
  const LAST_PAGE = "parzi.lastPage";
  let lastPageVisible: boolean | null = null;
  $: if (pageVisible !== lastPageVisible) {
    lastPageVisible = pageVisible;
    if (!pageVisible) api.browserHide().catch(() => {});
    if (!pageVisible && immersive) void setImmersive(false);
  }

  function syncDesk(list: Tab[], active: string) {
    deskSync(deskRows(list), deskRev, active).catch(() => {});
  }

  async function loadProject(dir: string) {
    const ctx = dir ? await brain.context(dir).catch(() => null) : null;
    if (dir !== folder) return;
    project = ctx?.project ? { slug: ctx.project.slug, title: ctx.project.title, tokens: ctx.tokens } : null;
  }

  // Settings, Sessions and the setup cover the session tab; pages and files are tabs.
  let cover: CoverKind | null = null;
  let coverFor = "";
  $: coverOn = cover !== null && tab.kind === "session" && $activeId === coverFor;
  // Home with its side pane open is a card like a session: the picture dims behind it.
  $: showWallpaper = tab.kind === "session" && !hasSession && !coverOn && (!paneShown || paneDrawer);
  $: overArt = showWallpaper && !!bg;
  $: onHome = showWallpaper;

  /* Eases glass and colours alongside the picture's fade when Home comes or goes (.art-shift). */
  let artShift = false;
  let wasHome = "false:false";
  let artShiftTimer: ReturnType<typeof setTimeout> | undefined;
  $: shiftArt(`${onHome}:${overArt}`);
  function shiftArt(on: string) {
    if (on === wasHome) return;
    wasHome = on;
    if (reduced) return;
    artShift = true;
    clearTimeout(artShiftTimer);
    // Counted from the first frame that shows the change: opening a session
    // can hold the page a moment, and the ease must not be cut short.
    requestAnimationFrame(() => {
      clearTimeout(artShiftTimer);
      artShiftTimer = setTimeout(() => (artShift = false), 620);
    });
  }

  function clearCover() {
    cover = null;
    coverFor = "";
  }

  function sessionHost(): string {
    if (tab.kind === "session") return tab.id;
    const home = $tabs.find((t) => t.kind === "session" && !t.sessionId);
    if (home) return home.id;
    const any = $tabs.find((t) => t.kind === "session");
    if (any) return any.id;
    const draft = sessionTab();
    draft.composer = ensureComposer(draft.composer);
    $tabs = [...$tabs, draft];
    return draft.id;
  }

  function showCover(kind: CoverKind) {
    const id = sessionHost();
    cover = kind;
    coverFor = id;
    if ($activeId !== id) selectTab(id);
  }

  $: sessionProject = (hasSession ? meta?.project : "") || project?.slug || "";
  $: projectTitle = project && project.slug.toLowerCase() === sessionProject.toLowerCase() ? project.title : "";
  $: sideId = shown ?? "";

  // One right-hand pane per tab, kept by lib/paneStore: browser pages, project files, opened
  // files and the plan, and how the pane shows (closed, docked or maximized).
  bindComposerFocus(() => omnibar?.focus());
  bindTabHooks({
    selected(next) {
      keepPlace();
      if (cover && next.id !== coverFor) clearCover();
      if (next.kind === "session") {
        if (next.sessionId) void showSession(next.sessionId);
        else showDraft();
      }
      if (next.kind === "page") writeStore(LAST_PAGE, next.id);
    },
    // Sessions of another machine ("r:", "m:" ids) are not in this list, so they are taken as still there.
    sessionExists: (id) => /^[a-z]:/.test(id) || threads.some((t) => t.id === id),
    openSession: (id) => openSession(id),
    openPage: (url) => openPage(url),
    hasInfo: (t) => (t.id === $activeId ? paneHasInfo : t.kind === "session" && !!t.sessionId),
  });
  // Read here, not back from the store: a store set in a $: block reaches
  // the blocks before it in the same update too late.
  $: isNarrow = innerWidth < 900;
  $: narrow.set(isNarrow);
  $: stripTabs = $tabs.filter((t) => !t.pane);
  // An open file reads like a session with the composer away: the same card, the same pane.
  $: fileTab = tab.kind === "artifact" && !!tab.file;
  $: fileFolder = fileTab ? (threads.find((t) => t.id === tab.group)?.cwd ?? tab.cwd ?? (tab.filePath ?? "").replace(/[\/][^\/]*$/, "")) : "";
  $: filesStage = tab.kind === "files";
  $: termStage = tab.kind === "terminal";
  $: tabTermInfo = termStage ? ($terminalsById[tab.terminalId ?? ""] ?? null) : null;
  // Sessions, Home, files and terminals have a pane of tabs; a page's tab has none.
  $: paneHere = tab.kind === "session" || fileTab || filesStage || termStage;
  $: pageStage = tab.kind === "page";
  $: sessionHasInfo = tab.kind === "session" && (hasSession || coverOn);
  // Home has the info too (where a new session would run), but its pane
  // stays folded until opened, and opens on that info.
  $: homeInfo = tab.kind === "session" && !sessionHasInfo && !tab.filePath;
  $: paneHasInfo = sessionHasInfo || homeInfo;
  $: paneKey = paneHere ? tab.id : "";
  $: paneContext.set({ key: paneKey, here: paneHere, hasInfo: paneHasInfo, quiet: homeInfo });
  // A session shown takes the info default as its own choice; Home
  // turning into a session drops a fold made on Home.
  let infoMet = "";
  $: meetInfo(tab.id, tab.kind === "session" && hasSession);
  function meetInfo(key: string, has: boolean) {
    const tag = has ? key : `bare:${key}`;
    if (tag === infoMet) return;
    const became = has && infoMet === `bare:${key}`;
    infoMet = tag;
    if (has) paneMeetsInfo(key, became);
  }
  $: pane = $panes[paneKey] ?? EMPTY_PANE;
  $: mode = paneKey ? paneMode(pane, paneHasInfo, $infoDefault && !homeInfo) : "closed";
  $: panePages = $tabs.filter((t) => t.pane && t.group === paneKey);
  $: paneActive = pane.active === INFO_TAB ? null : (pane.items.find((i) => i.id === pane.active) ?? null);
  $: paneShowingInfo = paneHasInfo && pane.active === INFO_TAB;
  $: paneShown = mode !== "closed";
  // Too narrow to sit beside the stage, a docked pane floats over it as a
  // drawer.
  $: paneDrawer = isNarrow && mode === "docked";
  $: paneMax = mode === "maximized";
  $: infoShown = paneShown && paneShowingInfo;
  // Home with the pane folded: no card, only the composer on the picture.
  $: bareStage = tab.kind === "session" && !sessionHasInfo && (!paneShown || paneDrawer);
  // Leaving a card for bare Home, the card slides back down.
  let stageCard: HTMLElement | null = null;
  let stageWas = { bare: bareStage, page: pageStage };
  $: stageMoves(bareStage, pageStage);
  function stageMoves(bare: boolean, page: boolean) {
    const was = stageWas;
    stageWas = { bare, page };
    if (bare && !was.bare && !was.page && stageCard) sink(stageCard);
  }
  $: activePaneWidth = paneShowingInfo ? $infoWidth : $paneWidth;
  // The pane's left edge, from the window's right: its width, the card's border and margin.
  $: paneSpan = (paneDrawer ? Math.min(activePaneWidth, innerWidth - DRAWER_ROOM) : activePaneWidth) + 1 + 8;
  $: shift = Math.round((paneShown && !paneDrawer ? activePaneWidth : 0) / 2);
  // Slides the thread along with the composer when the pane toggles. A tab switch or a resize
  // moves at once.
  let workareaEl: HTMLElement | null = null;
  let glideFrom = { open: paneShown, shift, key: paneKey, id: shown };
  $: glideThread(paneShown, shift, paneKey, shown);
  function glideThread(open: boolean, to: number, key: string, id: string | null) {
    const was = glideFrom;
    glideFrom = { open, shift: to, key, id };
    if (open === was.open || to === was.shift || was.key !== key || was.id !== id) return;
    if (reduced || !workareaEl) return;
    workareaEl.animate([{ transform: `translateX(${to - was.shift}px)` }, { transform: "none" }], {
      duration: MOVE,
      easing: EASE_OUT,
    });
  }
  // Another width breaks the lines anew, and what is being read would slide
  // up or down with those above it: the first line in view stays put.
  let heldAt = { width: "", id: shown };
  $: holdText(`${paneShown && !paneDrawer}:${paneShowingInfo}`, shown);
  function holdText(width: string, id: string | null) {
    const was = heldAt;
    heldAt = { width, id };
    const el = scrollEl;
    if (!el || was.width === width || was.id !== id) return;
    const top = el.getBoundingClientRect().top;
    const line = [...el.querySelectorAll<HTMLElement>(".msg > *")].find((n) => n.getBoundingClientRect().top >= top);
    if (!line) return;
    const y = line.getBoundingClientRect().top;
    el.style.overflowAnchor = "none";
    void tick().then(() => {
      if (line.isConnected) el.scrollTop += line.getBoundingClientRect().top - y;
      requestAnimationFrame(() => (el.style.overflowAnchor = ""));
    });
  }
  $: savePanes(Object.fromEntries(Object.entries($panes).filter(([k, v]) => keepsPane(v) && $tabs.some((t) => t.id === k))));
  $: if (paneActive?.kind === "file" && paneActive.path && !$paneDocs[paneActive.id]) void loadPaneDoc(paneActive);
  // The file in front of this tab's side pane goes with each message, as a
  // chip in the composer; its x leaves it out until another file comes up.
  let contextOff = "";
  $: viewedFile = paneShown && paneActive?.kind === "file" && paneActive.path && !paneActive.note ? paneActive.path : "";
  $: contextFile = viewedFile && viewedFile !== contextOff && !comp.attachments.includes(viewedFile) ? viewedFile : "";
  // The pane's page leaves the screen with its PageView; the native view must go too.
  $: notePaneView(paneShown && paneActive?.kind === "browser", pageVisible);

  // Terminals that agents and setups open go to the pane of the session (or, for a setup, the
  // tab in front) by themselves; those that are gone leave it.
  $: $terminalList, $terminalsKnown, $panes, $tabs, paneKey, queueMicrotask(tendTerminals);
  function tendTerminals() {
    if (!$terminalsKnown) return;
    const hasInfo = (key: string) => {
      const t = $tabs.find((x) => x.id === key);
      return key === paneKey ? paneHasInfo : t?.kind === "session" && !!t.sessionId;
    };
    paneForgetTerminals(new Set($terminalList.map(paneIdOf)), hasInfo);
    const placed = new Set(Object.values($panes).flatMap((p) => p.items.map((i) => i.id)));
    for (const t of homeless($terminalList, placed)) {
      // Its session's own tab, or the one whose pane has it as a side chat.
      const home = t.session
        ? ($tabs.find((x) => x.kind === "session" && !x.pane && x.sessionId === t.session)?.id ??
          Object.keys($panes).find((k) => $panes[k].items.some((i) => i.session === t.session)))
        : paneHere ? paneKey : "";
      if (home) paneTerminal(t, home);
    }
    // A shell the person left with `exit` takes its tab along; one that
    // could not start stays, to show why.
    for (const t of $terminalList) {
      if (t.kind !== "shell" || t.running || (t.exit !== 0 && Date.now() - t.started < 3000)) continue;
      const key = Object.keys($panes).find((k) => $panes[k].items.some((i) => i.id === paneIdOf(t)));
      if (key) paneClose(paneIdOf(t), key, hasInfo(key));
    }
  }
  // Says so when one starts to wait and the person is elsewhere, once for
  // the questions that follow each other in it.
  const toldOf = new Map<string, number>();
  let asking = new Set<string>();
  $: noteAsking(askingTerminals);
  function noteAsking(list: typeof askingTerminals) {
    const now = new Set(list.map((t) => t.id));
    for (const id of asking) {
      if (now.has(id)) continue;
      keyedToast(`terminal:${id}`, null);
      forget(`terminal:${id}`);
    }
    for (const t of list) {
      if (asking.has(t.id) || Date.now() - (toldOf.get(t.id) ?? 0) < 20_000) continue;
      toldOf.set(t.id, Date.now());
      void announce(t.session, `needs you in the terminal: ${wants(t)}`, {
        key: `terminal:${t.id}`,
        news: "needs",
        away: terminalNotice(wants(t)),
        opened: () => void tick().then(() => showTerminal(t.id)),
      });
    }
    asking = now;
  }
  // The sessions that wait for the person, the longest first; then what
  // ended unseen.
  $: needy = [...new Set([...approvals, ...questions, ...requests, ...askingTerminals].map((x) => x.session))];
  $: showWaiting(needy.length);
  function nextWaiting(): boolean {
    const id = nextOf([...needy, ...Object.keys(unseen)], shown);
    if (!id || (id === shown && tab.kind === "session" && !coverOn)) {
      toast(id ? "Only this session is waiting for you." : "No agent is waiting for you.");
      return false;
    }
    openSession(id);
    return true;
  }
  function pickTab(id: string) {
    pickPane(id);
    focusOn.set(pane.items.find((i) => i.id === id)?.terminal ?? "");
  }

  // Cross-strip moves (Main <-> Side) and the fast swap: state moves by reference, never by
  // closing a tab the destructive way, so webviews, sessions and drafts survive.
  $: canSwapWorkspace =
    paneShown && !paneShowingInfo && !!paneActive &&
    ((paneActive.kind === "session" && !!paneActive.session) ||
      (paneActive.kind === "chat" && !!paneActive.session) ||
      paneActive.kind === "browser" || paneActive.kind === "files" ||
      (paneActive.kind === "terminal" && !!paneActive.terminal) ||
      (paneActive.kind === "file" && !!paneActive.path));

  function canHostPane(t: Tab | undefined): boolean {
    return !!t && (t.kind === "session" || t.kind === "files" || t.kind === "terminal" || (t.kind === "artifact" && !!t.file));
  }

  /** Removes a tab from the main strip (and its own unused pane record) without closing anything it held. */
  function dropMainRecord(id: string) {
    tabs.update((list) => list.filter((t) => t.id !== id));
    panes.update((all) => {
      if (!(id in all)) return all;
      const { [id]: _, ...rest } = all;
      return rest;
    });
  }

  function dockMainToSide(tabId: string) {
    const t = stripTabs.find((x) => x.id === tabId);
    if (!t) return;
    if (stripTabs.length <= 1) {
      toast("Keep at least one tab in the main bar.");
      return;
    }
    let hostId = "";
    if (t.id !== $activeId) {
      hostId = canHostPane(tab) ? tab.id : (stripTabs.find((x) => x.id !== t.id && canHostPane(x))?.id ?? "");
      if (hostId && hostId !== tab.id) selectTab(hostId);
    } else {
      const idx = stripTabs.findIndex((x) => x.id === t.id);
      const nb = stripTabs.slice(idx + 1).find(canHostPane) ?? stripTabs.slice(0, idx).reverse().find(canHostPane) ?? stripTabs[idx + 1] ?? stripTabs[idx - 1];
      hostId = nb?.id ?? "";
      if (hostId) selectTab(hostId);
    }
    if (!hostId || hostId === t.id) return;

    if (t.kind === "session" && t.sessionId) {
      paneSession(t.sessionId, t.title, hostId);
      dropMainRecord(t.id);
    } else if ((t.kind === "session" || t.kind === "artifact") && (t.filePath || t.doc)) {
      const path = t.filePath ?? t.doc!.id;
      const doc = $paneDocs[`file:${path}`] ?? t.doc;
      if (!doc) {
        toast("Couldn't read that file into the side pane.", true);
        return;
      }
      paneFile(hostId, doc, path, !ABS_PATH.test(path));
      openPane(hostId);
      dropMainRecord(t.id);
    } else if (t.kind === "page") {
      patchTab(t.id, { pane: true, group: hostId });
      panePage(hostId, t.url ?? "", t.id, t.owner ?? null);
      openPane(hostId);
    } else if (t.kind === "files") {
      panePut(hostId, { id: `files-${t.id}`, kind: "files" });
      dropMainRecord(t.id);
    } else if (t.kind === "terminal" && t.terminalId) {
      panePut(hostId, { id: `term-${t.terminalId}`, kind: "terminal", terminal: t.terminalId, title: t.title });
      dropMainRecord(t.id);
    } else {
      toast("Only a session, file, or page tab can move to the side pane.");
      return;
    }
  }

  function moveSideToMain(itemId: string) {
    const item = pane.items.find((i) => i.id === itemId);
    const key = paneKey;
    if (!item || !key) return;
    if ((item.kind === "session" || item.kind === "chat") && item.session) {
      paneDetach(item.id, key);
      openSession(item.session);
    } else if (item.kind === "browser") {
      paneDetach(item.id, key);
      patchTab(item.id, { pane: false, group: null });
      selectTab(item.id);
    } else if (item.kind === "file" && item.path) {
      const doc = $paneDocs[item.id];
      paneDetach(item.id, key);
      if (doc) addTab(artifactTab(doc, null, true));
      else void openFile(item.path, { standalone: true });
    } else if (item.kind === "files") {
      const have = stripTabs.find((x) => x.kind === "files");
      paneDetach(item.id, key);
      if (have) selectTab(have.id);
      else addTab(filesTab(folder || undefined));
    } else if (item.kind === "terminal" && item.terminal) {
      const tid = item.terminal;
      const have = stripTabs.find((x) => x.kind === "terminal" && x.terminalId === tid);
      paneDetach(item.id, key);
      if (have) selectTab(have.id);
      else addTab(terminalTab(tid, item.title || "Terminal", folder || undefined));
      focusOn.set(tid);
    }
  }

  function returnToHome(tabId: string) {
    const cur = $tabs.find((x) => x.id === tabId);
    if (!cur) return;
    if (cur.kind === "terminal" && cur.terminalId) {
      const tid = cur.terminalId;
      const inPane = Object.values($panes).some((p) => p.items.some((i) => i.terminal === tid));
      if (!inPane) void terminal.stop(tid).catch(() => {});
    } else if (cur.kind === "page") {
      void api.browserClose(cur.id).catch(() => {});
    }
    const home = sessionTab();
    home.composer = ensureComposer(home.composer);
    const next: Tab = { ...home, id: cur.id, cwd: cur.cwd };
    tabs.set($tabs.map((x) => (x.id === cur.id ? next : x)));
    selectTab(next.id);
    void tick().then(() => omnibar?.focus());
  }

  function replaceHomeOrAdd(t: Tab) {
    t.composer = ensureComposer(t.composer);
    const bareHome = tab.kind === "session" && !tab.sessionId && !hasSession && !coverOn;
    if (bareHome) {
      const next: Tab = { ...t, id: tab.id, group: undefined, owner: undefined };
      tabs.set($tabs.map((x) => (x.id === tab.id ? next : x)));
      selectTab(next.id);
    } else {
      $tabs = placeTab($tabs, t, $activeId, null);
      selectTab(t.id);
    }
  }

  function openMainPage(url: string) {
    if (!url) return;
    comp.input = "";
    comp = comp;
    const t = pageTab(url);
    t.composer = ensureComposer(t.composer);
    $tabs = placeTab($tabs, t, $activeId, null);
    selectTab(t.id);
  }

  async function onHomeLaunch(kind: string) {
    const cwd = folder || tab.cwd || recentFolder() || "";
    if (kind === "browser") replaceHomeOrAdd(pageTab(""));
    else if (kind === "files") replaceHomeOrAdd(filesTab(cwd || undefined));
    else if (kind === "terminal") {
      try {
        const info = terminalOpened(await terminal.open(cwd));
        replaceHomeOrAdd(terminalTab(info.id, info.title || "Terminal", cwd || undefined));
        focusOn.set(info.id);
      } catch (e) {
        toastError(e);
      }
    }
  }

  function closeOtherMainTabs(id: string) {
    const others = stripTabs.filter((t) => t.id !== id).map((t) => t.id);
    selectTab(id);
    for (const other of others) closeTab(other);
    selectTab(id);
  }

  async function closeOtherSideItems(id: string) {
    pickTab(id);
    await tick();
    const others = pane.items.filter((i) => i.id !== id).map((i) => i.id);
    for (const other of others) paneClose(other);
    pickPane(id);
  }

  async function swapMainTab(id: string) {
    if ($activeId !== id) {
      selectTab(id);
      await tick();
    }
    swapMainAndSide();
  }

  async function swapSideItem(id: string) {
    if (pane.active !== id) {
      pickTab(id);
      await tick();
    }
    swapMainAndSide();
  }

  function swapMainAndSide() {
    const M = tab;
    const S = paneActive;
    const hostKey = paneKey;
    const mainPath = M.filePath ?? M.doc?.id ?? "";
    const mainDoc = mainPath ? ($paneDocs[`file:${mainPath}`] ?? M.doc) : undefined;
    const mainKindOk =
      (M.kind === "session" && (!!M.sessionId || !!mainDoc)) || M.kind === "page" || (M.kind === "artifact" && !!M.doc) ||
      M.kind === "files" || (M.kind === "terminal" && !!M.terminalId);
    if (!paneShown || paneShowingInfo || !canSwapWorkspace || !S || !hostKey || !mainKindOk) {
      toast("Open a session, file, or page in the side pane to swap");
      return;
    }
    const oldItems = pane.items.filter((i) => i.id !== S.id);

    // Old main tab becomes a pane item.
    let mItem: PaneItem;
    if (M.kind === "session" && M.sessionId) {
      mItem = sessionPaneItem(M.sessionId, M.title);
    } else if (M.kind === "page") {
      mItem = { id: M.id, kind: "browser" };
    } else if (M.kind === "files") {
      mItem = { id: "files-side", kind: "files" };
    } else if (M.kind === "terminal" && M.terminalId) {
      mItem = { id: `term-${M.terminalId}`, kind: "terminal", terminal: M.terminalId, title: M.title };
    } else if (mainDoc && mainPath) {
      paneDoc(`file:${mainPath}`, mainDoc);
      mItem = { id: `file:${mainPath}`, kind: "file", path: mainPath, note: !ABS_PATH.test(mainPath) };
    } else {
      toast("Open a session, file, or page in the side pane to swap");
      return;
    }
    const cleanOld = oldItems.filter((i) => i.id !== mItem.id);
    const at = Math.min(pane.items.findIndex((i) => i.id === S.id), cleanOld.length);
    const nextItems = [...cleanOld.slice(0, Math.max(0, at)), mItem, ...cleanOld.slice(Math.max(0, at))];
    const nextPane = { ...pane, items: nextItems, active: mItem.id };

    // Side item becomes the active Main tab.
    let incoming: Tab;
    if ((S.kind === "session" || S.kind === "chat") && S.session) {
      const sid = S.session;
      incoming = sessionTab(sid, threads.find((x) => x.id === sid)?.title || S.title || "Session");
    } else if (S.kind === "browser") {
      const pt = $tabs.find((x) => x.id === S.id);
      if (!pt) return;
      incoming = { ...pt, pane: false, group: null };
    } else if (S.kind === "file" && S.path && $paneDocs[S.id]) {
      incoming = artifactTab($paneDocs[S.id], null, true);
    } else if (S.kind === "files") {
      incoming = filesTab(folder || undefined);
    } else if (S.kind === "terminal" && S.terminal) {
      incoming = terminalTab(S.terminal, S.title || "Terminal", folder || undefined);
    } else {
      toast("Open a session, file, or page in the side pane to swap");
      return;
    }
    const newMainId = incoming.id;

    tabs.update((list) => {
      const mi = Math.max(0, list.findIndex((t) => t.id === M.id));
      const rest = list
        .filter((t) => t.id !== M.id && t.id !== S.id)
        .map((t) => (t.pane && t.group === hostKey ? { ...t, group: newMainId } : t));
      const extra: Tab[] = M.kind === "page" ? [{ ...M, pane: true, group: newMainId }] : [];
      const next = [...rest.slice(0, mi), incoming, ...extra, ...rest.slice(mi)];
      return next;
    });
    panes.update((all) => {
      const { [hostKey]: _, ...rest } = all;
      return { ...rest, [newMainId]: nextPane };
    });
    selectTab(newMainId);
  }

  // The subagents the shown session started, for the pane's Subagents card.
  $: subagents = subagentsOf(live.events.length ? [...events, ...live.events] : events, streaming);
  // Session info, as the pane shows it on a session or a page.
  $: infoProps = {
    session: sideId,
    project: sessionProject,
    projectTitle,
    folder,
    branch,
    remoteHost: remoteOn ? ($remoteInfo?.host ?? "") : "",
    remoteAvailable: $remoteInfo?.host ?? "",
    contextUsed: context.used,
    contextLimit: context.limit,
    compacting: !!compacting && compacting === sideId,
    streaming,
    threads,
    running: working,
    approvals,
    questions: asks,
    subagents,
  };
  function branchChanged(name: string) {
    branch = name;
    noteBranch(name);
  }

  // Pages, sessions, files and notes open through lib/openers, which reads
  // what this window shows through these.
  const { openPage, openFromPage, openSession, openFile, openNote, openArtifact, loadPaneDoc, drainPendingFiles, hydrateRestoredFiles, updateDocContent, showFileFor } =
    createOpeners({
      tab: () => tab,
      group: () => group,
      paneKey: () => paneKey,
      paneHere: () => paneHere,
      sessionHasInfo: () => sessionHasInfo,
      folder: () => folder,
      recentFolder: () => recentFolder(),
      threads: () => threads,
      hasEvents: () => events.length > 0,
      coverOn: () => coverOn,
      clearCover: () => clearCover(),
    });

  /** A picture of the pane's page, attached to the message being written. */
  async function attachShot(id: string) {
    try {
      const shot = await api.browserSnapshot(id);
      const b64 = shot.split(",", 2)[1] ?? "";
      if (!b64) throw new Error("no picture");
      const host = hostOf($tabs.find((t) => t.id === id)?.url ?? "") || "page";
      const path = await api.stageImage(`${host}.jpg`, b64);
      comp.attachments = [...comp.attachments, path];
      comp = comp;
      omnibar?.focus();
    } catch (e) {
      toast(`Couldn't take a screenshot: ${e}`, true);
    }
  }

  async function loadBranch(dir: string) {
    const name = dir ? await api.gitBranch(dir).catch(() => "") : "";
    if (dir === folder) branch = name;
  }

  let moreBelow = false;
  const follow = follower((below) => (moreBelow = below));

  const KEEP = 3;
  let keptIds: string[] = [];
  let kept: Record<string, ComponentProps<Thread>> = {};
  let scrollEls: Record<string, HTMLElement | null> = {};
  let threadRefs: Record<string, KeptThread | null> = {};
  $: threadUp = hasSession && !coverOn && !fileTab;
  $: threadProps = {
    sessions: threads,
    events,
    liveEvents: live.events,
    draft: meta?.status === "draft" ? { title: meta.title, brief: meta.brief ?? "" } : null,
    draftStarting: sending,
    ...openAsks,
    askerTitle: threads.find((t) => t.id === shown)?.title ?? "",
    agentName: nameOf(threads.find((t) => t.id === shown)?.model.split("/")[0] ?? ""),
    streaming,
    session: shown ?? "",
    folder,
    provider: threads.find((t) => t.id === shown)?.model.split("/")[0] ?? "",
  } satisfies ComponentProps<Thread>;
  // A session still loading (nothing yet) keeps what it last showed.
  $: if (shown && hasSession && (meta || events.length || !kept[shown])) keep(shown, threadProps);
  function keep(id: string, props: ComponentProps<Thread>) {
    // Only the shown one gets a new object; the rest keep theirs (KeptThread
    // compares by identity), so a streaming reply doesn't touch them.
    const ids = keepThread(keptIds, kept, id, props, KEEP);
    if (ids !== keptIds) keptIds = ids;
    kept = kept;
  }
  // A hidden thread is let go after a while: it holds thousands of elements,
  // and going back to it later builds it again where it was read to.
  const LET_GO = 10 * 60_000;
  const leftAt = new Map<string, number>();
  let inFront: string | null = null;
  $: if (shown !== inFront) {
    if (inFront) leftAt.set(inFront, Date.now());
    inFront = shown;
  }
  function letGo() {
    const gone = restedThreads(keptIds, leftAt, shown, Date.now() - LET_GO);
    if (gone.length) keptIds = keptIds.filter((id) => !gone.includes(id));
    for (const id of gone) delete kept[id];
    for (const id of [...leftAt.keys()]) if (!keptIds.includes(id)) leftAt.delete(id);
  }
  $: scrollEl = shown ? (scrollEls[shown] ?? null) : null;
  $: threadRef = shown ? (threadRefs[shown] ?? null) : null;
  // Gone sessions leave no thread behind.
  $: if (keptIds.some((k) => !threads.some((t) => t.id === k)) && threads.length) {
    keptIds = keptIds.filter((k) => k === shown || threads.some((t) => t.id === k));
  }
  $: if (scrollEl) follow.focus(scrollEl);

  async function scrollToBottom(smooth = false) {
    await tick();
    follow.toBottom(smooth);
  }

  // Where each chat was read to, so going elsewhere and coming back lands
  // there again, also when the reply has gone on meanwhile.
  const places = new Map<string, Place>();
  function keepPlace() {
    if (!shown || !scrollEl || !threadRef) return;
    const place = threadRef.placeOf(scrollEl);
    if (place) places.set(shown, place);
    else places.delete(shown);
  }
  async function restorePlace() {
    await tick();
    const place = shown ? places.get(shown) : undefined;
    if (!place || !scrollEl || !threadRef) return follow.toBottom();
    follow.release();
    await threadRef.restore(scrollEl, place);
  }

  $: warm(model.split("/")[0]);
  $: warm(meta?.model.split("/")[0] ?? "");

  function warm(provider: string) {
    if (!provider || provider === "auto" || warmed.has(provider)) return;
    warmed.add(provider);
    void api.warmAgent(provider).catch(() => {});
  }

  // A slow agent that is not running starts with the first words of a message, not once it is sent.
  $: startAhead(!!comp.input.trim(), shown);
  function startAhead(typing: boolean, session: string | null) {
    const provider = model.split("/")[0];
    if (!typing || remoteOn || streaming || !provider || provider === "auto") return;
    void api.warmAgent(provider, session).catch(() => {});
  }

  async function setImmersive(on: boolean) {
    if (immersive === on) return;
    immersive = on;
    document.documentElement.classList.toggle("parzi-maximized", on);
    await api.windowFullscreen(on).catch(() => {});
  }

  /** The folder of the session last worked on, leaving out throwaway scratch folders. */
  function recentFolder(): string | undefined {
    return remoteOn ? undefined : recentFolderOf(threads);
  }

  function newSession() {
    const draft: Tab = { ...sessionTab(), cwd: folder || recentFolder() };
    draft.composer = ensureComposer(draft.composer);
    $tabs = placeTab($tabs, draft, $activeId);
    selectTab(draft.id);
    void tick().then(() => omnibar?.focus());
  }

  /** The session the current tab belongs to: its own, or the one it is stacked under. */
  $: group = tab.kind === "session" ? (tab.sessionId ?? null) : (tab.owner ?? tab.group ?? null);

  function openSettings(section = "general") {
    settingsSection = settingsSectionFor(section);
    showCover("settings");
  }

  // The top-left buttons act as Back when their own page is already open.
  function toggleSettings() {
    if (coverOn && cover === "settings") clearCover();
    else openSettings();
  }

  function toggleManager() {
    if (coverOn && cover === "sessions") clearCover();
    else showCover("sessions");
  }

  async function reportProblem() {
    const version = await api.appVersion().catch(() => "");
    await api.openConfirmedUrl(problemReportUrl(version, navigator.userAgent)).catch(toastError);
  }

  // "Change model" on a failed turn (a usage limit, say): the model picked
  // next resends the last message on the same thread, so nothing is retyped.
  let retryPick: { tab: string; from: string } | null = null;
  function pickAndRetry() {
    retryPick = { tab: $activeId, from: comp.model };
    omnibar?.openModels();
  }
  $: if (retryPick && (retryPick.tab !== $activeId || streaming)) retryPick = null;
  $: if (retryPick && comp.model && comp.model !== retryPick.from) {
    retryPick = null;
    retryLast();
  }

  function onCommand(name: string) {
    if (name === "new") newSession();
    else if (name === "compact") void compact();
    else if (name === "stop") void stop();
    else if (name === "settings") openSettings();
  }

  $: canFind = (tab.kind === "artifact" && !!tab.file && !!tab.doc) || (tab.kind === "session" && hasSession && !coverOn);
  $: if (!canFind && findOpen) findOpen = false;
  $: findTarget = !findOpen
    ? null
    : tab.kind === "artifact" && tab.file && tab.doc
      ? (readerRef?.scrollContainer() ?? null)
      : tab.kind === "session" && hasSession && !coverOn
        ? scrollEl
        : null;
  $: findRev =
    tab.kind === "artifact"
      ? `${tab.id}:${tab.doc?.version ?? 0}:${tab.doc?.content.length ?? 0}`
      : `${shown ?? ""}:${events.length}:${live.events.length}`;

  // Shortcuts and the named actions (lib/commands), on this window.
  const commands: CommandHost = {
    tab: () => tab,
    paneKey: () => paneKey,
    paneHere: () => paneHere,
    paneMax: () => paneMax,
    paneDrawer: () => paneDrawer,
    canFind: () => canFind,
    findOpen: () => findOpen,
    openFind: () => {
      findOpen = true;
      void tick().then(() => findBar?.focus());
    },
    closeFind: () => (findOpen = false),
    immersive: () => immersive,
    setImmersive: (on) => setImmersive(on),
    focusAddress: () => void page?.focusAddress(),
    coverOn: () => coverOn,
    clearCover: () => clearCover(),
    covered: () => $covered,
    toggleManager: () => toggleManager(),
    toggleSettings: () => toggleSettings(),
    newSession: () => newSession(),
    nextWaiting,
    swapMainAndSide: () => swapMainAndSide(),
    hasSession: () => hasSession,
    infoShown: () => infoShown,
    openPage: (url) => openPage(url),
    openSession: (id) => openSession(id),
    openFile: (path) => openFile(path),
    openSettings: (section) => openSettings(section),
    showCover: (kind) => showCover(kind),
    composer: () => comp,
    composerChanged: () => (comp = comp),
  };

  /** Where the window is, in a line, for an agent looking at it. */
  function whereNow(): string {
    return whereNowOf({ tab, cover: coverOn ? cover : null, settingsSection, hasSession, infoShown });
  }

  // What the desk asks of this window (lib/deskCommands).
  const deskHost: DeskHost = {
    openPage,
    openSession,
    openSettings: (section) => openSettings(section),
    newSession: () => newSession(),
    inFront: (id) => id === shown && tab.kind === "session",
    whereNow,
    showFile: showFileFor,
  };
  // Page events from the native browser (lib/pageEvents).
  const onPage = pageEventHandler((on) => setImmersive(on));

  async function warmPages() {
    await new Promise((r) => setTimeout(r, 1500));
    const last = readStore(LAST_PAGE) ?? "";
    const t =$tabs.find((x) => x.id === last && x.kind === "page" && x.url && x.id !== $activeId);
    if (t) await api.browserPrepare(t.id, t.url ?? "", t.owner ?? null).catch(() => {});
  }

  /** The tool policy from the config: the default permission mode. */
  function applyPolicy(cfg: Awaited<ReturnType<typeof api.getConfig>>) {
    policy = cfg.lanes?.default_mode ?? "";
    $permissionMode = permissionFor(policy);
  }

  onMount(() => {
    const unMainComposer = bindMainComposer((qs) => {
      comp.quotes = qs.reduce(addQuote, comp.quotes ?? []);
      comp = comp;
      void tick().then(() => omnibar?.focus());
    });
    // The backend's, the browser's and the document's events (lib/windowEvents).
    const unListen = listenWindow({
      desk: (cmd) => {
        if (typeof cmd.rev === "number") deskRev = Math.max(deskRev, cmd.rev);
        runDeskCmd(cmd, deskHost);
      },
      page: onPage,
      openFromPage: (opener, url) => openFromPage(opener, url),
      shortcut: (name) => void shortcut(name, commands),
      pendingFiles: () => void drainPendingFiles(),
      background: (url) => (bg = url),
      openPage: (url) => openPage(url),
      openArtifact: (doc) => openArtifact(doc),
      openNote: (path, opts) => void openNote(path, opts),
      openFile: (path, opts) => void openFile(path, opts),
    });
    const unActivity = watchActivity();
    const unWaits = watchWaits();
    void watchTerminals();
    const unNotices = watchNotices((id) => openSession(id), () => (tab.kind === "session" ? shown : null));
    const unActions = defineActions(appActions(commands));
    selectTab($activeId);
    void hydrateRestoredFiles();
    void drainPendingFiles();
    if (!$onboarded) openSettings("setup");
    void warmPages();
    const unClear = provideClearSessions(clearFinishedSessions);
    const unUsage = pollUsage();
    const letGoTimer = setInterval(letGo, 60_000);
    api
      .getConfig()
      .then(applyPolicy)
      .catch((e) => toast(`Couldn't read the tool policy, so agents will ask first: ${e}`, true));
    api
      .listThreads()
      .then((list) => {
        $threadList = list;
        noteThreads(list);
      })
      .catch((e) => toast(`Couldn't load sessions: ${e}`, true));
    void loadRemoteInfo().catch(() => {});
    const unRemote = watchRemote({
      remoteOn: () => remoteOn,
      settingsChanged: () => void api.getConfig().then(applyPolicy).catch(() => {}),
    });
    // Each load stands alone: one failing must not leave the others undone.
    void api
      .getThemeCss()
      .then(applyThemeCss)
      .catch((e) => toast(`Couldn't load the theme: ${e}`, true));
    void api
      .backgroundUrl()
      .then((url) => (bg = url))
      .catch((e) => toast(`Couldn't load the wallpaper: ${e}`, true));
    void ensureBoard().catch((e) => toast(`Couldn't load the agents: ${e}`, true));
    checkForUpdatesSoon();
    return () => {
      unMainComposer();
      unActivity();
      unWaits();
      unNotices();
      unActions();
      unClear();
      unUsage();
      clearInterval(letGoTimer);
      unListen();
      unRemote();
    };
  });
</script>

<svelte:window on:keydown={(e) => onKey(e, commands)} on:pagehide={persistDrafts} on:beforeunload={persistDrafts} bind:innerWidth />

<div class="shell" class:on-home={onHome} class:over-art={overArt} class:art-shift={artShift}>
  <!-- Home shows the picture; sessions, files and covers keep it, dimmed. -->
  <DefaultArt bg={tab.kind === "page" ? "" : bg} dim={!showWallpaper} />

  {#if !immersive}
    <TopBar
      tabs={stripTabs}
      activeTabId={$activeId}
      {threads}
      {liveModel}
      canSwap={canSwapWorkspace}
      on:select={(e) => selectTab(e.detail.id)}
      on:close={(e) => closeTab(e.detail.id)}
      on:move={(e) => moveStripTab(e.detail.id, e.detail.to)}
      on:newTab={newSession}
      on:manager={toggleManager}
      on:settings={toggleSettings}
      on:dockSide={(e) => dockMainToSide(e.detail.id)}
      on:swap={(e) => void swapMainTab(e.detail.id)}
      on:closeOthers={(e) => closeOtherMainTabs(e.detail.id)}
      paneSpan={paneShown ? paneSpan : 0}
      {paneKey}
    >
      <PaneStrip
        slot="pane"
        {pane}
        pages={panePages}
        hasInfo={paneHasInfo}
        infoCount={familyActive}
        canSwap={canSwapWorkspace}
        on:pick={(e) => pickTab(e.detail.id)}
        on:close={(e) => paneClose(e.detail.id)}
        on:launcher={() => paneNewTab()}
        on:reorder={(e) => paneReorder(e.detail.id, e.detail.to)}
        on:moveToMain={(e) => moveSideToMain(e.detail.id)}
        on:swap={(e) => void swapSideItem(e.detail.id)}
        on:closeOthers={(e) => void closeOtherSideItems(e.detail.id)}
      />
    </TopBar>
  {/if}

  <div class="content">
    <main>
    <FindBar bind:this={findBar} open={findOpen} target={findTarget} rev={findRev} on:close={() => (findOpen = false)} />
    {#if tab.kind === "artifact" && tab.doc && !tab.file}
      <div class="fill col" in:fade={{ duration: DUR }}>
        <PanelHeader title={tab.title} on:close={() => closeTab($activeId)} />
        {#key `${tab.id}:${tab.doc.version}`}
          <ArtifactCard data={tab.doc} reader />
        {/key}
      </div>
    {:else}
      <!-- One stage for Home, sessions, files and pages: the card and its side
           pane stay mounted as tabs change and the pane opens or closes. -->
      {#if paneKey || pageStage}
        <div class="stagerow">
          <div class="stage-card" class:sheet={!bareStage} class:bare={bareStage} bind:this={stageCard} use:rise={{ bare: bareStage, page: pageStage }}>
            {#if pageStage}
            <div class="page-host">
              {#key tab.id}
                <PageView
                  bind:this={page}
                  {tab}
                  flush
                  {immersive}
                  canBackHome
                  on:backHome={() => returnToHome(tab.id)}
                  on:navigate={(e) => navigatePage(tab.id, e.detail.url)}
                  on:error={(e) => toast(e.detail.text, true)}
                  on:openTab={(e) => openPage(e.detail.url)}
                  on:recover={() => recoverPage(tab.id)}
                  on:resume={() => patchTab(tab.id, { crashed: undefined })}
                />
              {/key}
            </div>
            {/if}
            {#if filesStage}
              <div class="page-host">
                <FilesBrowser root={tab.cwd || folder} showBack on:back={() => returnToHome(tab.id)} on:open={(e) => void openFile(e.detail.path, { standalone: true })} />
              </div>
            {:else if termStage}
              <div class="page-host">
                <BackCorner label="Back to New session" {motion} on:back={() => returnToHome(tab.id)} />
                {#if tabTermInfo}
                  {#key tab.id}<TerminalView info={tabTermInfo} />{/key}
                {/if}
              </div>
            {/if}
            <!-- Stays mounted on a page or a maximized pane, hidden, so the
                 threads kept in it come back as they were. -->
            <section class="session" class:away={pageStage || paneMax || filesStage || termStage}>
              {#if !fileTab && (coverOn || parent)}
                <BackCorner
                  label={coverOn ? "Back" : `Back to ${parent?.title || "Untitled"}`}
                  {motion}
                  on:back={() => (coverOn ? clearCover() : parent && openSession(parent.id))}
                />
              {/if}
            {#if coverOn && cover}
              <StageCover
                kind={cover}
                {threads}
                {motion}
                bind:section={settingsSection}
                on:close={clearCover}
                onReport={reportProblem}
                on:openSession={(e) => {
                  clearCover();
                  openSession(e.detail.id);
                }}
                on:deleteSession={(e) => remove(e.detail.id)}
                on:pinSession={(e) => void pinSession(e.detail.id, e.detail.pinned)}
                on:newSession={() => {
                  clearCover();
                  newSession();
                }}
              />
            {:else if fileTab && tab.doc}
              {#key `${tab.id}:${tab.doc.version}`}
                <FileReader
                  bind:this={readerRef}
                  doc={tab.doc}
                  folder={fileFolder}
                  anchor={tab.anchor ?? null}
                  on:update={(e) => updateDocContent(tab.id, e.detail.id, e.detail.content)}
                />
              {/key}
            {/if}
            {#if keptIds.length}
            <!-- The last few sessions stay laid out but hidden, so going back to one is a
                 reveal, not a rebuild. -->
            <div class="workarea" class:away={!threadUp} style:--dock="{dockHeight}px" style:--stack="{dockHeight}px" bind:this={workareaEl}>
              <!-- In a fixed order: moving a long thread in the page takes a second. -->
              {#each [...keptIds].sort() as id (id)}
                {#if kept[id]}
              <div
                class="scroll"
                class:asleep={id !== shown}
                class:under-cards={id === shown && (heldRows.length > 0 || waitsOf($sessionWaits, id).length > 0)}
                inert={id !== shown || undefined}
                bind:this={scrollEls[id]}
                use:follow.attach
              >
                <KeptThread
                  bind:this={threadRefs[id]}
                  props={kept[id]}
                  on:startDraft={startDraft}
                  on:removeDraft={() => shown && void remove(shown)}
                  on:voted={(e) => settle(e.detail.key)}
                  on:answered={(e) => settle(e.detail.key)}
                  on:proposal={(e) => void answerProposal(e.detail.session)}
                  on:reviseProposal={() => {
                    omnibar?.focus();
                    toast("Type what to change in the composer.");
                  }}
                  on:edited={(e) => {
                    comp.input = e.detail.text;
                    comp.attachments = e.detail.files;
                    comp.quotes = e.detail.quotes;
                    comp = comp;
                    omnibar?.focus();
                    toast("Loaded into composer. Edit and send.");
                  }}
                  on:retry={retryLast}
                  on:compact={() => void compact()}
                  on:reply={(e) => void sendReply(e.detail.text)}
                on:rewind={(e) => void rewindTo(e.detail.nth, e.detail.text, e.detail.files)}
                on:pickModel={pickAndRetry}
                  on:openSession={(e) => openSession(e.detail.id)}
                  on:peekSession={(e) => paneSession(e.detail.id, e.detail.title)}
                  on:peekSubagent={(e) => paneSubagent(e.detail.id, e.detail.title)}
                  on:showTerminal={(e) => showTerminal(e.detail.id)}
                />
              </div>
                {/if}
              {/each}
              <ToEnd show={threadUp && moreBelow} waits={waits(openAsks)} on:click={() => follow.toBottom(true)} />
            </div>
            {/if}
            </section>
            <SidePane
              {pane}
              pages={panePages}
              docs={$paneDocs}
              folder={fileTab ? fileFolder : folder}
              plan={sessionHasInfo ? (meta?.plan ?? null) : null}
              subagents={sessionHasInfo ? subagents : []}
              hasInfo={paneHasInfo}
              infoCount={familyActive}
              width={activePaneWidth}
              minWidth={paneShowingInfo ? INFO_MIN : PANE_MIN}
              maxWidth={paneShowingInfo ? INFO_MAX : PANE_MAX}
              open={paneShown}
              maximized={paneMax}
              joined={!bareStage}
              handle={paneHere}
              drawer={isNarrow && !paneMax}
              key={paneKey}
              on:reveal={() => togglePane(true)}
              on:add={(e) =>
                e.detail.kind === "terminal"
                  ? void paneShell(folder || (tab.cwd ?? ""), e.detail.from).catch(toastError)
                  : paneAdd(e.detail.kind, e.detail.url, e.detail.from)}
              on:pick={(e) => pickPane(e.detail.id)}
              on:close={(e) => paneClose(e.detail.id)}
              on:launcher={() => paneNewTab()}
              on:maximize={() => setPaneMode(paneMax ? "docked" : "maximized")}
              on:swap={() => swapMainAndSide()}
              on:dismiss={() => togglePane(false)}
              on:resize={(e) => resizePane(e.detail.width, paneShowingInfo)}
              on:openFile={(e) => paneOpenFile(e.detail.path)}
              on:navigate={(e) => navigatePage(e.detail.id, e.detail.url)}
              on:error={(e) => toast(e.detail.text, true)}
              on:openTab={(e) => openPage(e.detail.url)}
              on:recover={(e) => recoverPage(e.detail.id)}
              on:resume={(e) => patchTab(e.detail.id, { crashed: undefined })}
              on:attach={(e) => void attachShot(e.detail.id)}
              chat={sessionHasInfo && shown ? { parent: shown, title: meta?.title || tab.title, model: comp.model, effort: comp.effort } : null}
              on:settings={(e) => openSettings(e.detail.section)}
              on:openSession={(e) => openSession(e.detail.id)}
            >
              <svelte:fragment slot="info">
                <SessionInfo
                  {...infoProps}
                  on:openSession={(e) => openSession(e.detail.id)}
                  on:peekSession={(e) => paneSession(e.detail.id, e.detail.title)}
                  on:compact={() => void compact()}
                  on:moved={(e) => relocated(e.detail.meta)}
                  on:branchChanged={(e) => branchChanged(e.detail.branch)}
                  on:toggleRemote={(e) => setRemote(e.detail.on)}
                  on:openSubagent={(e) => paneSubagent(e.detail.id, e.detail.title)}
                />
              </svelte:fragment>
            </SidePane>
            <QuoteSelection
              enabled={sessionHasInfo && !!shown}
              chatInFront={pane?.items.find((i) => i.id === pane?.active)?.kind === "chat"}
            />
          </div>
        </div>
      {/if}

      {#if !pageStage && !coverOn && !paneMax && !fileTab && !filesStage && !termStage}
      <div
        class="composer"
        class:docked={hasSession || coverOn}
        style:--shift="{shift}px"
        use:settledHeight={{ set: (h) => (dockHeight = h) }}
      >
        <Omnibar
          bind:this={omnibar}
          bind:input={comp.input}
          bind:model={comp.model}
          bind:effort={comp.effort}
          bind:permission={$permissionMode}
          {policy}
          bind:attachments={comp.attachments}
          quotes={comp.quotes ?? []}
          on:dropQuote={(e) => {
            comp.quotes = (comp.quotes ?? []).filter((q) => q.text !== e.detail.text);
            comp = comp;
          }}
          context={contextFile}
          on:dropContext={() => (contextOff = contextFile)}
          bind:worktree={comp.worktree}
          {folder}
          folderLocked={!!tab.sessionId}
          started={!!tab.sessionId}
          {branch}
          {streaming}
          board={remoteOn ? $remoteBoard : $board}
          remoteHost={$remoteInfo?.host ?? ""}
          remote={remoteOn}
          remoteLocked={!!tab.sessionId}
          on:remote={(e) => setRemote(e.detail.on)}
          remoteCwd={comp.remoteCwd ?? ""}
          on:remoteFolder={(e) => {
            comp.remoteCwd = e.detail.path;
            comp = comp;
          }}
          hero={!hasSession && !coverOn}
          hint={!!shown && compacting === shown ? "Summarising the conversation…" : openAsks.proposal ? "Say what to change, or accept the plan above" : ""}
          {project}
          waits={waitsOf($sessionWaits, shown)}
          queue={heldRows}
          queuePaused={queueIsPaused}
          on:send={() => void send()}
          on:openUrl={(e) => openMainPage(e.detail.url)}
          on:unhold={(e) => shown && unhold(shown, e.detail.id)}
          on:dropHeld={(e) => shown && dropQueued(shown, e.detail.id)}
          on:moveHeld={(e) => shown && moveQueued(shown, e.detail.id, e.detail.to)}
          on:resumeQueue={() => shown && resumeQueue(shown)}
          on:side={() => void sideTask(false)}
          on:sideHeld={(e) => void sideTask(true, e.detail.id)}
          on:sendHeldNow={(e) => void sendHeldNow(e.detail.id)}
          canSide={tab.kind === "session" && !!tab.sessionId}
          on:stop={() => stop()}
          on:command={(e) => onCommand(e.detail.name)}
          on:unavailable={() => openSettings(remoteOn ? "remote" : "providers")}
          on:folder={(e) => patchTab(tab.id, { cwd: e.detail.path })}
          on:project={(e) => loadProject(e.detail.path ?? tab.cwd ?? folder)}
        />
      </div>
      {/if}
      {#if tab.kind === "session" && !hasSession && !coverOn && !paneMax && !tab.filePath}
        <div class="home-launch" style:--shift="{shift}px" style:--dock="{dockHeight}px">
          <LauncherActions variant="home" on:pick={(e) => void onHomeLaunch(e.detail.kind)} />
        </div>
      {/if}
    {/if}
    </main>
  </div>

  <ImageViewer />

  <Toasts
    chrome={toastsUp}
    on:open={(e) => {
      if (immersive) void setImmersive(false);
      openSession(e.detail.session);
    }}
  />
</div>

<style>
  .shell {
    position: relative;
    width: 100vw;
    height: 100vh;
    display: flex;
    flex-direction: column;
    /* Not hidden: focusing a field on a card still below the window would scroll all of it. */
    overflow: clip;
    border-radius: var(--radius);
    background: var(--bg);
  }
  :global(html.parzi-maximized) .shell {
    border-radius: 0;
  }
  /* The card look is one set of values for all of Parzi (theme.css, --surface and --blur); on
     Home it eases as it changes. */
  .on-home :global(.ob .box) {
    transition:
      background var(--dur) ease;
  }
  /* Onto or off the wallpaper: colours ease over about the picture's fade, so glass turns solid
     and outlines come in rather than snap. */
  .art-shift :global(.top-tab) {
    transition:
      background var(--dur-slow) var(--ease-even),
      border-color var(--dur-slow) var(--ease-even),
      color var(--dur-slow) var(--ease-even),
      transform var(--dur) ease;
  }
  /* On Home the open tab is the composer's glass, blur included;
     elsewhere it is the session card's, which has none. Both have the edge. */
  .on-home :global(.tabs .top-tab:is(.active, :hover)) {
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
  }
  .on-home :global(.tabs .top-tab.active) {
    background: var(--surface-raised);
  }

  main {
    position: relative;
    z-index: 1;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .content {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .fill {
    flex: 1;
    min-height: 0;
    display: flex;
    margin: 0 var(--gap);
    overflow: hidden;
  }
  .fill.col {
    flex-direction: column;
  }
  .stagerow {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }
  /* One big card for the session and its side pane, split inside by a quiet hairline. */
  .stage-card {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    margin: 0 var(--gap);
    overflow: hidden;
  }
  /* Home: no card behind the composer, only the pane's own glass on the right. */
  .stage-card.bare {
    margin-left: 0;
    margin-right: 0;
  }
  /* The copy that slides down as the card closes (rise.ts). */
  .stagerow > :global(.stage-card.sinking) {
    position: absolute;
    z-index: 1;
    margin: 0;
    pointer-events: none;
  }
  .stagerow > :global(.stage-card.sinking *) {
    animation: none !important;
    transition: none !important;
    /* Real heights at once, not estimates: it is scrolled to where the card was. */
    content-visibility: visible !important;
  }
  .session {
    position: relative;
    min-width: 0;
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }
  .page-host {
    position: relative;
    min-width: 0;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .page-host :global(.page) {
    flex: 1;
    min-height: 0;
  }
  .workarea {
    --foot: calc(var(--dock) + var(--space) * 8);
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    container-type: inline-size;
  }

  /* In a session the composers sit on the session's card, over a picture that is blurred
     already: solid there, not frosted. */
  .composer.docked :global(:is(.ob .box, .over-bar)),
  .stagerow :global(aside.pane :is(.ob .box, .over-bar)) {
    background: var(--raised);
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
  }
  /* Kept but not in front: out of the flow, not drawn, its layout and
     scroll place held for when it comes back. */
  .session.away,
  .workarea.away,
  .scroll.asleep {
    position: absolute;
    inset: 0;
    visibility: hidden;
    pointer-events: none;
    content-visibility: hidden;
  }
  .scroll {
    --foot: calc(var(--dock) + var(--space) * 8 - var(--tuck));
    flex: 1;
    margin-bottom: var(--tuck);
    overflow-x: hidden;
    overflow-y: auto;
    container-name: thread-scroll;
    container-type: size;
    padding-bottom: var(--foot);
    user-select: text;
    /* The picture is blurred already. Frosting cards in the thread again halved the frame rate. */
    --blur: none;
  }

  /* On Home the composer box sits on the window's middle line, the same
     line as the side pane's handle; the line above it hangs over it. */
  .composer {
    position: absolute;
    left: 50%;
    bottom: 50%;
    z-index: 20;

    width: min(var(--read), calc(100% - 64px - 2 * var(--shift, 0px)));
    transform: translate(calc(-50% - var(--shift, 0px)), 50%);
    /* Plays once, as it appears: moving down into a session it stays solid. */
    animation: dock-in var(--dur-move) var(--ease-out);
    transition: width var(--dur-move) var(--ease-out), bottom var(--dur-move) var(--ease-out), transform var(--dur-move) var(--ease-out);
  }

  .composer.docked {
    bottom: 14px;

    width: min(var(--read), calc(100% - 64px - 2 * var(--shift, 0px)));
    transform: translate(calc(-50% - var(--shift, 0px)), 0);
  }
  /* Quiet row below the centred Home composer: pills and Continue sit on the wallpaper. */
  .home-launch {
    position: absolute;
    left: 50%;
    top: calc(50% + var(--dock, 110px) / 2 + var(--space) * 4);
    z-index: 19;
    width: min(var(--read), calc(100% - 64px - 2 * var(--shift, 0px)));
    transform: translateX(calc(-50% - var(--shift, 0px)));
    transition:
      width var(--dur-move) var(--ease-out),
      top var(--dur-move) var(--ease-out),
      transform var(--dur-move) var(--ease-out);
  }
  @keyframes dock-in {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .composer {
      animation: none;
    }
  }
</style>
