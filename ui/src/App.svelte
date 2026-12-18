<script lang="ts">
  import { DUR } from "./lib/motion";
  import { onMount, tick } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api, brain, deskSync, onBrowser, onBrowserKey, onBrowserOpen, onDesk, onOpenFiles, onResync, onRunEvent, type ChatEvent, type PageEvent, type SessionMeta } from "./lib/api";
  import type { OpenFileDetail, OpenNoteDetail } from "./lib/links";
  import { scrollKey } from "./lib/readerScroll";
  import { deskAnswer, onBrowserAsk } from "./lib/api";
  import { defineActions, describeActions, runAction } from "./lib/actions";
  import { click as clickControl, screen as readScreen, type as typeControl } from "./lib/appScreen";
  import { addPrompt, dropTabPrompts } from "./lib/browserState";
  import { recordFavicon } from "./lib/browserData";
  import { writeStore } from "./lib/storage";
  import TopBar from "./lib/TopBar.svelte";
  import DefaultArt from "./lib/DefaultArt.svelte";
  import Omnibar from "./lib/Omnibar.svelte";
  import PanelHeader from "./lib/PanelHeader.svelte";
  import SessionInfo from "./lib/SessionInfo.svelte";
  import SidePane from "./lib/SidePane.svelte";
  import DotNav from "./lib/DotNav.svelte";
  import { activeHeadingIndex } from "./lib/headings";
  import PaneStrip from "./lib/PaneStrip.svelte";
  import { EMPTY_PANE, INFO_TAB, canSplit, columnView, keepsPane, paneMode, savePanes, type PaneColumn, type PaneItem } from "./lib/sidePane";
  import { paneDrag } from "./lib/paneDrag";
  import { bindComposerFocus, infoDefault, infoWidth, narrow, notePaneView, openPane, paneAdd, paneClose, paneContext, paneDoc, paneDocs, paneFile, paneMeetsInfo, paneNewTab, paneOpenFile, panePage, panes, paneMerge, paneMove, paneWidth, pickPane, resizePane, setPaneMode, splitWidth, toggleInfo, togglePane, DRAWER_ROOM, SPLIT_MAX, SPLIT_MIN, INFO_MAX, INFO_MIN, PANE_MAX, PANE_MIN } from "./lib/paneStore";
  import FileReader, { fileDoc as diskDoc, imageDoc, isImagePath } from "./lib/FileReader.svelte";
  import FindBar from "./lib/FindBar.svelte";
  import ImageViewer from "./lib/ImageViewer.svelte";
  import Thread from "./lib/Thread.svelte";
  import PageView from "./lib/PageView.svelte";
  import ManagerView from "./lib/ManagerView.svelte";
  import ArtifactCard from "./lib/widgets/ArtifactCard.svelte";
  import Onboarding from "./lib/Onboarding.svelte";
  import { onboarded, recordVisit, titleVisit } from "./lib/browserData";
  import { activeId, addTab, bindTabHooks, closeTab, moveStripTab, patchTab, selectTab, tabs, tabsKey } from "./lib/tabStore";
  import Settings from "./lib/Settings.svelte";
  import Icon from "./lib/Icon.svelte";
  import { board, ensureBoard, refreshUsage } from "./lib/providerStore";
  import { isRemote, loadRemoteInfo, onRemoteStatus, refreshRemoteBoard, remote, remoteBoard, remoteInfo } from "./lib/remote";
  import { permissionFor } from "./lib/permission";
  import { provideClearSessions } from "./lib/sessions";
  import { applyThemeCss, refreshBackground } from "./lib/theme";
  
  import { checkForUpdatesSoon } from "./lib/updateStore";
  import { artifactTab, displayTitle, ensureComposer, hostOf, pageTab, placeTab, sessionTab, type ArtifactDoc, type Tab, type TabComposerState } from "./lib/tabs";

  import { sessionMarks, watchActivity, type SessionMark } from "./lib/activity";
  
  import { toast, toastError, toasts, notify, chime, dismissToast } from "./lib/toast";
  import { freshNotice } from "./lib/notifyPrefs";
  import { nameOf } from "./lib/providerRows";
  import { follower } from "./lib/follow";
  
  import { heldLabel } from "./lib/held";
  import { echoOf, isPaused, phaseOf, tabKey, workingSet } from "./lib/sendState";
  import { covered, setOverlay } from "./lib/overlay";
  import { tooltip } from "./lib/tooltip";
  
  import { reveal } from "./lib/liveEvents";
  import { deskRows, type DeskCmd } from "./lib/desk";
  import { appActions, onKey, shortcut, type CommandHost } from "./lib/commands";
  import { act, answerProposal, bindSessionHost, clearFinishedSessions, compact, dropApproval, dropCachedThread, dropQueued, fillDraft, fork, keepDraft, moveQueued, noteBranch, noteThreads, onEvent, permissionMode, persistDrafts, pinSession, refreshThreads, relocated, reload, remove, resumeQueue, retryLast, rewindTo, send, sendHeldNow, sendReply, session, settle, showDraft, showSession, sideTask, startDraft, stop, threadList, unhold } from "./lib/sessionController";

  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const motion = reduced ? { duration: 0 } : { duration: 200, easing: cubicOut };

  // The last wallpaper, shown at once on a reload; the backend's answer replaces it.
  let bg = (() => {
    try {
      return localStorage.getItem("parzi.bg.last") ?? "";
    } catch {
      return "";
    }
  })();
  $: try {
    localStorage.setItem("parzi.bg.last", bg);
  } catch {}

  $: sessionMarks.set(
    Object.fromEntries<SessionMark>([
      ...Object.entries(unseen),
      ...[...working].map((id) => [id, "running"] as const),
      ...[...approvals, ...questions, ...requests].map((x) => [x.session, "waiting"] as const),
    ]),
  );
  let branch = "";

  let model = "";
  let warmed = "";
  let policy = "";
  $: working = workingSet(sends);
  $: sending = phaseOf(sends, tab.sessionId ?? tabKey(tab.id)) === "sending";
  $: heldRows = (tab.kind === "session" && shown ? sends.queue[shown] ?? [] : []).map((item) => ({
    id: item.id,
    text: heldLabel(item),
    detail: item.files.length ? `${item.files.length} file${item.files.length === 1 ? "" : "s"}` : "",
  }));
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
    { input: comp.input, attachments: comp.attachments },
  );

  function hostSessionOf(id: string): string | null {
    let cur = threads.find((t) => t.id === id)?.parent_id ?? null;
    for (let guard = 0; cur && guard < 50; guard++) {
      if ($tabs.some((t) => t.kind === "session" && t.sessionId === cur)) return cur;
      cur = threads.find((t) => t.id === cur)?.parent_id ?? null;
    }
    return null;
  }

  $: familyActive = (() => {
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
  })();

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
  let setupOpen = false;
  let setupStep = 0;
  let setupServer = false;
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
    try {
      localStorage.setItem("parzi.remote.prefer", on ? "1" : "0");
    } catch {}
    if (!on) return;
    try {
      remoteInfo.set(await remote.connect());
      await refreshRemoteBoard();
    } catch (e) {
      toast(`Can't reach the remote, so this stays on this PC: ${e}`, true);
      comp.remote = false;
      comp = comp;
      preferRemote = false;
      try {
        localStorage.setItem("parzi.remote.prefer", "0");
      } catch {}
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
  $: approval = approvals.find((a) => a.session === shown) ?? null;
  // A plan the agent proposed waits on the session (meta.proposal) and shows
  // where a question would; its answer goes as the next message. A question
  // from a tool call comes first.
  $: openQuestion = questions.find((q) => q.session === shown) ?? null;
  $: proposal = !openQuestion && !!shown && meta?.id === shown && meta.proposal?.items?.length ? meta.proposal : null;
  // A proposal that arrives brings the thread down to it, once.
  let seenProposal = "";
  $: proposalFor = proposal ? (shown ?? "") : "";
  $: if (proposalFor !== seenProposal) {
    seenProposal = proposalFor;
    if (seenProposal) void scrollToBottom(true);
  }
  $: openRequest = requests.find((r) => r.session === shown) ?? null;
  $: asks = [...questions, ...requests.map((r) => ({ key: r.key, session: r.session, question: r.request, options: [] }))];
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

  // Settings and Sessions cover the session tab; pages and files are tabs.
  let cover: "settings" | "sessions" | null = null;
  let coverFor = "";
  $: coverOn = cover !== null && tab.kind === "session" && $activeId === coverFor;
  // Home with its side pane open is a card like a session: the picture dims behind it.
  $: showWallpaper = tab.kind === "session" && !hasSession && !coverOn && (!paneShown || paneDrawer);
  $: overArt = showWallpaper && !!bg;
  $: onHome = showWallpaper;

  /* For a moment after the window comes to or leaves Home (or Home goes
     onto or off the wallpaper), the glass, the outlines and the colours
     ease to their new look (.art-shift) instead of switching at once,
     alongside the picture's fade (DefaultArt). */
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

  function showCover(kind: "settings" | "sessions") {
    const id = sessionHost();
    cover = kind;
    coverFor = id;
    if ($activeId !== id) selectTab(id);
  }

  $: sessionProject = (hasSession ? meta?.project : "") || sideMeta?.project || project?.slug || "";
  $: projectTitle = project && project.slug.toLowerCase() === sessionProject.toLowerCase() ? project.title : "";
  // Browser tabs get the standalone info column on their own: there is not always a
  // session behind a page, so the column shows the current context instead
  // of waiting for one.
  $: pageOwner = tab.kind === "page" ? (tab.owner ?? tab.group ?? null) : null;
  $: pageOwnerMeta = pageOwner ? (threads.find((t) => t.id === pageOwner) ?? null) : null;
  $: sideId = pageOwner ?? shown ?? "";
  $: sideMeta = pageOwnerMeta ?? meta;

  // One right-hand pane per tab, kept by lib/paneStore: browser pages,
  // project files, opened files and the plan, and how the pane shows
  // (closed, docked or maximized). Sessions, Home and an open file each
  // have one; a session's, and a page tab's, has the pinned Session info.
  let paneLoading = new Set<string>();
  bindComposerFocus(() => omnibar?.focus());
  bindTabHooks({
    selected(next) {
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
    hasInfo: (t) => (t.id === $activeId ? paneHasInfo : t.kind === "page" || (t.kind === "session" && !!t.sessionId)),
  });
  // Read here, not back from the store: a store set in a $: block reaches
  // the blocks before it in the same update too late.
  $: isNarrow = innerWidth < 900;
  $: narrow.set(isNarrow);
  $: stripTabs = $tabs.filter((t) => !t.pane);
  // An open file reads like a session with the composer away: the same card, the same pane.
  $: fileTab = tab.kind === "artifact" && !!tab.file && !!tab.doc;
  $: fileFolder = fileTab ? (threads.find((t) => t.id === tab.group)?.cwd ?? tab.cwd ?? (tab.filePath ?? "").replace(/[\/][^\/]*$/, "")) : "";
  // Sessions, Home and files have a pane of tabs; a page tab's pane holds
  // only Session info for the session behind it.
  $: paneHere = tab.kind === "session" || fileTab;
  $: pageStage = tab.kind === "page";
  $: sessionHasInfo = tab.kind === "session" && (hasSession || coverOn);
  $: paneHasInfo = sessionHasInfo || pageStage;
  $: paneKey = paneHere || pageStage ? tab.id : "";
  $: paneContext.set({ key: paneKey, here: paneHere, hasInfo: paneHasInfo });
  // A session or page shown takes the info default as its own choice; Home
  // turning into a session drops a fold made on Home.
  let infoMet = "";
  $: meetInfo(tab.id, tab.kind === "page" || (tab.kind === "session" && hasSession));
  function meetInfo(key: string, has: boolean) {
    const tag = has ? key : `bare:${key}`;
    if (tag === infoMet) return;
    const became = has && infoMet === `bare:${key}`;
    infoMet = tag;
    if (has) paneMeetsInfo(key, became);
  }
  $: pane = $panes[paneKey] ?? EMPTY_PANE;
  $: mode = paneKey ? paneMode(pane, paneHasInfo, $infoDefault) : "closed";
  $: panePages = $tabs.filter((t) => t.pane && t.group === paneKey);
  // The pane's two columns: the main one at the window's edge, and a split
  // beside it when a tab was moved there (not in a narrow window's drawer).
  $: mainView = columnView(pane, "main", paneHasInfo);
  $: splitView = pane.split ? columnView(pane, "split", paneHasInfo) : null;
  $: mainPane = { items: mainView.items, active: mainView.active };
  $: splitPane = splitView ? { items: splitView.items, active: splitView.active } : EMPTY_PANE;
  $: paneActive = mainView.active === INFO_TAB ? null : (mainView.items.find((i) => i.id === mainView.active) ?? null);
  $: paneShowingInfo = mainView.hasInfo && mainView.active === INFO_TAB;
  $: canSplitFront = paneHere && canSplit(pane, mainView.active, paneHasInfo);
  $: paneShown = mode !== "closed";
  // Too narrow to sit beside the stage, a docked pane floats over it as a
  // drawer. Over a page tab the native page gives way to its snapshot.
  $: paneDrawer = isNarrow && mode === "docked";
  $: setOverlay("pane-drawer", paneDrawer && pageStage);
  $: paneMax = mode === "maximized";
  $: splitShown = !!splitView && paneShown && !isNarrow;
  $: splitActive = splitShown && splitView ? (splitView.items.find((i) => i.id === splitView?.active) ?? null) : null;
  $: infoShown = paneShown && (paneShowingInfo || (splitShown && !!splitView?.hasInfo && splitView.active === INFO_TAB));
  // Web pages show one at a time: with one in front of each column, the
  // column last asked for is live and the other offers to swap.
  let liveColumn: PaneColumn = "main";
  $: bothPages = splitShown && paneActive?.kind === "browser" && splitActive?.kind === "browser";
  $: splitSpan = splitShown ? $splitWidth + 1 : 0;
  // Home with the pane folded: no card, only the composer on the picture.
  $: bareStage = tab.kind === "session" && !sessionHasInfo && (!paneShown || paneDrawer);
  $: activePaneWidth = paneShowingInfo ? $infoWidth : $paneWidth;
  // The pane's left edge, from the window's right: its width, the card's border and margin.
  $: paneSpan = (paneDrawer ? Math.min(activePaneWidth, innerWidth - DRAWER_ROOM) : activePaneWidth + splitSpan) + 1 + 8;
  $: shift = Math.round((paneShown && !paneDrawer ? activePaneWidth + splitSpan : 0) / 2);
  $: savePanes(Object.fromEntries(Object.entries($panes).filter(([k, v]) => keepsPane(v) && $tabs.some((t) => t.id === k))));
  $: for (const front of [paneActive, splitActive]) {
    if (front?.kind === "file" && front.path && !$paneDocs[front.id]) void loadPaneDoc(front);
  }
  // The file in front of this tab's side pane goes with each message, as a
  // chip in the composer; its x leaves it out until another file comes up.
  let contextOff = "";
  $: viewedFile = !paneShown ? "" : [paneActive, splitActive].find((f) => f?.kind === "file" && f.path && !f.note)?.path ?? "";
  $: contextFile = viewedFile && viewedFile !== contextOff && !comp.attachments.includes(viewedFile) ? viewedFile : "";
  // The pane's page leaves the screen with its PageView; the native view must go too.
  $: notePaneView(paneShown && (paneActive?.kind === "browser" || splitActive?.kind === "browser"), pageVisible);

  // Session info, the same in whichever column shows it.
  $: infoProps = {
    session: sideId,
    project: sessionProject,
    projectTitle,
    folder: pageStage ? (sideMeta?.cwd ?? "") : folder,
    branch: pageStage ? (sideMeta?.branch ?? "") : branch,
    remoteHost: !pageStage && remoteOn ? ($remoteInfo?.host ?? "") : "",
    remoteAvailable: pageStage ? "" : ($remoteInfo?.host ?? ""),
    contextUsed: pageStage ? 0 : context.used,
    contextLimit: pageStage ? 0 : context.limit,
    compacting,
    streaming: pageStage ? !!sideId && working.has(sideId) : streaming,
    threads,
    running: working,
    approvals,
    questions: asks,
  };
  function branchChanged(name: string) {
    branch = name;
    noteBranch(name);
  }

  /** A file or note shown as a tab in the session's side pane; false
   *  when there is no session pane to show it in. */
  function paneShowDoc(doc: ArtifactDoc, path: string, note = false): boolean {
    const key = paneKey;
    if (!key || !sessionHasInfo) return false;
    paneFile(key, doc, path, note);
    openPane(key);
    return true;
  }

  /** A file opened on its own: a session tab whose side pane fills the
   *  window with it. Folding the pane back gives the composer beside it. */
  function openFileSession(doc: ArtifactDoc, path: string, note = false) {
    const id = `file:${path}`;
    const host = $tabs.find((t) => t.kind === "session" && !t.sessionId && t.filePath === path && $panes[t.id]?.items.some((i) => i.id === id));
    if (host) {
      paneFile(host.id, doc, path, note, { max: true });
      selectTab(host.id);
      return;
    }
    const t: Tab = { ...sessionTab(null, doc.title), filePath: path, cwd: folder || recentFolder() };
    t.composer = ensureComposer(t.composer);
    $tabs = placeTab($tabs, t, $activeId, null);
    paneFile(t.id, doc, path, note, { max: true });
    selectTab(t.id);
  }

  async function loadPaneDoc(item: PaneItem) {
    if (!item.path || paneLoading.has(item.id)) return;
    const key = paneKey;
    const info = sessionHasInfo;
    paneLoading.add(item.id);
    const doc = await readDoc(item.path, !!item.note).catch(() => null);
    paneLoading.delete(item.id);
    if (doc) paneDoc(item.id, doc);
    else {
      toast(`Couldn't open ${item.path.split(/[\/]/).pop()}`, true);
      paneClose(item.id, key, info);
    }
  }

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

  function openRemoteSetup() {
    setupStep = 2;
    setupServer = true;
    setupOpen = true;
  }

  function openSetup() {
    setupStep = 0;
    setupServer = false;
    setupOpen = true;
  }

  async function loadBranch(dir: string) {
    const name = dir ? await api.gitBranch(dir).catch(() => "") : "";
    if (dir === folder) branch = name;
  }

  const follow = follower();

  // The dot column beside the thread: one dot per message you sent.
  let threadRef: Thread | null = null;
  let threadMarks: { key: string; label: string; tone: "" | "wait" | "bad" }[] = [];
  let threadActive = -1;
  let markFrame = 0;
  /** Lights the dot of the message at the top of the view. Turns not shown yet sit above it. */
  function updateThreadActive() {
    cancelAnimationFrame(markFrame);
    markFrame = requestAnimationFrame(() => {
      const el = scrollEl;
      if (!el || !threadMarks.length) return void (threadActive = -1);
      const box = el.getBoundingClientRect();
      const tops = threadMarks.map((m) => {
        const n = el.querySelector(`[data-mark="${CSS.escape(m.key)}"]`);
        return n ? n.getBoundingClientRect().top - box.top + el.scrollTop : -Infinity;
      });
      threadActive = activeHeadingIndex(tops, el.scrollTop, el.clientHeight, el.scrollHeight, 96);
    });
  }
  $: threadMarks, updateThreadActive();
  function jumpToMark(index: number) {
    const m = threadMarks[index];
    if (!m || !threadRef) return;
    follow.release();
    threadActive = index;
    void threadRef.jumpTo(m.key);
  }

  async function scrollToBottom(smooth = false) {
    await tick();
    follow.toBottom(smooth);
  }

  $: warm(model.split("/")[0]);
  $: warm(meta?.model.split("/")[0] ?? "");

  function warm(provider: string) {
    if (!provider || provider === "auto" || provider === warmed) return;
    warmed = provider;
    void api.warmAgent(provider).catch(() => {});
  }

  async function setImmersive(on: boolean) {
    if (immersive === on) return;
    immersive = on;
    document.documentElement.classList.toggle("parzi-maximized", on);
    await api.windowFullscreen(on).catch(() => {});
  }

  /** The folder of the session last worked on, leaving out throwaway scratch folders. */
  function recentFolder(): string | undefined {
    if (remoteOn) return undefined;
    const recent = threads
      .filter((t) => t.cwd && !/scratch/i.test(t.cwd) && !t.parent_id)
      .reduce<SessionMeta | null>((a, t) => (!a || t.updated > a.updated ? t : a), null);
    return recent?.cwd;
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

  /** A page opens in a side pane: an agent's own (owner) in its session
   *  tab's, one the person opens in the pane of the tab they're on. Only
   *  with no such tab (a page tab is open) does it get a tab of its own. */
  function openPage(url: string, id?: string, owner?: string | null, background = false) {
    if (!url) return;
    const host = owner ? $tabs.find((t) => t.kind === "session" && t.sessionId === owner && !t.pane) : paneHere ? tab : undefined;
    if (host) {
      panePage(host.id, url, id, owner ?? null);
      if (!background && host.id !== $activeId) selectTab(host.id);
      if (!background || host.id === $activeId) openPane(host.id);
      return;
    }
    if (!background && coverOn) clearCover();
    const at = owner ?? group;
    const existing = $tabs.find((t) => (id ? t.id === id : t.kind === "page" && t.url === url && (t.owner ?? t.group ?? null) === at));
    if (existing) {
      if (url && existing.url !== url) patchTab(existing.id, { url, title: hostOf(url) });
      if (owner !== undefined && existing.owner !== owner) patchTab(existing.id, { owner: owner ?? null });
      if (!background) selectTab(existing.id);
      return;
    }
    const t = pageTab(url, id, owner ?? null, owner ? null : group);
    t.composer = ensureComposer(t.composer);
    $tabs = placeTab($tabs, t, $activeId, at);
    if (!background) selectTab(t.id);
  }

  let anchorSeq = 0;
  const IS_MD = /\.(md|markdown)$/i;

  function sameDocId(a: string | undefined, b: string): boolean {
    return !!a && scrollKey(a) === scrollKey(b);
  }

  /** A doc in a tab stacked under `at`; an open one is refreshed, not doubled. */
  function openDocTab(doc: ArtifactDoc, at: string | null, file: boolean, background = false, hash?: string) {
    const existing =
      $tabs.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id) && (t.group ?? null) === at) ??
      (at === null ? $tabs.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id)) : undefined);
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
    $tabs = placeTab($tabs, t, $activeId, at);
    if (!background) selectTab(t.id);
  }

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

  /** A linked file opens in a tab stacked under the session; one that isn't
   *  text opens outside Parzi. */
  async function openFile(path: string, opts: { hash?: string; standalone?: boolean; fallbackNote?: string } = {}) {
    const at = opts.standalone ? null : group;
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

  async function openNote(path: string, opts: { hash?: string; fallbackDisk?: string } = {}) {
    const at = group;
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

  async function drainPendingFiles() {
    const paths = await api.takePendingFiles().catch(() => [] as string[]);
    for (const p of paths) {
      if (p) await openFile(p, { standalone: true });
    }
  }

  const ABS_PATH = /^([a-zA-Z]:[\\/]|\/|\\\\)/;

  async function hydrateRestoredFiles() {
    const pending = $tabs.filter((t) => t.kind === "artifact" && t.file && t.filePath && !t.doc);
    for (const t of pending) {
      const path = t.filePath!;
      const doc = await readDoc(path, !ABS_PATH.test(path));
      if (!$tabs.some((x) => x.id === t.id)) continue;
      if (!doc) {
        closeTab(t.id);
        continue;
      }
      // A file tab from before files opened as sessions becomes one, in place.
      const host: Tab = { ...sessionTab(null, doc.title), id: t.id, filePath: path, cwd: t.cwd ?? recentFolder(), composer: ensureComposer(t.composer) };
      $tabs = $tabs.map((x) => (x.id === t.id ? host : x));
      paneFile(t.id, doc, path, !ABS_PATH.test(path), { max: true });
    }
  }

  function updateDocContent(tabId: string, docId: string, content: string) {
    const t = $tabs.find((x) => x.id === tabId);
    if (!t?.doc || t.doc.id !== docId || t.doc.content === content) return;
    patchTab(tabId, { doc: { ...t.doc, content } });
  }

  /** An agent's ui.show_file: the file or note opens in a tab under its
   *  session, in the background. Errors go back to the agent. */
  async function showFileFor(session: string, path: string, note: boolean): Promise<{ text: string }> {
    const at = session || group;
    const doc = await readDoc(path, note);
    if (!doc) {
      if (note) throw new Error(`There is no note ${path} in the brain, and no file of that name in the session's folder.`);
      throw new Error(`${path} can't be read as text.`);
    }
    // Into the session's own side pane, beside its chat, without taking focus.
    const host = $tabs.find((t) => t.kind === "session" && !t.pane && t.sessionId === session);
    if (host) {
      paneFile(host.id, doc, path, note);
      if (host.id === $activeId) openPane(host.id);
      return { text: `${path} is open in the session's side pane.` };
    }
    openDocTab(doc, at, true, true);
    return { text: `${path} is open in a tab under the session.` };
  }

  function openArtifact(doc: ArtifactDoc) {
    openDocTab(doc, group, doc.kind === "markdown" || doc.kind === "md");
  }

  function openFromPage(opener: string, url: string) {
    const from = pageById(opener);
    const owner = from?.owner ?? null;
    // A page in a side pane opens its new windows beside it, in the same pane.
    if (from?.pane && from.group) {
      const pid = panePage(from.group, url, undefined, owner);
      api.browserPrepare(pid, url, owner).catch(() => {});
      return;
    }
    const t = pageTab(url, undefined, owner);
    $tabs = placeTab($tabs, t, opener);
    if (!owner) selectTab(t.id);
    api.browserPrepare(t.id, url, owner).catch(() => {});
  }

  function pageById(id: string): Tab | null {
    return $tabs.find((t) => t.id === id) ?? null;
  }

  async function recoverPage(id: string) {
    try {
      await api.browserRecover(id);
    } catch (e) {
      toastError(e);
    }
    await new Promise((r) => setTimeout(r, 250));
    patchTab(id, { crashed: undefined, loading: false });
  }

  function navigatePage(id: string, url: string) {
    patchTab(id, { url, title: hostOf(url) });
    api.browserNavigate(id, url).catch(toastError);
  }

  const pendingTitles = new Map<string, string>();

  function onPage(e: PageEvent) {
    const t = pageById(e.tab);
    if (!t) return;
    const patch: Partial<Tab> = {};
    if (e.loading !== undefined) patch.loading = e.loading;
    if (e.canGoBack !== undefined) patch.canGoBack = e.canGoBack;
    if (e.canGoForward !== undefined) patch.canGoForward = e.canGoForward;
    if (e.zoom !== undefined) patch.zoom = Math.abs(e.zoom - 1) < 0.005 ? undefined : e.zoom;
    if (e.bg) patch.bg = e.bg;
    if (e.crashed) patch.crashed = e.crashed;
    if (e.favicon) {
      patch.favicon = e.favicon;
      const at = e.url ?? t.url;
      if (at) recordFavicon(at, e.favicon);
    }
    if (e.loading === true && t.favicon) patch.favicon = undefined;
    if (e.loading === true) dropTabPrompts(e.tab);
    if (e.popupBlocked) addPrompt({ id: `popup-${e.tab}-${Date.now()}`, tab: e.tab, kind: "popup", url: e.popupBlocked });
    if (e.title) {
      patch.title = e.title.slice(0, 80);
      if (t.loading) pendingTitles.set(e.tab, e.title);
      else if (t.url) titleVisit(t.url, e.title);
    }
    if (e.url) {
      const pending = pendingTitles.get(e.tab);
      patch.url = e.url;
      if (e.url !== t.url && !e.title) patch.title = (pending ?? hostOf(e.url)).slice(0, 80);
      if (e.loading === false) {
        if (e.ok !== false) recordVisit(e.url, pending ?? "");
        pendingTitles.delete(e.tab);
      }
    }
    patchTab(e.tab, patch);
    if (e.fullscreen !== undefined && e.tab === $activeId) void setImmersive(e.fullscreen);
  }

  function openSession(id: string) {
    const existing = $tabs.find((t) => t.sessionId === id);
    if (existing) {
      selectTab(existing.id);
      return;
    }
    const title = displayTitle(threads.find((t) => t.id === id)?.title, "Session");
    const host = hostSessionOf(id);
    if (host) {
      const t = { ...sessionTab(id, title), group: host };
      t.composer = ensureComposer(t.composer);
      $tabs = placeTab($tabs, t, $activeId, host);
      selectTab(t.id);
      return;
    }
    if (tab.kind === "session" && !tab.sessionId && !events.length) {
      patchTab(tab.id, { sessionId: id, title });
      selectTab(tab.id);
    } else {
      addTab(sessionTab(id, title));
    }
  }

  function openSettings(section = "general") {
    settingsSection = section === "system" || section === "remote" || section === "skills" ? "general" : section;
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
      `Parzi ${version || "?"} · ${navigator.userAgent.includes("Windows") ? "Windows" : navigator.userAgent.includes("Mac") ? "macOS" : "Linux"}`,
    ].join("\n");
    const url = `https://github.com/lucas19919/Parzi/issues/new?body=${encodeURIComponent(body)}`;
    await api.openConfirmedUrl(url).catch(toastError);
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
    else if (name === "fork") void fork();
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

  function onDeskCmd(cmd: DeskCmd) {
    if (cmd.op === "open" && cmd.url) {
      openPage(cmd.url, cmd.id, cmd.owner ?? null, !cmd.focus);
    }
    else if (cmd.op === "navigate" && cmd.id && cmd.url) patchTab(cmd.id, { url: cmd.url, title: hostOf(cmd.url) });
    else if (cmd.op === "focus" && cmd.id) selectTab(cmd.id);
    else if (cmd.op === "close" && cmd.id) closeTab(cmd.id);
    else if (cmd.op === "show") showFromDesk(cmd);
    else if (cmd.op === "call" && cmd.id) void answerCall(cmd.id, cmd.call ?? {});
    else if (cmd.op === "theme") {
      // An agent changed the look: load it, and the wallpaper a pack may bring.
      void api
        .getThemeCss()
        .then(applyThemeCss)
        .then(() => refreshBackground())
        .then(() => document.dispatchEvent(new CustomEvent("parzi:theme")))
        .catch((e) => toast(`Couldn't load the new theme: ${e}`, true));
    }
    else if (cmd.op === "notify" && cmd.text) {
      // An agent's own heads-up: at most one a minute per session, and no
      // tone while the person is looking at that session.
      const sid = cmd.session ?? "";
      if (freshNotice(`notify:${sid}`, "", Date.now(), 60_000)) {
        notify(cmd.text, sid);
        const watching = document.hasFocus() && sid === shown && tab.kind === "session";
        if (!watching) chime(true);
      }
    } else if (cmd.op === "approval" && cmd.key) {
      dropApproval(cmd.key);
      if (cmd.label) toast(`${cmd.allow ? "Allowed" : "Denied"} from the command line: ${cmd.label}`);
    } else if (cmd.op === "deleted" && cmd.id) {
      const gone = cmd.id;
      dropCachedThread(gone);
      act({ type: "deleted", key: gone });
      for (const t of $tabs.filter((x) => x.sessionId === gone)) closeTab(t.id);
      void refreshThreads();
    }
  }

  /** Where the window is, in a line, for an agent looking at it. */
  function whereNow(): string {
    const page = coverOn && cover ? (cover === "settings" ? `Settings, ${settingsSection}` : "Sessions") : "";
    const kind = tab.kind === "page" ? "web page" : tab.kind === "session" ? (hasSession ? "session" : "Home") : tab.file ? "file" : tab.kind;
    return `Window: ${kind} tab "${tab.title || "New session"}"${page ? `, showing ${page}` : ""}${infoShown ? ", side column open" : ""}.`;
  }

  /** Answers the desk: an agent listing or running Parzi's actions, or
   *  looking at and using its controls (control.rs app_call). */
  async function answerCall(id: string, call: Record<string, unknown>) {
    const n = (k: string) => Number(call[k]);
    const str = (k: string) => (typeof call[k] === "string" ? (call[k] as string) : "");
    let result: unknown;
    try {
      switch (call.kind) {
        case "actions":
          result = { text: `${whereNow()}\n${describeActions(str("query"))}` };
          break;
        case "do":
          result = await runAction(str("action"), (call.args as Record<string, unknown>) ?? {}, call.confirmed === true);
          await tick();
          break;
        case "screen":
          result = { text: readScreen(str("query"), whereNow()) };
          break;
        case "click":
          result = clickControl(n("ref"), call.confirmed === true);
          await tick();
          break;
        case "type":
          result = typeControl(n("ref"), str("text"), call.enter === true);
          break;
        case "show_file":
          result = await showFileFor(str("session"), str("path"), call.note === true);
          break;
        default:
          result = { ok: false, error: `unknown call ${String(call.kind)}` };
      }
    } catch (e) {
      result = { ok: false, error: e instanceof Error ? e.message : String(e) };
    }
    await deskAnswer(id, result).catch(() => {});
  }

  function showFromDesk(cmd: DeskCmd) {
    if (cmd.what === "session" && cmd.id) {
      const id = cmd.id;
      if (cmd.focus !== false) openSession(id);
      else if (!$tabs.some((t) => t.sessionId === id)) {
        const t = sessionTab(id, displayTitle(cmd.title, "Session"));
        $tabs = placeTab($tabs, t, $activeId);
      }
    } else if (cmd.what === "settings") openSettings(cmd.section || "general");
    else if (cmd.what === "home") newSession();
  }

  async function warmPages() {
    await new Promise((r) => setTimeout(r, 1500));
    let last = "";
    try {
      last = localStorage.getItem(LAST_PAGE) ?? "";
    } catch {}
    const t = $tabs.find((x) => x.id === last && x.kind === "page" && x.url && x.id !== $activeId);
    if (t) await api.browserPrepare(t.id, t.url ?? "", t.owner ?? null).catch(() => {});
  }

  onMount(() => {
    const unRun = onRunEvent(onEvent);
    const unResync = onResync(() => void refreshThreads());
    const unDesk = onDesk((cmd) => {
      if (typeof cmd.rev === "number") deskRev = Math.max(deskRev, cmd.rev);
      onDeskCmd(cmd);
    });
    const unPage = onBrowser(onPage);
    const unOpen = onBrowserOpen((e) => openFromPage(e.tab, e.url));
    const unKey = onBrowserKey((name) => void shortcut(name, commands));
    const unAsk = onBrowserAsk((a) => addPrompt({ ...a }));
    const unOpenFiles = onOpenFiles(() => void drainPendingFiles());
    let unDrop: Promise<() => void> | null = null;
    try {
      unDrop = getCurrentWebview().onDragDropEvent((ev) => {
        if (ev.payload.type !== "drop") return;
        for (const p of ev.payload.paths) {
          if (IS_MD.test(p)) void openFile(p, { standalone: true });
        }
      });
    } catch {}
    const unActivity = watchActivity();
    const unActions = defineActions(appActions(commands));
    selectTab($activeId);
    void hydrateRestoredFiles();
    void drainPendingFiles();
    if (!$onboarded) setupOpen = true;
    void warmPages();
    const onBg = (e: Event) => (bg = (e as CustomEvent<string>).detail);
    document.addEventListener("parzi:bg", onBg);
    const onOpenPage = (e: Event) => {
      const url = (e as CustomEvent<string>).detail ?? "";
      if (!url) return;
      openPage(url);
    };
    document.addEventListener("parzi:open-page", onOpenPage);
    const onOpenArtifact = (e: Event) => {
      const doc = (e as CustomEvent<ArtifactDoc>).detail;
      if (doc?.content) openArtifact(doc);
    };
    document.addEventListener("parzi:open-artifact", onOpenArtifact);
    const onOpenNote = (e: Event) => {
      const detail = (e as CustomEvent<string | OpenNoteDetail>).detail;
      if (typeof detail === "string") {
        if (detail) void openNote(detail);
      } else if (detail?.path) {
        void openNote(detail.path, { hash: detail.hash, fallbackDisk: detail.fallbackDisk });
      }
    };
    document.addEventListener("parzi:open-note", onOpenNote);
    const onOpenFile = (e: Event) => {
      const detail = (e as CustomEvent<string | OpenFileDetail>).detail;
      if (typeof detail === "string") {
        if (detail) void openFile(detail);
      } else if (detail?.path) {
        void openFile(detail.path, { hash: detail.hash, fallbackNote: detail.fallbackNote });
      }
    };
    document.addEventListener("parzi:open-file", onOpenFile);
    const unClear = provideClearSessions(clearFinishedSessions);
    // Plan limits for the composer's ring: read now, then every 5 minutes.
    void refreshUsage();
    const usageEvery = setInterval(() => {
      if (!document.hidden) void refreshUsage();
    }, 5 * 60_000);
    api
      .getConfig()
      .then((cfg) => {
        policy = cfg.lanes?.default_mode ?? "";
        $permissionMode = permissionFor(policy);
      })
      .catch((e) => toast(`Couldn't read the tool policy, so agents will ask first: ${e}`, true));
    api
      .listThreads()
      .then((list) => {
        $threadList = list;
        noteThreads(list);
      })
      .catch((e) => toast(`Couldn't load sessions: ${e}`, true));
    void loadRemoteInfo().catch(() => {});
    let remoteDown = false;
    const unRemote = onRemoteStatus((s) => {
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
        if (remoteOn) void refreshRemoteBoard().catch(() => {});
        if (isRemote(shown)) void reload();
      }
      if (s.state === "synced") void refreshThreads();
      if (s.state === "settings") {
        void api
          .getConfig()
          .then((cfg) => {
            policy = cfg.lanes?.default_mode ?? "";
            $permissionMode = permissionFor(policy);
          })
          .catch(() => {});
      }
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
      unActivity();
      unActions();
      unClear();
      clearInterval(usageEvery);
      document.removeEventListener("parzi:open-page", onOpenPage);
      document.removeEventListener("parzi:open-artifact", onOpenArtifact);
      document.removeEventListener("parzi:open-note", onOpenNote);
      document.removeEventListener("parzi:open-file", onOpenFile);
      unRun.then((f) => f()).catch(() => {});
      unDesk.then((f) => f()).catch(() => {});
      unResync.then((f) => f()).catch(() => {});
      unRemote.then((f) => f()).catch(() => {});
      for (const un of [unPage, unOpen, unKey, unAsk, unOpenFiles]) un.then((f) => f()).catch(() => {});
      if (unDrop) unDrop.then((f) => f()).catch(() => {});
      document.removeEventListener("parzi:bg", onBg);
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
      on:select={(e) => selectTab(e.detail.id)}
      on:close={(e) => closeTab(e.detail.id)}
      on:move={(e) => moveStripTab(e.detail.id, e.detail.to)}
      on:newTab={newSession}
      on:manager={toggleManager}
      on:settings={toggleSettings}
      panelable={tab.kind === "page"}
      panelOpen={pageStage && paneShown}
      panelCount={familyActive}
      on:panel={() => toggleInfo()}
      paneSpan={paneShown ? paneSpan : 0}
    >
      <div slot="pane" class="pane-strips">
        {#if splitShown && splitView}
          <!-- Less the top bar's own inset, so the divider lands on the columns' hairline. -->
          <div class="strip-col" style:width="calc({$splitWidth + 1}px - var(--space) * 2)">
            <PaneStrip
              column="split"
              items={splitView.items}
              active={splitView.active}
              pages={panePages}
              hasInfo={splitView.hasInfo}
              infoCount={familyActive}
              on:pick={(e) => pickPane(e.detail.id)}
              on:close={(e) => paneClose(e.detail.id)}
              on:launcher={() => paneNewTab(undefined, "split")}
              on:move={(e) => paneMove(e.detail.id, e.detail.to)}
              on:merge={() => paneMerge()}
            />
          </div>
        {/if}
        <div class="strip-col main" class:beside={splitShown}>
          <PaneStrip
            column="main"
            items={mainView.items}
            active={mainView.active}
            pages={panePages}
            hasInfo={mainView.hasInfo}
            infoOnly={pageStage}
            infoCount={familyActive}
            maximized={paneMax}
            canSplit={canSplitFront}
            on:pick={(e) => pickPane(e.detail.id)}
            on:close={(e) => paneClose(e.detail.id)}
            on:launcher={() => paneNewTab()}
            on:move={(e) => paneMove(e.detail.id, e.detail.to)}
            on:split={() => paneMove(mainView.active, "split")}
            on:maximize={() => setPaneMode(paneMax ? "docked" : "maximized")}
          />
        </div>
      </div>
    </TopBar>
  {/if}

  <div class="content">
    <main>
    <FindBar bind:this={findBar} open={findOpen} target={findTarget} rev={findRev} on:close={() => (findOpen = false)} />
    {#if tab.kind === "artifact" && tab.file && !tab.doc}
      <div class="fill col"></div>
    {:else if tab.kind === "artifact" && tab.doc && !tab.file}
      <div class="fill col ghost" in:fade={{ duration: 150 }}>
        <PanelHeader title={tab.title} on:close={() => closeTab($activeId)} />
        {#key `${tab.id}:${tab.doc.version}`}
          <ArtifactCard data={tab.doc} reader />
        {/key}
      </div>
    {:else}
      <!-- One stage for Home, sessions, files and pages: the card and its side
           pane stay mounted as tabs change and the pane opens or closes. -->
      {#if paneKey}
        <div class="stagerow" out:fade|local={{ duration: motion.duration }}>
          <div class="stage-card" class:bare={bareStage}>
            {#if pageStage}
            <div class="page-host">
              {#key tab.id}
                <PageView
                  bind:this={page}
                  {tab}
                  {immersive}
                  on:navigate={(e) => navigatePage(tab.id, e.detail.url)}
                  on:error={(e) => toast(e.detail.text, true)}
                  on:openTab={(e) => openPage(e.detail.url)}
                  on:recover={() => recoverPage(tab.id)}
                  on:resume={() => patchTab(tab.id, { crashed: undefined })}
                />
              {/key}
            </div>
            {:else if !paneMax}
            <!-- A pane tab dragged out onto the stage goes to a split beside the main column. -->
            <section class="session" class:target={$paneDrag?.from === "main" && $paneDrag.over === "split"} data-pane-column={paneHere && !splitView ? "split" : undefined} out:fade|local={{ duration: motion.duration }}>
              {#if !fileTab && (coverOn || parent)}
                <div class="stage-corner">
                  {#if coverOn || parent}
                    <button
                      class="icon-btn corner-btn"
                      aria-label={coverOn ? "Back" : `Back to ${parent?.title || "Untitled"}`}
                      use:tooltip={coverOn ? "Back" : `Back to ${parent?.title || "Untitled"}`}
                      transition:fly|global={{ x: 28, ...motion }}
                      on:click={() => (coverOn ? clearCover() : parent && openSession(parent.id))}
                    >
                      <Icon name="arrowLeft" />
                    </button>
                  {/if}
                </div>
              {/if}
            {#if coverOn && cover === "settings"}
              <div class="cover" transition:fade|global={motion}>
                <Settings bind:section={settingsSection} on:setupRemote={openRemoteSetup} onSetup={openSetup} onReport={reportProblem} />
              </div>
            {:else if coverOn && cover === "sessions"}
              <div class="cover" transition:fade|global={motion}>
                <ManagerView
                  {threads}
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
              </div>
            {:else if fileTab && tab.doc}
              {#key `${tab.id}:${tab.doc.version}`}
                <FileReader
                  bind:this={readerRef}
                  doc={tab.doc}
                  folder={fileFolder}
                  anchor={tab.anchor ?? null}
                  full
                  on:update={(e) => updateDocContent(tab.id, e.detail.id, e.detail.content)}
                  on:close={() => closeTab($activeId)}
                />
              {/key}
            {:else if hasSession}
            <div class="workarea">
              {#if threadMarks.length >= 2}
                <DotNav
                  label="Your messages"
                  items={threadMarks}
                  active={threadActive}
                  on:jump={(e) => jumpToMark(e.detail.index)}
                />
              {/if}
              <div class="scroll" style:--dock="{dockHeight}px" bind:this={scrollEl} use:follow.attach on:scroll={updateThreadActive}>
                <Thread
                  bind:this={threadRef}
                  bind:marks={threadMarks}
                  sessions={threads}
                  {events}
                  liveEvents={live.events}
                  draft={meta?.status === "draft" ? { title: meta.title, brief: meta.brief ?? "" } : null}
                  draftStarting={sending}
                  on:startDraft={startDraft}
                  on:removeDraft={() => shown && void remove(shown)}
                  {approval}
                  question={openQuestion}
                  {proposal}
                  request={openRequest}
                  askerTitle={threads.find((t) => t.id === (openQuestion?.session ?? openRequest?.session ?? approval?.session ?? shown))?.title ?? ""}
                  agentName={nameOf(threads.find((t) => t.id === shown)?.model.split("/")[0] ?? "")}
                  {streaming}
                  session={shown ?? ""}
                  {folder}
                  provider={threads.find((t) => t.id === shown)?.model.split("/")[0] ?? ""}
                  on:voted={(e) => settle(e.detail.key)}
                  on:answered={(e) => settle(e.detail.key)}
                  on:proposal={(e) => void answerProposal(e.detail.session)}
                  on:reviseProposal={() => {
                    omnibar?.focus();
                    toast("Type what to change in the composer.");
                  }}
                  on:edited={(e) => {
                    comp.input = e.detail.text;
                    comp = comp;
                    omnibar?.focus();
                    toast("Loaded into composer. Edit and send.");
                  }}
                  on:forked={() => fork()}
                  on:retry={retryLast}
                  on:compact={compact}
                  on:reply={(e) => void sendReply(e.detail.text)}
                on:rewind={(e) => void rewindTo(e.detail.nth, e.detail.text)}
                on:pickModel={pickAndRetry}
                  on:openSession={(e) => openSession(e.detail.id)}
                />
              </div>
            </div>
            {/if}
            </section>
            {/if}
            {#if splitView}
              <SidePane
                column="split"
                pane={splitPane}
                pages={panePages}
                docs={$paneDocs}
                folder={fileTab ? fileFolder : folder}
                plan={sessionHasInfo ? (meta?.plan ?? null) : null}
                hasInfo={splitView.hasInfo}
                infoCount={familyActive}
                width={$splitWidth}
                minWidth={SPLIT_MIN}
                maxWidth={SPLIT_MAX}
                open={splitShown}
                joined
                pageAsleep={bothPages && liveColumn !== "split"}
                on:wake={() => (liveColumn = "split")}
                on:add={(e) => paneAdd(e.detail.kind, e.detail.url, e.detail.from)}
                on:pick={(e) => pickPane(e.detail.id)}
                on:close={(e) => paneClose(e.detail.id)}
                on:launcher={() => paneNewTab(undefined, "split")}
                on:resize={(e) => resizePane(e.detail.width, "split")}
                on:openFile={(e) => paneOpenFile(e.detail.path, "split")}
                on:navigate={(e) => navigatePage(e.detail.id, e.detail.url)}
                on:error={(e) => toast(e.detail.text, true)}
                on:openTab={(e) => openPage(e.detail.url)}
                on:recover={(e) => recoverPage(e.detail.id)}
                on:resume={(e) => patchTab(e.detail.id, { crashed: undefined })}
                on:attach={(e) => void attachShot(e.detail.id)}
              >
                <svelte:fragment slot="info">
                  <SessionInfo
                    {...infoProps}
                    on:openSession={(e) => openSession(e.detail.id)}
                    on:compact={compact}
                    on:moved={(e) => relocated(e.detail.meta)}
                    on:branchChanged={(e) => branchChanged(e.detail.branch)}
                    on:toggleRemote={(e) => setRemote(e.detail.on)}
                  />
                </svelte:fragment>
              </SidePane>
            {/if}
            <SidePane
              column="main"
              pane={mainPane}
              pages={panePages}
              docs={$paneDocs}
              folder={fileTab ? fileFolder : folder}
              plan={sessionHasInfo ? (meta?.plan ?? null) : null}
              hasInfo={mainView.hasInfo}
              infoCount={familyActive}
              width={activePaneWidth}
              minWidth={paneShowingInfo ? INFO_MIN : PANE_MIN}
              maxWidth={paneShowingInfo ? INFO_MAX : PANE_MAX}
              open={paneShown}
              maximized={paneMax}
              joined={!bareStage}
              handle={!pageStage}
              drawer={isNarrow && !paneMax}
              pageAsleep={bothPages && liveColumn === "split"}
              on:wake={() => (liveColumn = "main")}
              on:reveal={() => togglePane(true)}
              on:add={(e) => paneAdd(e.detail.kind, e.detail.url, e.detail.from)}
              on:pick={(e) => pickPane(e.detail.id)}
              on:close={(e) => paneClose(e.detail.id)}
              on:launcher={() => paneNewTab()}
              on:maximize={() => setPaneMode(paneMax ? "docked" : "maximized")}
              on:dismiss={() => togglePane(false)}
              on:resize={(e) => resizePane(e.detail.width, paneShowingInfo ? "info" : "pane")}
              on:openFile={(e) => paneOpenFile(e.detail.path)}
              on:navigate={(e) => navigatePage(e.detail.id, e.detail.url)}
              on:error={(e) => toast(e.detail.text, true)}
              on:openTab={(e) => openPage(e.detail.url)}
              on:recover={(e) => recoverPage(e.detail.id)}
              on:resume={(e) => patchTab(e.detail.id, { crashed: undefined })}
              on:attach={(e) => void attachShot(e.detail.id)}
            >
              <svelte:fragment slot="info">
                <SessionInfo
                  {...infoProps}
                  on:openSession={(e) => openSession(e.detail.id)}
                  on:compact={compact}
                  on:moved={(e) => relocated(e.detail.meta)}
                  on:branchChanged={(e) => branchChanged(e.detail.branch)}
                  on:toggleRemote={(e) => setRemote(e.detail.on)}
                />
              </svelte:fragment>
            </SidePane>

          </div>
        </div>
      {/if}

      {#if !pageStage && !coverOn && !paneMax && !fileTab}
      <div
        class="composer"
        class:docked={hasSession || coverOn}
        style:--shift="{shift}px"
        bind:clientHeight={dockHeight}
      >
        <Omnibar
          bind:this={omnibar}
          bind:input={comp.input}
          bind:model={comp.model}
          bind:effort={comp.effort}
          bind:permission={$permissionMode}
          {policy}
          bind:attachments={comp.attachments}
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
          hint={proposal ? "Say what to change, or accept the plan above" : ""}
          {project}
          queue={heldRows}
          queuePaused={queueIsPaused}
          on:send={() => void send()}
          on:unhold={(e) => shown && unhold(shown, e.detail.id)}
          on:dropHeld={(e) => shown && dropQueued(shown, e.detail.id)}
          on:moveHeld={(e) => shown && moveQueued(shown, e.detail.id, e.detail.to)}
          on:resumeQueue={() => shown && resumeQueue(shown)}
          on:side={() => void sideTask(false)}
          on:sideHeld={(e) => void sideTask(true, e.detail.id)}
          on:sendHeldNow={(e) => void sendHeldNow(e.detail.id)}
          canSide={tab.kind === "session" && !!tab.sessionId}
          on:stop={stop}
          on:command={(e) => onCommand(e.detail.name)}
          on:unavailable={() => openSettings(remoteOn ? "remote" : "providers")}
          on:folder={(e) => patchTab(tab.id, { cwd: e.detail.path })}
          on:project={(e) => loadProject(e.detail.path ?? tab.cwd ?? folder)}
        />
      </div>
      {/if}
    {/if}
    </main>
  </div>

  <ImageViewer />

  {#if setupOpen}
    <Onboarding startStep={setupStep} server={setupServer} on:close={() => (setupOpen = false)} />
  {/if}

  <div class="toasts" class:chrome={toastsUp} aria-live="polite">
    {#each toastsUp ? $toasts.slice(-1) : $toasts as t (t.id)}
      {#if t.session}
        <button
          class="toast go"
          transition:fade={{ duration: DUR }}
          on:click={() => {
            dismissToast(t.id);
            if (immersive) void setImmersive(false);
            openSession(t.session ?? "");
          }}>{t.text}</button
        >
      {:else}
        <div class="toast" class:err={t.err} class:acts={!!t.action} transition:fade={{ duration: DUR }}>
          <span class="toast-text">{t.text}</span>
          {#if t.action}
            {@const act = t.action}
            <button
              class="toast-act"
              on:click={() => {
                dismissToast(t.id);
                act.run();
              }}>{act.label}</button
            >
          {/if}
        </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .shell {
    position: relative;
    width: 100vw;
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: var(--radius);
    background: var(--bg);
  }
  :global(html.parzi-maximized) .shell {
    border-radius: 0;
  }
  /* The card look is one set of values for all of
     Parzi (theme.css, --surface and --blur); on Home it
     eases as it changes. */
  .on-home :global(:is(.info .card, .pane .card, .reader .card, .ob .box)) {
    transition:
      background var(--dur) ease,
      border-color var(--dur) ease,
      backdrop-filter var(--dur) ease;
  }
  /* Onto or off the wallpaper: the change eases over about the picture's
     fade, so glass turns solid and outlines come in rather than snap. */
  .art-shift :global(:is(.info .card, .pane .card, .reader .card, .ob .box, .tabs .tab, .panel-btn, .info .card .btn)) {
    transition:
      background var(--dur-slow) var(--ease-even),
      border-color var(--dur-slow) var(--ease-even),
      color var(--dur-slow) var(--ease-even),
      backdrop-filter var(--dur-slow) var(--ease-even),
      -webkit-backdrop-filter var(--dur-slow) var(--ease-even),
      transform var(--dur) ease;
  }
  /* On Home the open tab is the composer's glass, blur included;
     elsewhere it is the session card's, which has none. Both have the edge. */
  .on-home :global(.topbar :is(.tabs .tab.active, .tabs .tab:hover)) {
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
  }
  .on-home :global(.topbar .tabs .tab.active) {
    background: var(--surface-float);
  }
  /* Light theme, picture filling the window: Home is a dark scene (the
     theme marks data-scene). Over the picture the theme's colours swap,
     its text colour the ground and its ground the text, so the title bar
     and the line above the composer read as on a dark theme. Cards and the
     composer keep the light theme's own colours: light frosted glass with
     dark text, like light widgets on a dark wallpaper. The open tab and
     toggles that are on are the same light glass. */
  :global(html[data-scene="dark"]) .over-art {
    --bg: var(--scene-bg);
    --text: var(--scene-text);
    --accent: var(--scene-accent);
  }
  :global(html[data-scene="dark"]) .over-art :global(:is(.info .card, .pane .card, .reader .card, .ob .box, .tabs .tab.active, .tabs .tab:hover, .panel-btn.active, .panel-btn:hover)) {
    --bg: var(--scene-text);
    --text: var(--scene-bg);
    --accent: var(--theme-accent);
    color-scheme: light;
  }
  /* The colours made from the pair, made again wherever it changes. */
  :global(html[data-scene="dark"]) .over-art,
  :global(html[data-scene="dark"]) .over-art :global(:is(.info .card, .pane .card, .reader .card, .ob .box, .tabs .tab.active, .tabs .tab:hover, .panel-btn.active, .panel-btn:hover)) {
    --panel: color-mix(in srgb, var(--text) 6%, var(--bg));
    --muted: color-mix(in srgb, var(--text) 78%, var(--bg));
    --line: color-mix(in srgb, var(--text) 12%, var(--bg));
    --faint: color-mix(in srgb, var(--muted) 62%, var(--bg));
    --hover: color-mix(in srgb, var(--text) 6%, transparent);
    --fill: color-mix(in srgb, var(--text) 8%, transparent);
    --selected: color-mix(in srgb, var(--text) 10%, transparent);
    --fill-hover: color-mix(in srgb, var(--text) 14%, transparent);
    --surface: color-mix(in srgb, var(--panel) 52%, transparent);
    --surface-hover: color-mix(in srgb, var(--panel) 30%, transparent);
    --surface-raised: color-mix(in srgb, var(--panel) 72%, transparent);
    --surface-float: color-mix(in srgb, var(--panel) 60%, transparent);
    --edge: color-mix(in srgb, var(--text) 9%, transparent);
    --link: color-mix(in srgb, var(--accent) 70%, var(--text));
    --ok-text: color-mix(in srgb, var(--ok) 40%, var(--text));
    --warn-text: color-mix(in srgb, var(--warn) 35%, var(--text));
    --bad-text: color-mix(in srgb, var(--bad) 62%, var(--text));
    --accent-hover: color-mix(in srgb, var(--accent) 86%, var(--text));
    color: var(--text);
  }
  :global(html[data-scene="dark"]) .over-art {
    color-scheme: dark;
  }
  /* Light glass holds more of its own colour than dark glass: at half
     strength it turns grey over a dimmed picture. */
  :global(html[data-scene="dark"]) .over-art :global(:is(.info .card, .pane .card, .reader .card, .ob .box, .tabs .tab.active, .tabs .tab:hover, .panel-btn.active, .panel-btn:hover)) {
    --surface: color-mix(in srgb, var(--panel) 80%, transparent);
    --surface-hover: color-mix(in srgb, var(--panel) 50%, transparent);
  }
  /* Light theme, text straight on the picture: the full text colour instead
     of grey, with a hairline edge in the page colour, not a glow. */
  :global(html[data-tone="light"]) .over-art :global(.topbar),
  :global(html[data-tone="light"]) .over-art :global(.ob .where) {
    --muted: var(--text);
  }
  :global(html[data-tone="light"]) .over-art :global(.tabs .tab),
  :global(html[data-tone="light"]) .over-art :global(.ob .where) {
    text-shadow: 0 0 1px color-mix(in srgb, var(--bg) 70%, transparent);
  }
  :global(html[data-tone="light"]) .over-art :global(.topbar svg) {
    filter: drop-shadow(0 0 1px color-mix(in srgb, var(--bg) 70%, transparent));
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
    background: var(--surface);
    border: 1px solid var(--edge);
    border-bottom: none;
    border-radius: var(--radius) var(--radius) 0 0;
  }
  .fill.col {
    flex-direction: column;
  }
  .fill.ghost {
    background: none;
  }
  .stagerow {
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
    background: var(--surface);
    border: 1px solid var(--edge);
    border-bottom: none;
    border-radius: var(--radius) var(--radius) 0 0;
    animation: enter var(--dur-slow) var(--ease-out);
    transition: background var(--dur-move) var(--ease-out), border-color var(--dur-move) var(--ease-out), margin var(--dur-move) var(--ease-out);
  }
  /* Home: no card behind the composer, only the pane's own glass on the right. */
  .stage-card.bare {
    background: none;
    border-color: transparent;
    margin-left: 0;
    margin-right: 0;
  }
  /* The pane's tabs in the top bar, one strip per column. */
  .pane-strips {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
  }
  .strip-col {
    position: relative;
    flex: none;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: var(--space);
  }
  .strip-col.main {
    flex: 1;
  }
  /* The divider between the two columns' strips, on the columns' own hairline. */
  .strip-col.beside {
    padding-left: calc(var(--space) * 2);
  }
  .strip-col.beside::before {
    content: "";
    position: absolute;
    left: 0;
    top: 50%;
    width: 1px;
    height: var(--h);
    transform: translateY(-50%);
    background: var(--edge);
  }
  .session.target {
    background: var(--hover);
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
  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  .workarea {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    container-type: inline-size;
  }
  /* Room for the dots beside the thread's column, or none at all. */
  @container (max-width: 860px) {
    .workarea :global(.dot-nav) {
      display: none;
    }
  }

  .stage-corner {
    position: absolute;
    top: var(--space);
    right: var(--space);
    z-index: 6;
    display: flex;
    align-items: center;
    gap: var(--space);
  }
  .corner-btn {
    border-radius: var(--radius-ctl);
  }
  .cover :global(nav),
  .cover :global(header),
  .cover :global(.bar),
  .cover :global(.toolbar),
  .cover :global(.page-bar) {
    anchor-name: --cover-bar;
  }
  /* Room for the corner actions. A bar on the page's tracks already stays clear of them. */
  .cover :global(nav:not(.tracks)),
  .cover :global(header),
  .cover :global(.bar),
  .cover :global(.toolbar) {
    --corner-room: calc(var(--space) * 18);
    padding-right: var(--corner-room);
  }
  /* Out of flow: while one cover fades into another, neither takes space from the other. */
  .cover {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .cover :global(.page) {
    flex: 1;
    min-height: 0;
  }
  .scroll {
    flex: 1;
    overflow-x: hidden;
    overflow-y: auto;
    container-name: thread-scroll;
    container-type: inline-size;
    padding-bottom: calc(var(--dock) + calc(var(--space) * 8));
    user-select: text;
    /* The picture behind a session is blurred already, so cards in the
       thread stay plain glass: frosting them again re-blurs every one on
       every scrolled frame, which halved the frame rate while following. */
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
    transition: width var(--dur-move) var(--ease-out), bottom var(--dur-move) var(--ease-out), transform var(--dur-move) var(--ease-out);
  }

  .composer.docked {
    bottom: 14px;

    width: min(var(--read), calc(100% - 64px - 2 * var(--shift, 0px)));
    transform: translate(calc(-50% - var(--shift, 0px)), 0);
    animation: dock-in var(--dur-move) var(--ease-out);
  }
  @keyframes dock-in {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .composer.docked {
      animation: none;
    }
  }
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 1200;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    pointer-events: none;
  }
  .toast {
    max-width: 360px;
    padding: calc(var(--space) * 2) calc(var(--space) * 4);
    background: var(--surface-raised);
    border: 1px solid var(--edge);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
    box-shadow: var(--shadow-float);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
  }
  .toast.go {
    border-color: color-mix(in srgb, var(--accent) 40%, var(--line));
    cursor: pointer;
    pointer-events: auto;
  }
  .toast.go:hover {
    background: color-mix(in srgb, var(--text) 6%, var(--panel));
  }
  .toast.err {
    border-color: var(--bad);
    color: var(--bad-text);
  }
  .toast.acts {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    pointer-events: auto;
  }
  .toast-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .toast-act {
    flex: none;
    min-height: var(--h-sm);
    padding: var(--space) calc(var(--space) * 3);
    background: var(--hover);
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .toast-act:hover {
    background: var(--selected);
  }
  .toasts.chrome {
    top: 5px;
    right: 150px;
    bottom: auto;
  }
  .toasts.chrome .toast {
    display: flex;
    align-items: center;
    max-width: min(440px, 45vw);
    min-height: var(--h);
    padding: var(--space) calc(var(--space) * 2) var(--space) calc(var(--space) * 3);
    white-space: nowrap;
  }
  .toasts.chrome .toast:not(.acts) {
    padding-right: calc(var(--space) * 3);
  }
</style>
