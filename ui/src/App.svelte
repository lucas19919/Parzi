<script lang="ts">
  import { DUR } from "./lib/motion";
  import { onMount, tick } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import {
    api, brain, deskSync, onBrowser, onBrowserKey, onBrowserOpen, onDesk, onOpenFiles, onResync, onRunEvent,
    type AgentRequest, type ChatEvent, type PageEvent, type Question, type SessionMeta, type UiEvent,
  } from "./lib/api";
  import type { OpenFileDetail, OpenNoteDetail } from "./lib/links";
  import { flushReaderScroll, scrollKey } from "./lib/readerScroll";
  import { deskAnswer, onBrowserAsk } from "./lib/api";
  import { defineActions, describeActions, runAction, type AppAction } from "./lib/actions";
  import { click as clickControl, screen as readScreen, type as typeControl } from "./lib/appScreen";
  import { addPrompt, dropTabPrompts } from "./lib/browserState";
  import { closedTabs, recordFavicon } from "./lib/browserData";
  import { popReopenable, pushClosed } from "./lib/pageRules";
  import TopBar from "./lib/TopBar.svelte";
  import DefaultArt from "./lib/DefaultArt.svelte";
  import Omnibar from "./lib/Omnibar.svelte";
  import PanelHeader from "./lib/PanelHeader.svelte";
  import SessionInfo from "./lib/SessionInfo.svelte";
  import SidePane from "./lib/SidePane.svelte";
  import DotNav from "./lib/DotNav.svelte";
  import { activeHeadingIndex } from "./lib/headings";
  import PaneStrip from "./lib/PaneStrip.svelte";
  import { EMPTY_PANE, INFO_TAB, loadPanes, savePanes, type PaneItem, type PaneState } from "./lib/sidePane";
  import FileReader, { fileDoc as diskDoc, imageDoc, isImagePath } from "./lib/FileReader.svelte";
  import FindBar from "./lib/FindBar.svelte";
  import ImageViewer from "./lib/ImageViewer.svelte";
  import Thread from "./lib/Thread.svelte";
  import PageView from "./lib/PageView.svelte";
  import ManagerView from "./lib/ManagerView.svelte";
  import ArtifactCard from "./lib/widgets/ArtifactCard.svelte";
  import Onboarding from "./lib/Onboarding.svelte";
  import { loadTabs, onboarded, recordVisit, saveTabs, titleVisit } from "./lib/browserData";
  import Settings from "./lib/Settings.svelte";
  import Icon from "./lib/Icon.svelte";
  import { board, ensureBoard, refreshUsage } from "./lib/providerStore";
  import { isRemote, loadRemoteInfo, onRemoteStatus, refreshRemoteBoard, remote, remoteBoard, remoteInfo } from "./lib/remote";
  import { permissionFor } from "./lib/permission";
  import { provideClearSessions } from "./lib/sessions";
  import { applyThemeCss, refreshBackground } from "./lib/theme";
  import { coalesce } from "./lib/threadList";
  import { checkForUpdatesSoon } from "./lib/updateStore";
  import { artifactTab, displayTitle, ensureComposer, hostOf, pageTab, placeTab, rememberModel, sessionTab, toAddress, type ArtifactDoc, type Tab, type TabComposerState } from "./lib/tabs";

  import { sessionMarks, watchActivity, type SessionMark } from "./lib/activity";
  import { splitQuotes } from "./lib/oldQuotes";
  import { toast, toastError, toasts, notify, chime, dismissToast, keyedToast } from "./lib/toast";
  import { freshNotice } from "./lib/notifyPrefs";
  import { effortsFor, nameOf } from "./lib/providerRows";
  import { follower } from "./lib/follow";
  import { draftKey, flushDrafts, loadDrafts, sameDraft, saveDrafts, withDraft } from "./lib/drafts";
  import { flushHeld, heldLabel, loadHeld, MAX_HELD, saveHeld, stillWorking, type HeldItem } from "./lib/held";
  import { echoOf, initialSends, isBusy, isPaused, isWorking, phaseOf, step, tabKey, workingSet, type Effect, type Outcome, type SendEvent, type Sends, type Step } from "./lib/sendState";
  import { covered } from "./lib/overlay";
  import { tooltip } from "./lib/tooltip";
  import type { Approval } from "./lib/live";
  import { addCall, addEvent, addReasoning, addResult, addText, emptyLive, isUnsaved, reconcile, reveal, type Live } from "./lib/liveEvents";
  import { deskRows, type DeskCmd } from "./lib/desk";
  import { attachedPaths } from "./lib/format";

  // Phones are emulated through WebView2's device mode, so only on Windows.
  const phonesWork = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const motion = reduced ? { duration: 0 } : { duration: 200, easing: cubicOut };

  const isDraft = (t: Tab) => t.kind === "session" && !t.sessionId;
  const emptyDraft = (t: Tab) => isDraft(t) && !t.composer?.input?.trim() && !t.composer?.attachments?.length;

  function oneEmptyDraft(list: Tab[]): Tab[] {
    let kept = false;
    return list.filter((t) => {
      if (!emptyDraft(t)) return true;
      if (kept) return false;
      kept = true;
      return true;
    });
  }

  const restored = loadTabs();
  const restoredTabs = restored?.tabs ?? [];
  let tabs: Tab[] = oneEmptyDraft(
    (restoredTabs.length ? restoredTabs : [sessionTab()]).map((t) => {
      const c = ensureComposer((t as Partial<Tab>).composer);
      if (c.model === "auto") c.model = "";
      return { ...t, title: displayTitle((t as Partial<Tab>).title, (t as Partial<Tab>).kind === "page" ? "New page" : "New session"), composer: c };
    }),
  );
  let activeId = restored?.active && tabs.some((t) => t.id === restored.active) ? restored.active : tabs[0].id;
  let threads: SessionMeta[] = [];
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

  let shown: string | null = null;
  let meta: SessionMeta | null = null;
  /** The thread as the store has it; `events` adds the message still on its way. */
  let stored: ChatEvent[] = [];
  let approvals: Approval[] = [];
  let questions: Question[] = [];
  let requests: AgentRequest[] = [];
  /** How a session's last run ended, kept until someone opens it. */
  let unseen: Record<string, SessionMark> = {};
  $: sessionMarks.set(
    Object.fromEntries<SessionMark>([
      ...Object.entries(unseen),
      ...[...working].map((id) => [id, "running"] as const),
      ...[...approvals, ...questions, ...requests].map((x) => [x.session, "waiting"] as const),
    ]),
  );
  let context = { used: 0, limit: 0 };
  let compacting = false;
  let branch = "";

  /** What the running turn on screen sent that the store may not have yet. */
  let live: Live = emptyLive();
  let revealing = 0;

  let model = "";
  let warmed = "";
  let permission = permissionFor("");
  let policy = "";
  // Sending, queueing and stopping, per session (lib/sendState.ts). `act` is
  // the only writer; in functions read `sends` itself, since the values
  // derived here only catch up after the update.
  let sends: Sends = initialSends(loadHeld());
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
  /** The session whose ended turn stays on screen until its saved reply is in. */
  let closing = "";

  function act(ev: SendEvent): Step {
    const r = step(sends, ev, Date.now());
    if (r.state.queue !== sends.queue) saveHeld(r.state.queue);
    if (r.state !== sends) sends = r.state;
    for (const fx of r.effects) perform(fx);
    return r;
  }

  function perform(fx: Effect) {
    if (fx.do === "deliver") void sendHeld(fx.key, fx.item);
    else if (fx.do === "kill") void stopSession(fx.key);
    else if (fx.do === "retry") {
      const { key, tries } = fx;
      setTimeout(() => {
        void api
          .getThread(key)
          .then(([m]) => m.status, () => "active")
          .then((status) => act({ type: "woke", key, tries, status }));
      }, fx.ms);
    }
  }

  function persistDrafts() {
    flushDrafts();
    flushHeld();
    flushReaderScroll();
  }

  let comp: TabComposerState = tabs.find((t) => t.id === activeId)?.composer ?? tabs[0].composer;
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

  let drafts = loadDrafts();

  function fillDraft(t: Tab) {
    const c = t.composer;
    if (t.kind !== "session" || c.input.trim() || c.attachments.length) return;
    const d = drafts[draftKey(t)];
    if (!d) return;
    c.input = d.input;
    c.attachments = [...d.attachments];
  }

  function keepDraft(t: Tab | undefined, d: { input: string; attachments: string[] }) {
    if (t?.kind !== "session") return;
    const key = draftKey(t);
    if (sameDraft(drafts[key], d)) return;
    drafts = withDraft(drafts, key, d);
    saveDrafts(drafts);
  }

  function forgetDraft(t: Tab) {
    keepDraft(t, { input: "", attachments: [] });
  }

  $: keepDraft(
    tabs.find((t) => t.id === compFor && t.composer === comp),
    { input: comp.input, attachments: comp.attachments },
  );

  function hostSessionOf(id: string): string | null {
    let cur = threads.find((t) => t.id === id)?.parent_id ?? null;
    for (let guard = 0; cur && guard < 50; guard++) {
      if (tabs.some((t) => t.kind === "session" && t.sessionId === cur)) return cur;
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

  let infoOpen = true;
  // Home and file tabs keep their own: folded until you open it there.
  let barePaneOpen = false;
  try {
    infoOpen = localStorage.getItem("parzi.info.open") !== "0";
    barePaneOpen = localStorage.getItem("parzi.pane.bare.open") === "1";
  } catch {}
  let infoWidth = 284;
  try {
    const w = parseInt(localStorage.getItem("parzi.info.width") ?? "", 10);
    if (w >= 220 && w <= 520) infoWidth = w;
  } catch {}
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
  let navSeq = 0;
  let deskRev = 0;

  $: tab = tabs.find((t) => t.id === activeId) ?? tabs[0];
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
  $: tabsKey = JSON.stringify([activeId, tabs.map((t) => [t.id, t.kind, t.title, t.url ?? "", t.sessionId ?? "", t.owner ?? "", t.group ?? "", t.cwd ?? "", t.filePath ?? ""])]);
  let lastTabsKey = "";
  $: if (tabsKey !== lastTabsKey) {
    lastTabsKey = tabsKey;
    syncDesk(tabs, activeId);
    saveTabs(tabs, activeId);
  }
  $: pageVisible = tab.kind === "page";
  $: toastsUp = pageVisible && !immersive;
  const LAST_PAGE = "parzi.lastPage";
  let lastPageVisible: boolean | null = null;
  $: if (pageVisible !== lastPageVisible) {
    lastPageVisible = pageVisible;
    if (!pageVisible) api.browserHide().catch(() => {});
    if (!pageVisible && immersive) void setImmersive(false);
  }

  const refreshThreads = coalesce(async () => {
    threads = await api.listThreads().catch(() => threads);
    noteThreads(threads);
  }, 100);

  function noteThreads(list: { id: string; status: string }[]) {
    act({ type: "seen", list: list.map(({ id, status }) => ({ id, status })) });
  }

  function patchTab(id: string, patch: Partial<Tab>) {
    tabs = tabs.map((t) => (t.id === id ? { ...t, ...patch } : t));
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
  $: coverOn = cover !== null && tab.kind === "session" && activeId === coverFor;
  // Home with its side pane open is a card like a session: the picture dims behind it.
  $: showWallpaper = tab.kind === "session" && !hasSession && !coverOn && !paneShown;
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
    const home = tabs.find((t) => t.kind === "session" && !t.sessionId);
    if (home) return home.id;
    const any = tabs.find((t) => t.kind === "session");
    if (any) return any.id;
    const draft = sessionTab();
    draft.composer = ensureComposer(draft.composer);
    tabs = [...tabs, draft];
    return draft.id;
  }

  function showCover(kind: "settings" | "sessions") {
    const id = sessionHost();
    cover = kind;
    coverFor = id;
    if (activeId !== id) selectTab(id);
  }

  function reopenClosed() {
    // Sessions of another machine ("r:", "m:" ids) are not in this list, so they are taken as still there.
    const exists = (id: string) => /^[a-z]:/.test(id) || threads.some((t) => t.id === id);
    const [last, rest] = popReopenable($closedTabs, exists);
    closedTabs.set(rest);
    if (!last) return;
    if (last.sessionId) openSession(last.sessionId);
    else openPage(last.url);
  }

  $: sessionProject = (hasSession ? meta?.project : "") || sideMeta?.project || project?.slug || "";
  $: projectTitle = project && project.slug.toLowerCase() === sessionProject.toLowerCase() ? project.title : "";
  // Browser tabs get the standalone info column on their own: there is not always a
  // session behind a page, so the column shows the current context instead
  // of waiting for one.
  $: pageOwner = tab.kind === "page" ? (tab.owner ?? tab.group ?? null) : null;
  $: pageOwnerMeta = pageOwner ? (threads.find((t) => t.id === pageOwner) ?? null) : null;
  $: pageInfoShown = tab.kind === "page" && infoOpen && innerWidth >= 900;
  $: sideId = pageOwner ?? shown ?? "";
  $: sideMeta = pageOwnerMeta ?? meta;

  // One right-hand panel per tab: browser pages, project files, opened
  // files and the plan. Sessions, Home and an open file each have one; only
  // a session has the pinned Session info overview.
  let panes: Record<string, PaneState> = loadPanes();
  let paneDocs: Record<string, ArtifactDoc> = {};
  let paneLoading = new Set<string>();
  let paneWidth = 520;
  try {
    const w = parseInt(localStorage.getItem("parzi.pane.width") ?? "", 10);
    if (w >= 300 && w <= 960) paneWidth = w;
  } catch {}
  $: stripTabs = tabs.filter((t) => !t.pane);
  // An open file reads like a session with the composer away: the same card, the same pane.
  $: fileTab = tab.kind === "artifact" && !!tab.file && !!tab.doc;
  $: fileFolder = fileTab ? (threads.find((t) => t.id === tab.group)?.cwd ?? tab.cwd ?? (tab.filePath ?? "").replace(/[\\/][^\\/]*$/, "")) : "";
  $: paneHere = tab.kind === "session" || fileTab;
  // Home with the pane folded: no card, only the composer on the picture.
  $: bareStage = tab.kind === "session" && !sessionHasInfo && !paneShown;
  $: paneKey = paneHere ? tab.id : "";
  $: sessionHasInfo = tab.kind === "session" && (hasSession || coverOn);
  $: pane = panes[paneKey] ?? EMPTY_PANE;
  $: panePages = tabs.filter((t) => t.pane && t.group === paneKey);
  $: paneActive = pane.active === INFO_TAB ? null : (pane.items.find((i) => i.id === pane.active) ?? null);
  $: paneShowingInfo = sessionHasInfo && pane.active === INFO_TAB;
  // A pane filling the window is open whatever the folded state says.
  $: paneShown = paneHere && (!!pane.max || ((pane.open || (sessionHasInfo ? infoOpen : barePaneOpen)) && innerWidth >= 900));
  $: paneMax = !!pane.max && paneShown && !paneShowingInfo;
  $: infoShown = paneShown && paneShowingInfo;
  $: activePaneWidth = paneShowingInfo ? infoWidth : paneWidth;
  // The pane's left edge, from the window's right: its width, the card's border and margin.
  $: paneSpan = activePaneWidth + 1 + 8;
  $: shift = Math.round(((pageInfoShown ? infoWidth + 8 : 0) + (paneShown ? activePaneWidth : 0)) / 2);
  $: savePanes(Object.fromEntries(Object.entries(panes).filter(([k, v]) => v.items.length && tabs.some((t) => t.id === k))));
  $: if (paneActive?.kind === "file" && paneActive.path && !paneDocs[paneActive.id]) void loadPaneDoc(paneActive);
  // The file in front of this tab's side pane goes with each message, as a
  // chip in the composer; its x leaves it out until another file comes up.
  let contextOff = "";
  $: viewedFile = paneShown && paneActive?.kind === "file" && paneActive.path && !paneActive.note ? paneActive.path : "";
  $: contextFile = viewedFile && viewedFile !== contextOff && !comp.attachments.includes(viewedFile) ? viewedFile : "";
  // The pane's page leaves the screen with its PageView; the native view must go too.
  $: paneShowsPage = paneShown && paneActive?.kind === "browser";
  let lastPaneShows = false;
  $: if (paneShowsPage !== lastPaneShows) {
    lastPaneShows = paneShowsPage;
    if (!paneShowsPage && !pageVisible) api.browserHide().catch(() => {});
  }

  function setPanelOpen(open: boolean) {
    if (!open && (pane.max || pane.open)) setPane(paneKey, { ...pane, max: false, open: false });
    const bare = paneHere && !sessionHasInfo;
    if (bare) barePaneOpen = open;
    else infoOpen = open;
    try {
      localStorage.setItem(bare ? "parzi.pane.bare.open" : "parzi.info.open", open ? "1" : "0");
    } catch {}
    if (open && innerWidth < 900) toast("Widen the window to see the side pane");
  }

  function togglePanel() {
    setPanelOpen(!(paneShown || pageInfoShown));
  }

  /** Ctrl+B: open or jump to the workspace (its first tab, or a New tab); close if already there. */
  function togglePane(open?: boolean) {
    if (!paneHere) return;
    if (open === true) {
      setPanelOpen(true);
      if (paneShowingInfo || !pane.items.length) paneFront();
      return;
    }
    if (open === false) {
      setPanelOpen(false);
      return;
    }
    if (!paneShown) {
      setPanelOpen(true);
      if (pane.active === INFO_TAB) paneFront();
    } else if (paneShowingInfo) {
      paneFront();
    } else {
      setPanelOpen(false);
    }
  }

  /** Folding a full pane back leaves it open beside the composer. */
  function setPaneMax(on: boolean) {
    if (paneKey) setPane(paneKey, { ...pane, max: on, open: on ? pane.open : true });
  }

  function setPane(key: string, next: PaneState) {
    if (!next.items.length && (next.max || next.open)) next = { ...next, max: false, open: false };
    if (key) panes = { ...panes, [key]: next };
  }

  /** Brings the pane's first tab to the front, or a New tab when it has none. */
  function paneFront() {
    if (pane.items.length) setPane(paneKey, { ...pane, active: pane.items[0].id });
    else paneNewTab();
  }

  /** A New tab in the side pane: it becomes a page, the files list or the
   *  plan when you pick. An untouched one is reused, not stacked. */
  function paneNewTab() {
    const key = paneKey;
    if (!key) return;
    const blank = pane.items.find((i) => i.kind === "new");
    const item: PaneItem = blank ?? { id: `new-${Date.now().toString(36)}`, kind: "new" };
    setPane(key, { items: blank ? pane.items : [...pane.items, item], active: item.id });
  }

  /** Opens a page, the files list or the plan in the pane; picked from a New
   *  tab (from), it takes that tab's place. */
  function paneAdd(kind: "browser" | "files" | "plan", url = "", from = "") {
    const key = paneKey;
    if (!key) return;
    const filling = !!from && pane.items.some((i) => i.id === from);
    const place = (item: PaneItem) => (filling ? pane.items.map((i) => (i.id === from ? item : i)) : [...pane.items, item]);
    if (kind === "files" || kind === "plan") {
      const have = pane.items.find((i) => i.kind === kind);
      if (have) {
        // There is one already: go to it, and the New tab is no longer needed.
        setPane(key, { items: filling ? pane.items.filter((i) => i.id !== from) : pane.items, active: have.id });
        return;
      }
      const item: PaneItem = { id: `${kind}-${Date.now().toString(36)}`, kind };
      setPane(key, { items: place(item), active: item.id });
      return;
    }
    const t: Tab = { ...pageTab(url, undefined, null, key), pane: true };
    t.composer = ensureComposer(t.composer);
    tabs = [...tabs, t];
    setPane(key, { items: place({ id: t.id, kind: "browser" }), active: t.id });
  }

  /** A page in the side pane of tab `key`, made its front tab; one already
   *  there with the same id (or address) is reused. */
  function panePage(key: string, url: string, id?: string, owner: string | null = null): string {
    const at = panes[key] ?? EMPTY_PANE;
    const existing = tabs.find((t) => t.pane && t.group === key && (id ? t.id === id : t.url === url));
    if (existing && url && existing.url !== url) patchTab(existing.id, { url, title: hostOf(url) });
    let pid = existing?.id ?? "";
    if (!existing) {
      const t: Tab = { ...pageTab(url, id, owner, key), pane: true };
      t.composer = ensureComposer(t.composer);
      tabs = [...tabs, t];
      pid = t.id;
    }
    const items = at.items.some((i) => i.id === pid) ? at.items : [...at.items, { id: pid, kind: "browser" as const }];
    setPane(key, { items, active: pid });
    return pid;
  }

  function paneClose(id: string) {
    const at = pane.items.findIndex((i) => i.id === id);
    const item = pane.items[at];
    if (!item) return;
    if (item.kind === "browser") {
      api.browserClose(id).catch(() => {});
      dropTabPrompts(id);
      tabs = tabs.filter((t) => t.id !== id);
    }
    if (item.kind === "file") {
      const { [id]: _, ...rest } = paneDocs;
      paneDocs = rest;
    }
    const items = pane.items.filter((i) => i.id !== id);
    const fallback = items[Math.min(at, items.length - 1)]?.id ?? (sessionHasInfo ? INFO_TAB : "");
    const active = pane.active === id ? fallback : pane.active;
    setPane(paneKey, { items, active });
  }

  async function paneOpenFile(path: string) {
    const key = paneKey;
    const id = `file:${path}`;
    const items = pane.items.some((i) => i.id === id) ? pane.items : [...pane.items, { id, kind: "file" as const, path }];
    setPane(key, { items, active: id });
  }

  /** A file or note shown as a tab in the session's browser side bar; false
   *  when there is no session pane to show it in. */
  function paneShowDoc(doc: ArtifactDoc, path: string, note = false): boolean {
    const key = paneKey;
    if (!key || !sessionHasInfo) return false;
    paneFile(key, doc, path, note);
    setPanelOpen(true);
    return true;
  }

  /** A file or note in a tab's side pane, in front unless `front` is false
   *  and something else is; `max` fills the window with it. */
  function paneFile(key: string, doc: ArtifactDoc, path: string, note: boolean, opts: { front?: boolean; max?: boolean } = {}) {
    const id = `file:${path}`;
    const old = paneDocs[id];
    paneDocs = { ...paneDocs, [id]: old && old.content !== doc.content ? { ...doc, version: old.version + 1 } : (old ?? doc) };
    const at = panes[key] ?? EMPTY_PANE;
    const items = at.items.some((i) => i.id === id) ? at.items : [...at.items, { id, kind: "file" as const, path, note }];
    const active = opts.front === false && at.items.length ? at.active : id;
    setPane(key, { items, active, max: opts.max ?? at.max });
  }

  /** A file opened on its own: a session tab whose side pane fills the
   *  window with it. Folding the pane back gives the composer beside it. */
  function openFileSession(doc: ArtifactDoc, path: string, note = false) {
    const id = `file:${path}`;
    const host = tabs.find((t) => t.kind === "session" && !t.sessionId && t.filePath === path && panes[t.id]?.items.some((i) => i.id === id));
    if (host) {
      paneFile(host.id, doc, path, note, { max: true });
      selectTab(host.id);
      return;
    }
    const t: Tab = { ...sessionTab(null, doc.title), filePath: path, cwd: folder || recentFolder() };
    t.composer = ensureComposer(t.composer);
    tabs = placeTab(tabs, t, activeId, null);
    paneFile(t.id, doc, path, note, { max: true });
    selectTab(t.id);
  }

  async function loadPaneDoc(item: PaneItem) {
    if (!item.path || paneLoading.has(item.id)) return;
    paneLoading.add(item.id);
    const doc = await readDoc(item.path, !!item.note).catch(() => null);
    paneLoading.delete(item.id);
    if (doc) paneDocs = { ...paneDocs, [item.id]: doc };
    else {
      toast(`Couldn't open ${item.path.split(/[\\/]/).pop()}`, true);
      paneClose(item.id);
    }
  }

  /** A picture of the pane's page, attached to the message being written. */
  async function attachShot(id: string) {
    try {
      const shot = await api.browserSnapshot(id);
      const b64 = shot.split(",", 2)[1] ?? "";
      if (!b64) throw new Error("no picture");
      const host = hostOf(tabs.find((t) => t.id === id)?.url ?? "") || "page";
      const path = await api.stageImage(`${host}.jpg`, b64);
      comp.attachments = [...comp.attachments, path];
      comp = comp;
      omnibar?.focus();
    } catch (e) {
      toast(`Couldn't take a screenshot: ${e}`, true);
    }
  }

  function resizePane(e: { detail: { width: number } }) {
    if (paneShowingInfo) {
      resizeInfo(e);
      return;
    }
    paneWidth = Math.min(960, Math.max(300, Math.round(e.detail.width)));
    try {
      localStorage.setItem("parzi.pane.width", String(paneWidth));
    } catch {}
  }

  /** The top strip leaves pane pages out, so its places map back to the full list. */
  function moveStripTab(id: string, to: number) {
    const target = stripTabs[to];
    moveTab(id, target ? tabs.findIndex((t) => t.id === target.id) : tabs.length);
  }

  /** Ctrl+J: open or jump to Session info; close if already viewing it. */
  function toggleInfo(open?: boolean) {
    if (tab.kind === "page") {
      setPanelOpen(open ?? !pageInfoShown);
      return;
    }
    if (!sessionHasInfo) {
      togglePane(open);
      return;
    }
    if (open === true) {
      setPanelOpen(true);
      if (sessionHasInfo) setPane(paneKey, { ...pane, active: INFO_TAB });
      return;
    }
    if (open === false) {
      setPanelOpen(false);
      return;
    }
    if (!paneShown) {
      setPanelOpen(true);
      if (sessionHasInfo) setPane(paneKey, { ...pane, active: INFO_TAB });
    } else if (sessionHasInfo && !paneShowingInfo) {
      setPane(paneKey, { ...pane, active: INFO_TAB });
    } else {
      setPanelOpen(false);
    }
  }

  function resizeInfo(e: { detail: { width: number } }) {
    infoWidth = Math.min(520, Math.max(220, Math.round(e.detail.width)));
    try {
      localStorage.setItem("parzi.info.width", String(infoWidth));
    } catch {}
  }

  async function renamed(id: string) {
    await refreshThreads();
    const t = threads.find((x) => x.id === id);
    if (!t?.title) return;
    tabs = tabs.map((x) => (x.sessionId === id && x.title !== t.title ? { ...x, title: t.title } : x));
    if (meta?.id === id) meta = { ...meta, title: t.title };
  }

  async function moved(id: string) {
    await refreshThreads();
    const t = threads.find((x) => x.id === id);
    if (t && meta?.id === id) meta = { ...meta, cwd: t.cwd, project: t.project };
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

  function clearLive() {
    cancelAnimationFrame(revealing);
    revealing = 0;
    revealAt = 0;
    live = emptyLive();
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

  function showDraft() {
    navSeq++;
    shown = null;
    meta = null;
    stored = [];
    context = { used: 0, limit: 0 };
    clearLive();
  }

  $: warm(model.split("/")[0]);
  $: warm(meta?.model.split("/")[0] ?? "");

  function warm(provider: string) {
    if (!provider || provider === "auto" || provider === warmed) return;
    warmed = provider;
    void api.warmAgent(provider).catch(() => {});
  }

  // Keep recently opened threads warm in memory so switching sessions is
  // instant without fading out or jumping; the fresh disk read reconciles
  // quietly right behind it.
  const THREAD_CACHE_MAX = 24;
  const threadCache = new Map<string, { meta: SessionMeta; events: ChatEvent[] }>();
  function cacheThread(id: string, m: SessionMeta, ev: ChatEvent[]) {
    if (!id) return;
    threadCache.delete(id);
    // Only what the store has: a reply being written is live, not kept.
    threadCache.set(id, { meta: m, events: ev.filter((e) => !isUnsaved(e)) });
    while (threadCache.size > THREAD_CACHE_MAX) {
      const oldest = threadCache.keys().next().value;
      if (oldest) threadCache.delete(oldest);
      else break;
    }
  }
  function dropCachedThread(id: string) {
    threadCache.delete(id);
  }
  function eventsDiffer(a: ChatEvent[], b: ChatEvent[]): boolean {
    if (a.length !== b.length) return true;
    if (!a.length) return false;
    const la = a[a.length - 1];
    const lb = b[b.length - 1];
    return la.kind !== lb.kind || JSON.stringify(la) !== JSON.stringify(lb);
  }

  async function showSession(id: string) {
    const my = ++navSeq;
    // The tab this load is for: switching to a page tab doesn't bump navSeq,
    // so a late reply must also check the tab is still the one in front.
    const at = activeId;
    const targetTab = tabs.find((t) => t.id === at);
    shown = id;
    if (unseen[id]) unseen = Object.fromEntries(Object.entries(unseen).filter(([k]) => k !== id));
    clearLive();
    const cached = threadCache.get(id);
    if (cached) {
      meta = cached.meta;
      showStored(id, cached.events);
      context = { used: cached.meta.context_tokens ?? 0, limit: cached.meta.context_limit ?? 0 };
      if (targetTab && targetTab.sessionId === id && cached.meta.model) {
        targetTab.composer.model = cached.meta.model;
        comp = comp;
      }
      noteThreads([cached.meta]);
      if (targetTab && targetTab.sessionId === id && cached.meta.title) {
        patchTab(targetTab.id, { title: cached.meta.title });
      }
      void scrollToBottom();
    } else {
      meta = null;
      showStored(id, []);
      context = { used: 0, limit: 0 };
    }
    try {
      const [m, ev] = await api.getThread(id);
      if (my !== navSeq || activeId !== at) return;
      const changed = !cached || eventsDiffer(cached.events, ev);
      cacheThread(id, m, ev);
      meta = m;
      if (changed) showStored(id, ev);
      context = { used: m.context_tokens ?? 0, limit: m.context_limit ?? 0 };
      const currentTab = tabs.find((t) => t.id === at);
      if (currentTab && currentTab.sessionId === id && m.model) {
        currentTab.composer.model = m.model;
        comp = comp;
      }
      noteThreads([m]);
      if (currentTab && currentTab.sessionId === id && m.title) {
        patchTab(currentTab.id, { title: m.title });
      }
      if (changed) await scrollToBottom();
    } catch (e) {
      if (my === navSeq) toastError(e);
    }
  }

  // A message just sent stays on screen until the store has it. The run
  // records it when it starts, which can come after the first reload (an agent
  // still starting, a queued run); without this the bubble vanished and only
  // "Thinking" showed.
  const usersIn = (ev: ChatEvent[]) => ev.filter((e) => e.kind === "user").length;
  function showStored(id: string, ev: ChatEvent[]) {
    // A read while a turn runs: what it saved leaves the live turn, and the
    // reply it was writing (the store does not have it yet) carries on live.
    const r = reconcile(ev, id === shown ? live : emptyLive());
    act({ type: "stored", key: id, users: usersIn(r.stored) });
    stored = r.stored;
    if (id === shown) {
      live = r.live;
      if (live.pending && !revealing) revealing = requestAnimationFrame(revealLive);
    }
  }
  /** User messages the store had for a session when last read. */
  function usersOf(id: string): number {
    if (id === shown) return usersIn(stored);
    return usersIn(threadCache.get(id)?.events ?? []);
  }

  async function reload(swap?: () => void) {
    if (!shown) return swap?.();
    const id = shown;
    const my = navSeq;
    let got: [SessionMeta, ChatEvent[]];
    try {
      got = await api.getThread(id);
    } catch (e) {
      if (my === navSeq && shown === id) toastError(e);
      return swap?.();
    }
    const [m, ev] = got;
    if (my !== navSeq || shown !== id) return;
    cacheThread(id, m, ev);
    meta = m;
    showStored(id, ev);
    swap?.();
    context = { used: m.context_tokens ?? context.used, limit: m.context_limit ?? context.limit };
  }

  async function setImmersive(on: boolean) {
    if (immersive === on) return;
    immersive = on;
    document.documentElement.classList.toggle("parzi-maximized", on);
    await api.windowFullscreen(on).catch(() => {});
  }

  function selectTab(id: string) {
    const next = tabs.find((t) => t.id === id);
    if (!next) return;
    // A pane page shows in its session tab's side pane, not as a tab of its own.
    if (next.pane && next.group && tabs.some((t) => t.id === next.group)) {
      const key = next.group;
      const at = panes[key] ?? EMPTY_PANE;
      const items = at.items.some((i) => i.id === id) ? at.items : [...at.items, { id, kind: "browser" as const }];
      setPane(key, { items, active: id });
      togglePane(true);
      if (activeId !== key) selectTab(key);
      return;
    }
    if (cover && id !== coverFor) clearCover();
    activeId = id;
    if (next.kind === "session") {
      if (next.sessionId) void showSession(next.sessionId);
      else showDraft();
    }
    if (next.kind === "page") {
      try {
        localStorage.setItem(LAST_PAGE, id);
      } catch {}
    }
  }

  function addTab(t: Tab) {
    t.composer = ensureComposer(t.composer);
    tabs = [...tabs, t];
    selectTab(t.id);
  }

  function moveTab(id: string, to: number) {
    const strip = [...tabs];
    const from = strip.findIndex((t) => t.id === id);
    if (from < 0 || from === to) return;
    const [moved] = strip.splice(from, 1);
    strip.splice(Math.max(0, Math.min(to, strip.length)), 0, moved);
    tabs = strip;
  }

  function closeTab(id: string) {
    const idx = tabs.findIndex((t) => t.id === id);
    if (idx < 0) return;
    const closed = tabs[idx];
    // A page in a side pane leaves its pane too (an agent closing its page).
    if (closed.pane && closed.group && panes[closed.group]) {
      const at = panes[closed.group];
      const items = at.items.filter((i) => i.id !== id);
      const active = at.active === id ? (items[items.length - 1]?.id ?? INFO_TAB) : at.active;
      setPane(closed.group, { items, active });
    }
    const under = closed.kind === "page" ? (closed.owner ?? closed.group ?? null) : null;
    const doomed = new Set([id]);
    const closingSession = closed.kind === "session" ? closed.sessionId : null;
    for (const t of tabs) {
      if (t.kind === "page" && t.owner && closingSession && t.owner === closingSession) doomed.add(t.id);
      if (t.pane && t.group === id) doomed.add(t.id);
    }
    if (panes[id]) {
      const { [id]: _, ...rest } = panes;
      panes = rest;
    }
    for (const dead of doomed) {
      const t = tabs.find((x) => x.id === dead);
      if (t?.kind === "page") {
        api.browserClose(dead).catch(() => {});
        dropTabPrompts(dead);
        const url = t.url;
        if (url) closedTabs.update((list) => pushClosed(list, { url, title: t.title, at: Date.now() }));
      }
    }
    // Pushed last, so the tab the person closed is the first one Ctrl+Shift+T brings back.
    if (closed.kind === "session" && closed.sessionId) {
      const sessionId = closed.sessionId;
      closedTabs.update((list) => pushClosed(list, { url: "", title: closed.title, at: Date.now(), sessionId }));
    }
    const kept = tabs.filter((t) => !doomed.has(t.id));
    if (!kept.length) {
      const fresh = sessionTab();
      tabs = [fresh];
      selectTab(tabs[0].id);
      return;
    }
    tabs = kept;
    if (!doomed.has(activeId)) return;
    const home = under ? kept.find((t) => t.kind === "session" && t.sessionId === under) : undefined;
    if (home) {
      selectTab(home.id);
      return;
    }
    if (closed.kind === "artifact" && closed.group) {
      const g = closed.group as string;
      const parent = kept.find((t) => t.id === g) ?? kept.find((t) => t.kind === "session" && t.sessionId === g);
      if (parent) {
        selectTab(parent.id);
        return;
      }
    }
    selectTab(kept[Math.max(0, Math.min(idx, kept.length - 1))].id);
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
    tabs = placeTab(tabs, draft, activeId);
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
    const host = owner ? tabs.find((t) => t.kind === "session" && t.sessionId === owner && !t.pane) : paneHere ? tab : undefined;
    if (host) {
      panePage(host.id, url, id, owner ?? null);
      if (!background && host.id !== activeId) selectTab(host.id);
      if (!background || host.id === activeId) void tick().then(() => setPanelOpen(true));
      return;
    }
    if (!background && coverOn) clearCover();
    const at = owner ?? group;
    const existing = tabs.find((t) => (id ? t.id === id : t.kind === "page" && t.url === url && (t.owner ?? t.group ?? null) === at));
    if (existing) {
      if (url && existing.url !== url) patchTab(existing.id, { url, title: hostOf(url) });
      if (owner !== undefined && existing.owner !== owner) patchTab(existing.id, { owner: owner ?? null });
      if (!background) selectTab(existing.id);
      return;
    }
    const t = pageTab(url, id, owner ?? null, owner ? null : group);
    t.composer = ensureComposer(t.composer);
    tabs = placeTab(tabs, t, activeId, at);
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
      tabs.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id) && (t.group ?? null) === at) ??
      (at === null ? tabs.find((t) => t.kind === "artifact" && sameDocId(t.doc?.id, doc.id)) : undefined);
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
    tabs = placeTab(tabs, t, activeId, at);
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
    const pending = tabs.filter((t) => t.kind === "artifact" && t.file && t.filePath && !t.doc);
    for (const t of pending) {
      const path = t.filePath!;
      const doc = await readDoc(path, !ABS_PATH.test(path));
      if (!tabs.some((x) => x.id === t.id)) continue;
      if (!doc) {
        closeTab(t.id);
        continue;
      }
      // A file tab from before files opened as sessions becomes one, in place.
      const host: Tab = { ...sessionTab(null, doc.title), id: t.id, filePath: path, cwd: t.cwd ?? recentFolder(), composer: ensureComposer(t.composer) };
      tabs = tabs.map((x) => (x.id === t.id ? host : x));
      paneFile(t.id, doc, path, !ABS_PATH.test(path), { max: true });
    }
  }

  function updateDocContent(tabId: string, docId: string, content: string) {
    const t = tabs.find((x) => x.id === tabId);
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
    const host = tabs.find((t) => t.kind === "session" && !t.pane && t.sessionId === session);
    if (host) {
      paneFile(host.id, doc, path, note);
      if (host.id === activeId) setPanelOpen(true);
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
    tabs = placeTab(tabs, t, opener);
    if (!owner) selectTab(t.id);
    api.browserPrepare(t.id, url, owner).catch(() => {});
  }

  function pageById(id: string): Tab | null {
    return tabs.find((t) => t.id === id) ?? null;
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
    if (e.fullscreen !== undefined && e.tab === activeId) void setImmersive(e.fullscreen);
  }

  function openSession(id: string) {
    const existing = tabs.find((t) => t.sessionId === id);
    if (existing) {
      selectTab(existing.id);
      return;
    }
    const title = displayTitle(threads.find((t) => t.id === id)?.title, "Session");
    const host = hostSessionOf(id);
    if (host) {
      const t = { ...sessionTab(id, title), group: host };
      t.composer = ensureComposer(t.composer);
      tabs = placeTab(tabs, t, activeId, host);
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

  /** The Environment card moved the session to another folder or project. */
  function relocated(m: SessionMeta) {
    if (m.id === shown) void reload();
    void refreshThreads();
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

  /** Answers the session's proposed plan; false when that failed. */
  async function settleProposal(session: string, accept: boolean): Promise<boolean> {
    try {
      const m = await api.answerPlanProposal(session, accept);
      if (meta?.id === session) meta = m;
      threads = threads.map((t) => (t.id === session ? { ...t, proposal: null } : t));
      return true;
    } catch (e) {
      toastError(e);
      return false;
    }
  }

  /** Accept on a proposed plan: the answer goes to the agent as the
   *  person's next message (its turn ended when it proposed), from the tab
   *  it was given in, and whatever they were typing stays in the composer. */
  let accepting = "";
  async function answerProposal(session: string) {
    const target = tab;
    if (target.sessionId !== session || accepting === session) return;
    accepting = session;
    try {
      if (await settleProposal(session, true)) await sendText(target, "Use this plan.");
    } finally {
      accepting = "";
    }
  }

  /** Sends given words (and files) from a tab as the next message, leaving
   *  the draft in its composer as it is. */
  function sendText(target: Tab, text: string, files: string[] = [], resend = false) {
    return send({ target, text, files, resend });
  }

  /** Sends the composer's draft, or given words from a tab (sendText). With
   *  `resend`, the words are the session's last message, already in the
   *  thread: the engine sends it again without recording it twice. */
  async function send(given?: { target: Tab; text: string; files: string[]; resend?: boolean }) {
    const target = given?.target ?? tab;
    target.composer = ensureComposer(target.composer);
    const draft = target.composer;
    const prompt = (given ? given.text : draft.input).trim();
    if (!prompt) return;
    /** Empties the composer, when it was the draft that went. */
    const clearDraft = () => {
      if (given) return;
      draft.input = "";
      draft.attachments = [];
      comp = comp;
    };
    if (!draft.model) {
      toast("Pick a model first");
      omnibar?.openModels();
      return;
    }
    // Words sent while a plan waits answer it: the card goes, the words go
    // to the agent as usual. Read from the session itself, not from what
    // the window last drew.
    const plans = target.sessionId && metaOf(target.sessionId)?.proposal?.items?.length ? target.sessionId : "";
    if (plans && !(await settleProposal(plans, false))) return;
    const files = given ? given.files : [...draft.attachments];
    if (!given && contextFile && target.id === activeId) files.push(contextFile);
    const place = placeOf(target);
    const agentOf = (model: string) => model.split("/")[0];
    const sessionModel = threads.find((t) => t.id === target.sessionId)?.model ?? "";
    // Another agent takes the same thread over (parzi-runtime route): the
    // session and its history stay, the new agent is handed the conversation.
    const otherAgent = !!sessionModel && !!draft.model && agentOf(sessionModel) !== agentOf(draft.model);
    const fresh = !target.sessionId;
    const where = place.cwd;
    const key = target.sessionId ?? tabKey(target.id);
    const item = { tab: target.id, text: prompt, files, model: draft.model, effort: draft.effort, mode: permission, cwd: where, remote: place.remote };
    if (isBusy(sends, key)) {
      // A new tab's first message is still on its way: there is nothing to queue behind yet.
      if (fresh) return;
      if (!act({ type: "hold", key, item }).ok) {
        toast(`The queue holds ${MAX_HELD} messages`);
        return;
      }
      clearDraft();
      return;
    }
    const wasDraft = threads.find((t) => t.id === target.sessionId)?.status === "draft";
    if (target.sessionId && otherAgent && !wasDraft) toast(`${nameOf(agentOf(draft.model))} takes over this thread, with the conversation so far`);
    const resend = !!given?.resend && !fresh;
    // A resend adds no message to the thread, so nothing waits for one.
    act({ type: "begin", key, text: prompt, users: fresh ? 0 : usersOf(key) - (resend ? 1 : 0) });
    if (!given) forgetDraft(target);
    clearDraft();
    void scrollToBottom(true);
    try {
      if (resend && target.sessionId) {
        await api.resendLast({
          sessionId: target.sessionId,
          model: draft.model,
          cwd: where,
          effort: draft.effort,
          attachments: files,
          mode: permission,
        });
      }
      const sid = resend && target.sessionId ? target.sessionId : await api.sendMessage({
        sessionId: fresh ? null : target.sessionId,
        model: draft.model,
        prompt,
        cwd: where,
        effort: draft.effort,
        attachments: files,
        mode: permission,
        remote: place.remote,
        worktree: !target.sessionId && !place.remote ? draft.worktree : undefined,
      });
      act({ type: "started", key, sid });
      rememberModel(draft.model, draft.effort);
      if (fresh) patchTab(target.id, { sessionId: sid, title: (prompt || "New session").slice(0, 40) });
      else if (sid !== target.sessionId) patchTab(target.id, { sessionId: sid });
      if (activeId === target.id) {
        shown = sid;
        await reload();
      }
      void refreshThreads();
    } catch (e) {
      // The engine is still letting go of the last run: the message waits in the queue.
      const still = !fresh && stillWorking(e);
      if (act({ type: "failed", key, item: still ? item : undefined, stillWorking: still }).ok && still) {
        console.info("queue: still working; the message stays queued", { session: key });
        return;
      }
      // What failed goes back to the composer, unless the person is
      // already typing something else there.
      if (!draft.input.trim() && !draft.attachments.length) {
        draft.input = prompt;
        draft.attachments = files;
        comp = comp;
      }
      if (still) toast(`The queue holds ${MAX_HELD} messages`);
      else toastError(e);
    }
  }

  /** What the window knows of a session: the one on screen, or the list's. */
  function metaOf(sid: string): SessionMeta | null {
    return (meta?.id === sid ? meta : threads.find((x) => x.id === sid)) ?? null;
  }

  /** Where a message from this tab runs: the remote or this PC, and in
   *  which folder (a session's own, or the one picked for a new one). */
  function placeOf(t: Tab): { remote: boolean; cwd: string } {
    const sid = t.sessionId;
    const remote = sid ? isRemote(sid) : !!$remoteInfo && (t.composer.remote ?? preferRemote);
    if (sid) return { remote, cwd: metaOf(sid)?.cwd ?? "" };
    return { remote, cwd: remote ? (t.composer.remoteCwd ?? "") : (t.cwd ?? "") };
  }

  function restore(sid: string, h: HeldItem) {
    const t = tabs.find((x) => x.id === h.tab) ?? tabs.find((x) => x.sessionId === sid);
    if (!t) return;
    t.composer = ensureComposer(t.composer);
    const c = t.composer;
    c.input = [h.text, c.input.trim()].filter(Boolean).join("\n\n");
    c.attachments = [...new Set([...h.files, ...c.attachments])];
    if (t.id === activeId) {
      syncComposer(t);
      comp = comp;
    }
  }

  function unhold(sid: string, itemId?: string) {
    const { item } = act({ type: "take", key: sid, itemId });
    if (item) restore(sid, item);
  }

  /** Hands a queued message to the engine; the send state already counts it as sending. */
  async function sendHeld(sid: string, h: HeldItem) {
    if (sid === shown) await reload();
    act({ type: "echo", key: sid, text: h.text, users: usersOf(sid) });
    if (sid === shown) void scrollToBottom(true);
    try {
      const id = await api.sendMessage({
        sessionId: sid,
        model: h.model,
        prompt: h.text,
        cwd: h.cwd,
        effort: h.effort,
        attachments: h.files,
        mode: h.mode,
        remote: h.remote,
      });
      act({ type: "started", key: sid, sid: id });
      if (id !== sid) {
        for (const t of tabs.filter((t) => t.sessionId === sid)) patchTab(t.id, { sessionId: id });
      }
      if (shown === sid) {
        shown = id;
        await reload();
      }
      void refreshThreads();
    } catch (e) {
      const still = stillWorking(e);
      act({ type: "failed", key: sid, item: h, front: true, stillWorking: still });
      // The previous run may still be releasing its handle: the send state
      // keeps it working and tries again shortly.
      if (still) console.info("queue: still working; scheduling retry", { session: sid });
      else toastError(e);
    }
  }

  async function stop() {
    if (!shown || !isWorking(sends, shown)) return;
    const id = shown;
    act({ type: "stop", key: id });
    clearLive();
    await reload();
    void refreshThreads();
  }

  function dropQueued(sid: string, itemId: string) {
    act({ type: "drop", key: sid, itemId });
  }

  function moveQueued(sid: string, itemId: string, to: number) {
    act({ type: "move", key: sid, itemId, to });
  }

  function resumeQueue(sid: string) {
    act({ type: "pause", key: sid, on: false });
  }

  /** Stops the agent if it is at work and sends this queued message once it has let go. */
  function sendHeldNow(itemId?: string) {
    if (!shown) return;
    const r = act({ type: "sendNow", key: shown, itemId });
    if (r.effects.some((fx) => fx.do === "kill")) clearLive();
  }

  /** Carries out a stop: the engine's kill returns once the run is gone. */
  async function stopSession(id: string) {
    try {
      await api.killRun(id);
    } catch (e) {
      toastError(e);
    }
    act({ type: "stopped", key: id });
    void refreshThreads();
  }

  async function fork() {
    if (!shown) return;
    try {
      const m = await api.forkThread(shown);
      await refreshThreads();
      addTab(sessionTab(m.id, m.title || "Fork"));
      toast("Forked");
    } catch (e) {
      toastError(e);
    }
  }

  async function compact() {
    if (!shown) {
      toast("Nothing to compact yet");
      return;
    }
    compacting = true;
    let timer = 0;
    try {
      await Promise.race([
        (async () => {
          await api.compactThread(shown);
          await reload();
        })(),
        new Promise<never>((_, reject) => {
          timer = window.setTimeout(
            () => reject(new Error("Compact timed out: the summarizer is taking too long. You can try again.")),
            300_000,
          );
        }),
      ]);
    } catch (e) {
      toastError(e);
    } finally {
      clearTimeout(timer);
      compacting = false;
    }
  }

  async function sideTask(fromHeld = false, itemId?: string) {
    const parent = shown;
    if (!parent || tab.kind !== "session" || !tab.sessionId) return;
    let text = "";
    let files: string[] = [];
    let taken: HeldItem | undefined;
    if (fromHeld) {
      taken = act({ type: "take", key: parent, itemId }).item;
      if (!taken) return;
      ({ text, files } = taken);
    } else {
      text = comp.input.trim();
      files = contextFile ? [...comp.attachments, contextFile] : [...comp.attachments];
      if (!text) return;
      comp.input = "";
      comp.attachments = [];
      comp = comp;
    }
    const giveBack = () => {
      if (taken) act({ type: "putBack", key: parent, item: taken });
      else {
        comp.input = [text, comp.input].filter(Boolean).join("\n\n");
        comp.attachments = [...files, ...comp.attachments];
        comp = comp;
      }
    };
    if (!comp.model) {
      toast("Pick a model first");
      omnibar?.openModels();
      giveBack();
      return;
    }
    try {
      await launchSide(parent, text, files);
    } catch (e) {
      giveBack();
      toastError(e);
    }
  }

  async function launchSide(parent: string, text: string, files: string[]): Promise<string> {
    const aimed = await aimAt(text);
    const where = aimed.folder || (remoteOn ? (meta?.cwd ?? "") : folder);
    const prompt = [aimed.text, sideBrief(meta?.title || tab.title, events, aimed.title)].filter(Boolean).join("\n\n");
    const id = await api.sendMessage({
      sessionId: null,
      model: comp.model,
      prompt,
      cwd: where,
      effort: comp.effort,
      attachments: files,
      mode: permission,
      remote: remoteOn,
      parent,
    });
    act({ type: "started", key: id, sid: id });
    void refreshThreads();
    const busySame = !aimed.folder && isWorking(sends, parent);
    toast(busySame ? "Side session started in this folder too: the two may edit the same files" : `Side session started${aimed.title ? ` in ${aimed.title}` : ""}`);
    return id;
  }

  async function sendReply(text: string) {
    if (sending || streaming) return;
    await sendText(tab, text);
  }

  async function aimAt(text: string): Promise<{ text: string; folder: string; title: string }> {
    const m = /(^|\s)@([\w.-]+)/.exec(text);
    if (!m) return { text, folder: "", title: "" };
    const want = m[2].toLowerCase();
    const list = await brain.projects().catch(() => []);
    const p = list.find((x) => x.folder && (x.slug.toLowerCase() === want || x.title.toLowerCase().replace(/\s+/g, "-") === want));
    if (!p) return { text, folder: "", title: "" };
    return { text: text.replace(m[0], m[1]).trim(), folder: p.folder, title: p.title };
  }

  function sideBrief(title: string, evs: ChatEvent[], elsewhere: string): string {
    const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n).trimEnd()}…` : s);
    const last = (kind: "user" | "assistant") => {
      const e = [...evs].reverse().find((x) => x.kind === kind && x.text.trim());
      return e && "text" in e ? splitQuotes(e.text).text.replace(/\n?\[attached: [^\]]+\]/, "").trim() : "";
    };
    const asked = last("user");
    const said = last("assistant");
    const from = title.replace(/["<>]/g, "");
    return [
      `<side-task from="${from}">`,
      `This is a side task, started from the session "${from}", which keeps working on its own. Leave that session's work alone${elsewhere ? `, and work in the project ${elsewhere}` : ""}.`,
      asked ? `That session was asked: ${clip(asked, 600)}` : "",
      said ? `It last said: ${clip(said, 600)}` : "",
      "</side-task>",
    ]
      .filter(Boolean)
      .join("\n");
  }

  async function rewindTo(nth: number, text: string) {
    const from = shown;
    const target = tab;
    if (!from || target.kind !== "session") return;
    try {
      const m = await api.rewindThread(from, nth);
      patchTab(target.id, { sessionId: m.id, title: m.title });
      if (activeId === target.id) {
        clearLive();
        shown = m.id;
        await reload();
      }
      comp.input = text;
      comp = comp;
      omnibar?.focus();
      void refreshThreads();
      toast("Rewound. Change the message and send; the full conversation stays in the thread.");
    } catch (e) {
      toastError(e);
    }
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
    retryPick = { tab: activeId, from: comp.model };
    omnibar?.openModels();
  }
  $: if (retryPick && (retryPick.tab !== activeId || streaming)) retryPick = null;
  $: if (retryPick && comp.model && comp.model !== retryPick.from) {
    retryPick = null;
    retryLast();
  }

  // Start on a draft: its brief goes as the first message, on the model in
  // the composer; the plan it carries stays on the session.
  function startDraft() {
    if (!meta || meta.status !== "draft" || sending) return;
    if (meta.brief?.trim()) void sendText(tab, meta.brief);
    else void send();
  }

  function retryLast() {
    const last = [...events].reverse().find((e) => e.kind === "user");
    if (!last || last.kind !== "user" || streaming || sending) return;
    // Resend the files the message carried, not just its words.
    const text = last.text
      .replace(/\n?\[attached: [^\]]+\]/, "")
      .replace(/\n*<side-task[^>]*>[\s\S]*?<\/side-task>\n*/, "")
      .trimEnd();
    void sendText(tab, text, attachedPaths(last.text), true);
  }

  async function remove(id: string) {
    const title = threads.find((t) => t.id === id)?.title || meta?.title || "this session";
    const ok = await ask(`Delete "${title}" and its transcript?`, { title: "Delete session", kind: "warning" }).catch(() => false);
    if (!ok) return;
    try {
      await api.deleteThread(id);
      act({ type: "deleted", key: id });
      const open = tabs.filter((t) => t.sessionId === id).map((t) => t.id);
      for (const tid of open) closeTab(tid);
      void refreshThreads();
      toast("Session deleted");
    } catch (e) {
      toastError(e);
    }
  }

  /** Pins a session to the top of the session manager; shown at once, undone if saving fails. */
  async function pinSession(id: string, pinned: boolean) {
    const was = threads.find((t) => t.id === id)?.pinned ?? false;
    const put = (on: boolean) => (threads = threads.map((t) => (t.id === id ? { ...t, pinned: on } : t)));
    put(pinned);
    try {
      await api.setPinned(id, pinned);
    } catch (e) {
      put(was);
      toastError(e);
    }
  }

  async function clearFinishedSessions() {
    const idle = threads.filter((t) => !isWorking(sends, t.id));
    if (!idle.length) {
      toast("Nothing to clear");
      return;
    }
    const ok = await ask(`Delete ${idle.length} finished session${idle.length === 1 ? "" : "s"}? Running ones stay.`, {
      title: "Clear sessions",
      kind: "warning",
    }).catch(() => false);
    if (!ok) return;
    try {
      const count = await api.purgeSessions();
      await refreshThreads();
      const kept = new Set(threads.map((t) => t.id));
      for (const t of idle.filter((t) => !kept.has(t.id))) act({ type: "deleted", key: t.id });
      for (const t of tabs.filter((t) => t.sessionId && !kept.has(t.sessionId))) closeTab(t.id);
      toast(count ? `Cleared ${count} sessions` : "Sessions cleared");
    } catch (e) {
      toastError(e);
    }
  }

  function onCommand(name: string) {
    if (name === "new") newSession();
    else if (name === "fork") void fork();
    else if (name === "compact") void compact();
    else if (name === "stop") void stop();
    else if (name === "settings") openSettings();
  }

  // Text arrives in bursts; it is shown at an even pace measured in time,
  // not frames: at least 600 characters a second, faster when behind so the
  // backlog clears in about a tenth of a second. Same speed at 60 or 120Hz.
  let revealAt = 0;
  function revealLive(now: number) {
    revealing = 0;
    if (!live.pending) return;
    const dt = Math.min(64, revealAt ? now - revealAt : 16);
    revealAt = now;
    live = reveal(live, Math.max(Math.ceil(dt * 0.6), Math.ceil((live.pending.length * dt) / 100)));
    if (live.pending) revealing = requestAnimationFrame(revealLive);
    else revealAt = 0;
  }

  const titleOf = (session: string) => threads.find((t) => t.id === session)?.title || "Agent";

  /** Tells the person about an agent they are not looking at:
   *  - "needs": an approval, question or request. A toast that goes once
   *    it is answered, and a short tone if they are elsewhere.
   *  - "done": a run finished. Only its tab says so.
   *  - "problem": an error or a spending pause. A toast.
   *  A subagent's finish or error is news for the agent that started it,
   *  not the person. A toast never shows while the window is in the
   *  background: it would be gone before they look, and the tab keeps it. */
  function announce(session: string, what: string, opts: { key?: string; news: "needs" | "done" | "problem" }) {
    const focused = document.hasFocus();
    if (session === shown && tab.kind === "session" && focused) return;
    const child = threads.some((t) => t.id === session && t.parent_id);
    if (child && opts.news !== "needs") return;
    if (opts.news === "done") return;
    const key = opts.key ?? `news:${session}`;
    // The side column lists what is waiting; a toast would say it twice.
    if (focused && !infoShown) keyedToast(key, `${titleOf(session)} ${what}`, { session, ms: opts.news === "needs" ? 10000 : 6000 });
    if (opts.news === "needs") chime(false);
  }

  /** Marks a run's end on its tab until the session is opened. */
  function markEnded(session: string, mark: SessionMark) {
    if (session === shown && tab.kind === "session") return;
    unseen = { ...unseen, [session]: mark };
  }

  function settle(key: string) {
    keyedToast(key, null);
    approvals = approvals.filter((a) => a.key !== key);
    questions = questions.filter((q) => q.key !== key);
    requests = requests.filter((r) => r.key !== key);
  }

  const stopped = (error: string) => {
    const t = (error ?? "").trim().toLowerCase();
    return !!t && t.length <= 100 && (t.includes("cancelled") || t.includes("canceled"));
  };

  function onEvent(e: UiEvent) {
    if (e.kind === "approval") {
      const fresh = !approvals.some((a) => a.key === e.key);
      approvals = [...approvals.filter((a) => a.key !== e.key), { key: e.key, session: e.session, call: e.call }];
      if (fresh) announce(e.session, `needs your approval: ${e.call?.label || e.call?.name || "an action"}`, { key: e.key, news: "needs" });
      return;
    }
    if (e.kind === "question") {
      const fresh = !questions.some((q) => q.key === e.key);
      questions = [...questions.filter((q) => q.key !== e.key), { key: e.key, session: e.session, question: e.question, options: e.options, details: e.details, multi: e.multi }];
      if (fresh) announce(e.session, `asks: ${e.question || "a question"}`, { key: e.key, news: "needs" });
      return;
    }
    if (e.kind === "request") {
      const fresh = !requests.some((r) => r.key === e.key);
      requests = [...requests.filter((r) => r.key !== e.key), { key: e.key, session: e.session, request: e.request, kind: e.req_kind }];
      if (fresh) announce(e.session, `needs something from you: ${e.request || "a request"}`, { key: e.key, news: "needs" });
      return;
    }
    if (e.kind === "expired") {
      settle(e.key);
      return;
    }
    if (e.kind === "done" || e.kind === "error" || e.kind === "paused") {
      if (e.session !== shown) dropCachedThread(e.session);
      for (const k of [...approvals, ...questions, ...requests].filter((x) => x.session === e.session).map((x) => x.key)) settle(k);
      void refreshThreads();
      const outcome: Outcome =
        e.kind === "done" ? "done" : e.kind === "paused" ? "paused" : stopped(e.error) ? "stopped" : /exited before/i.test(e.error) ? "exited" : "failed";
      const was = isWorking(sends, e.session);
      // A finished run sends the next queued message (sendHeld reloads first).
      const next = act({ type: "ended", key: e.session, outcome }).effects.some((fx) => fx.do === "deliver");
      if (e.session === shown) {
        if (next) clearLive();
        else {
          // The turn on screen ends once its saved message is in place: ending
          // it first drops the working line and the live fold while the reply
          // still shows, then the saved message pops in.
          const id = e.session;
          if (was) closing = id;
          void reload(clearLive).finally(() => {
            if (closing === id) closing = "";
          });
        }
      }
      if (e.kind === "paused") {
        announce(e.session, "paused at its spending limit", { news: "problem" });
        markEnded(e.session, "waiting");
      } else if (e.kind === "done") {
        announce(e.session, "finished", { news: "done" });
        markEnded(e.session, "done");
      } else if (!stopped(e.error)) {
        // A stop someone asked for (the person, or a parent agent) is not an error.
        announce(e.session, "stopped with an error", { news: "problem" });
        markEnded(e.session, "failed");
      }
      return;
    }
    // The session changed outside a step (a plan proposed): read it again.
    if (e.kind === "refreshed") {
      if (e.session !== shown) dropCachedThread(e.session);
      void renamed(e.session);
      if (e.session === shown) void reload();
      return;
    }
    if (e.kind !== "context") act({ type: "activity", key: e.session });
    if (e.kind === "tool_result" && e.name === "session.rename" && e.ok) void renamed(e.session);
    if (e.kind === "tool_result" && (e.name === "project.switch" || e.name === "project.create") && e.ok) void moved(e.session);
    if (e.session !== shown) return;
    if (e.kind === "text") {
      live = addText(live, e.text, e.upto);
      if (!revealing) revealing = requestAnimationFrame(revealLive);
    } else if (e.kind === "reasoning") {
      live = addReasoning(live, e.text);
    } else if (e.kind === "artifact") {
      live = addEvent(live, { kind: "artifact", id: e.id, title: e.title, artifact_kind: e.artifact_kind, version: e.version, payload: e.payload, at: Math.floor(Date.now() / 1000) });
    } else if (e.kind === "todo") {
      // The store keeps the plan card in the same place; it is not shown.
      live = addEvent(live, { kind: "widget", fence: "parzi-todo", payload: e.todo });
    } else if (e.kind === "tool_call") {
      live = addCall(live, e.id, e.name, e.args);
    } else if (e.kind === "tool_result") {
      live = addResult(live, e.id, e.name, e.ok, e.ms, e.output ?? "");
    } else if (e.kind === "context") {
      context = { used: e.used, limit: e.limit };
    } else if (e.kind === "notice") {
      if (freshNotice(e.session, e.text)) toast(e.text);
    }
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

  function shortcut(name: string): boolean {
    if (name === "ctrl+p" || name === "ctrl+k") toggleManager();
    else if (name === "ctrl+f") {
      if (!canFind) return false;
      findOpen = true;
      void tick().then(() => findBar?.focus());
    }
    else if (name === "ctrl+t") newSession();
    else if (name === "ctrl+w") {
      closeTab(activeId);
    }
    else if (name === "ctrl+comma") toggleSettings();
    else if (name === "ctrl+j" || name === "ctrl+shift+a") toggleInfo();
    else if (name === "ctrl+b" && tab.kind === "session") togglePane();
    else if (name === "ctrl+shift+t") reopenClosed();
    else if (name === "f11") void setImmersive(!immersive);
    else if (name === "ctrl+l") {
      if (tab.kind === "page") {
        void setImmersive(false);
        void page?.focusAddress();
      } else if (paneHere) {
        setPanelOpen(true);
        paneNewTab();
      }
    } else if (name === "ctrl+tab" || name === "ctrl+shift+tab") {
      const strip = stripTabs;
      if (strip.length) {
        const idx = strip.findIndex((t) => t.id === activeId);
        const step = name === "ctrl+tab" ? 1 : -1;
        selectTab(strip[idx < 0 ? (step > 0 ? 0 : strip.length - 1) : (idx + step + strip.length) % strip.length].id);
      }
    } else return false;
    return true;
  }

  function onKey(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    const name =
      key === "f11"
        ? "f11"
        : mod && key === "tab"
          ? e.shiftKey
            ? "ctrl+shift+tab"
            : "ctrl+tab"
          : mod && key === ","
            ? "ctrl+comma"
          : mod && e.shiftKey && key === "t"
            ? "ctrl+shift+t"
            : mod && e.shiftKey && key === "a"
              ? "ctrl+shift+a"
              : mod && ["p", "k", "t", "w", "l", "j", "f", "b"].includes(key)
                  ? `ctrl+${key}`
                  : "";
    if (name && shortcut(name)) {
      e.preventDefault();
    } else if (key === "escape" && !e.defaultPrevented && !$covered) {
      if (findOpen) findOpen = false;
      else if (immersive) void setImmersive(false);
      else if (paneMax) setPaneMax(false);
      else if (coverOn) clearCover();
    }
  }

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
      approvals = approvals.filter((a) => a.key !== cmd.key);
      if (cmd.label) toast(`${cmd.allow ? "Allowed" : "Denied"} from the command line: ${cmd.label}`);
    } else if (cmd.op === "deleted" && cmd.id) {
      const gone = cmd.id;
      dropCachedThread(gone);
      act({ type: "deleted", key: gone });
      for (const t of tabs.filter((x) => x.sessionId === gone)) closeTab(t.id);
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

  function tabNamed(raw: unknown): Tab | undefined {
    const want = String(raw ?? "").trim().toLowerCase();
    if (!want) return tab;
    return tabs.find((t) => t.id === want || t.sessionId === want) ?? tabs.find((t) => (t.title || "").toLowerCase() === want) ?? tabs.find((t) => (t.title || "").toLowerCase().includes(want));
  }

  /** What Parzi can do by name. A surface that is not here an agent still
   *  reaches with app_screen and app_click. */
  function appActions(): AppAction[] {
    const onOff = (v: unknown, now: boolean) => (typeof v === "boolean" ? v : !now);
    const theme = async (change: (t: Awaited<ReturnType<typeof api.getTheme>>) => void) => {
      const t = await api.getTheme();
      change(t);
      await api.saveTheme(t);
      applyThemeCss(await api.getThemeCss());
      document.dispatchEvent(new CustomEvent("parzi:theme"));
    };
    return [
      { id: "tabs.list", title: "List the open tabs", run: () => tabs.map((t) => `${t.id === activeId ? "* " : ""}${t.kind} "${t.title || "New session"}" (${t.id})${t.url ? ` ${t.url}` : ""}`).join("\n") },
      { id: "tabs.new", title: "Open a new session tab (Home)", run: () => void newSession() },
      { id: "page.open", title: "Open a web page in a browser tab", args: [{ name: "url", type: "string", required: true, about: "an address or words to search" }], run: (a) => { const url = toAddress(String(a.url ?? "")); if (!url) throw new Error("Say which page to open."); openPage(url); return `Opened ${url}.`; } },
      { id: "tabs.select", title: "Switch to a tab by title or id", args: [{ name: "tab", type: "string", required: true }], run: (a) => { const t = tabNamed(a.tab); if (!t) throw new Error(`No tab "${a.tab}".`); selectTab(t.id); return `Switched to "${t.title || "New session"}".`; } },
      { id: "tabs.close", title: "Close a tab (the current one if none is named)", args: [{ name: "tab", type: "string" }], run: (a) => { const t = tabNamed(a.tab); if (!t) throw new Error(`No tab "${a.tab}".`); closeTab(t.id); return `Closed "${t.title || "the tab"}".`; } },
      { id: "tabs.reopen", title: "Reopen the last closed tab", run: () => void reopenClosed() },
      { id: "sessions.show", title: "Show the list of sessions", run: () => void showCover("sessions") },
      { id: "sessions.open", title: "Open a session by id or title", args: [{ name: "session", type: "string", required: true }], run: (a) => { const want = String(a.session).toLowerCase(); const hit = threads.find((t) => t.id === a.session || t.id.startsWith(want) || t.title.toLowerCase() === want) ?? threads.find((t) => t.title.toLowerCase().includes(want)); if (!hit) throw new Error(`No session "${a.session}".`); openSession(hit.id); return `Opened "${hit.title}".`; } },
      { id: "session.stop", title: "Stop the current session's run", when: () => hasSession, run: async () => { await stop(); return "Stopped."; } },
      { id: "session.fork", title: "Branch the current session into a copy", when: () => hasSession, run: async () => { await fork(); return "Forked the session."; } },
      { id: "session.compact", title: "Summarise the current session to free context", when: () => hasSession, run: async () => { await compact(); return "Compacting the session."; } },
      { id: "settings.open", title: "Open Settings at a page", args: [{ name: "section", type: "string", choices: ["general", "providers", "connections", "appearance"] }], run: (a) => { openSettings(String(a.section ?? "general")); return `Opened Settings, ${a.section ?? "general"}. Use app_screen to see its controls.`; } },
      { id: "settings.close", title: "Close Settings or the sessions list", when: () => coverOn, run: () => void clearCover() },
      { id: "sidebar.toggle", title: "Show or hide the session's side column", args: [{ name: "open", type: "boolean" }], run: (a) => { toggleInfo(onOff(a.open, infoShown)); return infoOpen ? "The side column is open." : "The side column is hidden."; } },
      { id: "files.open", title: "Open a file in a tab under the current session", args: [{ name: "path", type: "string", required: true }], run: async (a) => { await openFile(String(a.path)); return `Opened ${a.path}.`; } },
      { id: "window.fullscreen", title: "Turn full screen on or off", args: [{ name: "on", type: "boolean" }], run: async (a) => { await setImmersive(onOff(a.on, immersive)); return immersive ? "Full screen is on." : "Full screen is off."; } },
      { id: "composer.model", title: "Pick the model for the next message", args: [{ name: "model", type: "string", required: true, choices: () => $board.flatMap((b) => b.models.map((m) => `${b.provider}/${m.id}`)) }], run: (a) => { comp.model = String(a.model); comp = comp; return `The next message goes to ${a.model}.`; } },
      { id: "composer.effort", title: "Set the reasoning effort", args: [{ name: "effort", type: "string", required: true, choices: () => effortsFor(comp.model, $board) }], run: (a) => { comp.effort = String(a.effort); comp = comp; return `Effort is ${a.effort}.`; } },
      { id: "composer.permission", title: "Set what agents may do without asking", args: [{ name: "mode", type: "string", required: true, choices: ["supervised", "auto", "full"] }], run: (a) => { permission = String(a.mode); return `Permission is ${a.mode}.`; } },
      { id: "composer.draft", title: "Write text into the composer for the person to send", args: [{ name: "text", type: "string", required: true }], run: (a) => { comp.input = String(a.text); comp = comp; return "The text is in the composer; the person sends it."; } },
      { id: "appearance.theme", title: "Apply a theme pack", args: [{ name: "pack", type: "string", required: true }], run: async (a) => { const packs = await api.listPackInfos(); const p = packs.find((x) => x.name.toLowerCase() === String(a.pack).toLowerCase()); if (!p) throw new Error(`No theme "${a.pack}"; the themes are ${packs.map((x) => x.name).join(", ")}.`); applyThemeCss(await api.applyPack(p.name)); await refreshBackground(); document.dispatchEvent(new CustomEvent("parzi:theme")); return `Applied the ${p.name} theme.`; } },
      { id: "appearance.wallpaper", title: "Show the Home wallpaper as a band or the full window", args: [{ name: "show", type: "string", required: true, choices: ["band", "full"] }], run: async (a) => { await theme((t) => (t.background.fill = a.show === "full" ? "full" : "band")); return `The wallpaper shows as ${a.show === "full" ? "the full window" : "a band"}.`; } },
    ];
  }

  function showFromDesk(cmd: DeskCmd) {
    if (cmd.what === "session" && cmd.id) {
      const id = cmd.id;
      if (cmd.focus !== false) openSession(id);
      else if (!tabs.some((t) => t.sessionId === id)) {
        const t = sessionTab(id, displayTitle(cmd.title, "Session"));
        tabs = placeTab(tabs, t, activeId);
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
    const t = tabs.find((x) => x.id === last && x.kind === "page" && x.url && x.id !== activeId);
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
    const unKey = onBrowserKey((name) => void shortcut(name));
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
    const unActions = defineActions(appActions());
    selectTab(activeId);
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
        permission = permissionFor(policy);
      })
      .catch((e) => toast(`Couldn't read the tool policy, so agents will ask first: ${e}`, true));
    api
      .listThreads()
      .then((list) => {
        threads = list;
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
            permission = permissionFor(policy);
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

<svelte:window on:keydown={onKey} on:pagehide={persistDrafts} on:beforeunload={persistDrafts} bind:innerWidth />

<div class="shell" class:on-home={onHome} class:over-art={overArt} class:art-shift={artShift}>
  <!-- Home shows the picture; sessions, files and covers keep it, dimmed. -->
  <DefaultArt bg={tab.kind === "page" ? "" : bg} dim={!showWallpaper} />

  {#if !immersive}
    <TopBar
      tabs={stripTabs}
      activeTabId={activeId}
      {threads}
      {liveModel}
      on:select={(e) => selectTab(e.detail.id)}
      on:close={(e) => closeTab(e.detail.id)}
      on:move={(e) => moveStripTab(e.detail.id, e.detail.to)}
      on:newTab={newSession}
      on:manager={toggleManager}
      on:settings={toggleSettings}
      panelable={tab.kind === "page"}
      panelOpen={pageInfoShown}
      panelCount={familyActive}
      on:panel={togglePanel}
      paneSpan={paneShown ? paneSpan : 0}
    >
      <PaneStrip
        slot="pane"
        {pane}
        pages={panePages}
        hasInfo={sessionHasInfo}
        infoCount={familyActive}
        maximized={paneMax}
        on:pick={(e) => setPane(paneKey, { ...pane, active: e.detail.id })}
        on:close={(e) => paneClose(e.detail.id)}
        on:launcher={paneNewTab}
        on:maximize={() => setPaneMax(!paneMax)}
      />
    </TopBar>
  {/if}

  <div class="content">
    <main>
    <FindBar bind:this={findBar} open={findOpen} target={findTarget} rev={findRev} on:close={() => (findOpen = false)} />
    {#if tab.kind === "artifact" && tab.file && !tab.doc}
      <div class="fill col"></div>
    {:else if tab.kind === "artifact" && tab.doc && !tab.file}
      <div class="fill col ghost" in:fade={{ duration: 150 }}>
        <PanelHeader title={tab.title} on:close={() => closeTab(activeId)} />
        {#key `${tab.id}:${tab.doc.version}`}
          <ArtifactCard data={tab.doc} reader />
        {/key}
      </div>
    {:else if tab.kind === "page"}
      <div class="stagerow">
        <div class="page-card">
          {#key tab.id}
            <PageView
              bind:this={page}
              {tab}
              {immersive}
              devices={phonesWork}
              on:navigate={(e) => navigatePage(tab.id, e.detail.url)}
              on:error={(e) => toast(e.detail.text, true)}
              on:openTab={(e) => openPage(e.detail.url)}
              on:recover={() => recoverPage(tab.id)}
              on:resume={() => patchTab(tab.id, { crashed: undefined })}
            />
          {/key}
        </div>
        <SessionInfo
          session={sideId}
          project={sessionProject}
          {projectTitle}
          folder={sideMeta?.cwd ?? ""}
          branch={sideMeta?.branch ?? ""}
          remoteHost=""
          contextUsed={0}
          contextLimit={0}
          {compacting}
          streaming={sideId ? working.has(sideId) : false}
          {threads}
          running={working}
          {approvals}
          questions={asks}
          width={infoWidth}
          open={pageInfoShown}
          on:resize={resizeInfo}
          on:openSession={(e) => openSession(e.detail.id)}
          on:compact={compact}
          on:moved={(e) => relocated(e.detail.meta)}
        />
      </div>
    {:else}
      {#if paneHere}
        <div class="stagerow" out:fade|local={{ duration: motion.duration }}>
          <div class="stage-card" class:bare={bareStage}>
            {#if !paneMax}
            <section class="session" out:fade|local={{ duration: motion.duration }}>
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
                  on:close={() => closeTab(activeId)}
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
            <SidePane
              {pane}
              pages={panePages}
              docs={paneDocs}
              folder={fileTab ? fileFolder : folder}
              plan={sessionHasInfo ? (meta?.plan ?? null) : null}
              hasInfo={sessionHasInfo}
              infoCount={familyActive}
              width={activePaneWidth}
              minWidth={paneShowingInfo ? 220 : 300}
              maxWidth={paneShowingInfo ? 520 : 960}
              open={paneShown}
              maximized={paneMax}
              joined={!bareStage}
              handle={innerWidth >= 900}
              on:reveal={() => togglePane(true)}
              on:add={(e) => paneAdd(e.detail.kind, e.detail.url, e.detail.from)}
              on:pick={(e) => setPane(paneKey, { ...pane, active: e.detail.id })}
              on:close={(e) => paneClose(e.detail.id)}
              on:launcher={paneNewTab}
              on:maximize={() => setPaneMax(!paneMax)}
              on:dismiss={() => setPanelOpen(false)}
              on:resize={resizePane}
              on:openFile={(e) => void paneOpenFile(e.detail.path)}
              on:navigate={(e) => navigatePage(e.detail.id, e.detail.url)}
              on:error={(e) => toast(e.detail.text, true)}
              on:openTab={(e) => openPage(e.detail.url)}
              on:recover={(e) => recoverPage(e.detail.id)}
              on:resume={(e) => patchTab(e.detail.id, { crashed: undefined })}
              on:attach={(e) => void attachShot(e.detail.id)}
            >
              <svelte:fragment slot="info">
                <SessionInfo
                  embedded
                  session={shown ?? ""}
                  project={sessionProject}
                  {projectTitle}
                  {folder}
                  {branch}
                  remoteHost={remoteOn ? ($remoteInfo?.host ?? "") : ""}
                  remoteAvailable={$remoteInfo?.host ?? ""}
                  contextUsed={context.used}
                  contextLimit={context.limit}
                  {compacting}
                  {streaming}
                  {threads}
                  running={working}
                  {approvals}
                  questions={asks}
                  on:openSession={(e) => openSession(e.detail.id)}
                  on:compact={compact}
                  on:moved={(e) => relocated(e.detail.meta)}
                  on:branchChanged={(e) => {
                    branch = e.detail.branch;
                    if (shown) threads = threads.map((t) => (t.id === shown ? { ...t, branch: e.detail.branch } : t));
                  }}
                  on:toggleRemote={(e) => setRemote(e.detail.on)}
                />
              </svelte:fragment>
            </SidePane>
          </div>
        </div>
      {/if}

      {#if !coverOn && !paneMax && !fileTab}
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
          bind:permission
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
  }
  /* Home: no card behind the composer, only the pane's own glass on the right. */
  .stage-card.bare {
    background: none;
    border-color: transparent;
    margin-left: 0;
    margin-right: 0;
    animation: none;
  }
  .session {
    position: relative;
    min-width: 0;
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }
  .page-card {
    min-width: 0;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: 0 var(--gap);
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--edge);
    border-bottom: none;
    border-radius: var(--radius) var(--radius) 0 0;
    animation: enter var(--dur-slow) var(--ease-out);
  }
  .page-card :global(.page) {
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
