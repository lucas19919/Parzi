import { ask } from "@tauri-apps/plugin-dialog";
import { get, writable } from "svelte/store";
import { api, brain, type AgentRequest, type ChatEvent, type Question, type SessionMeta, type UiEvent } from "./api";
import type { SessionMark } from "./activity";
import { draftKey, flushDrafts, loadDrafts, sameDraft, saveDrafts, withDraft } from "./drafts";
import { attachedPaths } from "./format";
import { flushHeld, loadHeld, MAX_HELD, saveHeld, stillWorking, type HeldItem } from "./held";
import type { Approval } from "./live";
import { addCall, addEvent, addReasoning, addResult, addText, emptyLive, isUnsaved, reconcile, reveal, sameEvents, type Live } from "./liveEvents";
import { approvalNotice, endedNotice, questionNotice, requestNotice, type NoticeText } from "./noticeRules";
import { forget, ring, sawSession, tell, type Told } from "./notices";
import { freshNotice } from "./notifyPrefs";
import { splitQuotes } from "./oldQuotes";
import { sideBrief } from "./sideBrief";
import { takeSessionModel } from "./composerModel";
import { permissionFor } from "./permission";
import { nameOf } from "./providerRows";
import { flushReaderScroll } from "./readerScroll";
import { isRemote, remoteInfo } from "./remote";
import { echoOf, initialSends, isBusy, isWorking, phaseOf, step, tabKey, workingSet, type Effect, type Outcome, type SendEvent, type Sends, type Step } from "./sendState";
import { activeId, activeTab, addTab, closeTab, patchTab, tabs } from "./tabStore";
import { ensureComposer, rememberModel, sessionTab, type Tab } from "./tabs";
import { coalesce } from "./threadList";
import { keyedToast, toast, toastError } from "./toast";

/** The session on screen and every run behind it: what the thread holds,
 *  the turn streaming in, what waits on the person (approvals, questions,
 *  requests), sending, queueing, stopping, forking, rewinding and retrying,
 *  and the composer's drafts. The window shows it; what the window itself
 *  owns (the composer box, scrolling, which file is in view) it lends
 *  through bindSessionHost. */

export interface SessionState {
  shown: string | null;
  meta: SessionMeta | null;
  /** The thread as the store has it; eventsNow() adds the message still on its way. */
  stored: ChatEvent[];
  approvals: Approval[];
  questions: Question[];
  requests: AgentRequest[];
  /** How a session's last run ended, kept until someone opens it. */
  unseen: Record<string, SessionMark>;
  context: { used: number; limit: number };
  compacting: boolean;
  /** What the running turn on screen sent that the store may not have yet. */
  live: Live;
  // Sending, queueing and stopping, per session (lib/sendState.ts). `act` is
  // the only writer.
  sends: Sends;
  /** The session whose ended turn stays on screen until its saved reply is in. */
  closing: string;
}

const state: SessionState = {
  shown: null,
  meta: null,
  stored: [],
  approvals: [],
  questions: [],
  requests: [],
  unseen: {},
  context: { used: 0, limit: 0 },
  compacting: false,
  live: emptyLive(),
  sends: initialSends(loadHeld()),
  closing: "",
};
export const session = writable<SessionState>(state);
/** Every write to the state tells the window at once. */
const s = new Proxy(state, {
  set(target, key, value) {
    (target as unknown as Record<string | symbol, unknown>)[key] = value;
    session.set(target);
    return true;
  },
});

/** Every session the engine knows, as the list has them. */
export const threadList = writable<SessionMeta[]>([]);
/** What agents may do without asking, for the next message. */
export const permissionMode = writable(permissionFor(""));

export interface SessionHost {
  /** The tab in front's composer changed under the window. */
  composerChanged(): void;
  focusComposer(): void;
  openModels(): void;
  scrollToBottom(smooth?: boolean): Promise<void> | void;
  /** Notes where the chat on screen was read to, before another takes its place. */
  keepPlace(): void;
  /** Puts the chat back where it was read to; at the bottom if it never was, or was there. */
  restorePlace(): Promise<void> | void;
  /** The file in front of the side pane, which goes with the next message. */
  contextFile(): string;
  infoShown(): boolean;
  folder(): string;
  remoteOn(): boolean;
  preferRemote(): boolean;
}
let host: SessionHost = {
  composerChanged: () => {},
  focusComposer: () => {},
  openModels: () => {},
  scrollToBottom: () => {},
  keepPlace: () => {},
  restorePlace: () => {},
  contextFile: () => "",
  infoShown: () => false,
  folder: () => "",
  remoteOn: () => false,
  preferRemote: () => false,
};
export function bindSessionHost(h: SessionHost) {
  host = h;
}

const tab = (): Tab => activeTab() ?? get(tabs)[0];

/** The thread on screen, with the message just sent until the store has it. */
export function eventsNow(): ChatEvent[] {
  const t = tab();
  const echo = echoOf(s.sends, s.shown ?? (t.kind === "session" && !t.sessionId ? tabKey(t.id) : ""))?.text ?? null;
  return echo === null ? s.stored : [...s.stored, { kind: "user", text: echo } as ChatEvent];
}

export function isStreaming(): boolean {
  return !!s.shown && (workingSet(s.sends).has(s.shown) || s.closing === s.shown);
}

export function isSending(): boolean {
  const t = tab();
  return phaseOf(s.sends, t.sessionId ?? tabKey(t.id)) === "sending";
}

/** Sessions started from Ask Parzi: their run's end rings, wherever the window is. */
const bellFor = new Set<string>();
export function bellWhenDone(id: string) {
  bellFor.add(id);
}

/** An approval answered elsewhere (the command line). */
export function dropApproval(key: string) {
  s.approvals = s.approvals.filter((a) => a.key !== key);
  forget(key);
}

/** The branch the session on screen is on changed. */
export function noteBranch(name: string) {
  if (s.shown) threadList.update((list) => list.map((t) => (t.id === s.shown ? { ...t, branch: name } : t)));
}

/** The thread as the store has it; `events` adds the message still on its way. */
/** How a session's last run ended, kept until someone opens it. */
/** What the running turn on screen sent that the store may not have yet. */
let revealing = 0;

// Sending, queueing and stopping, per session (lib/sendState.ts). `act` is
// the only writer; in functions read `sends` itself, since the values
// derived here only catch up after the update.
/** The session whose ended turn stays on screen until its saved reply is in. */

function act(ev: SendEvent): Step {
  const r = step(s.sends, ev, Date.now());
  if (r.state.queue !== s.sends.queue) saveHeld(r.state.queue);
  if (r.state !== s.sends) s.sends = r.state;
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

let navSeq = 0;
const refreshThreads = coalesce(async () => {
  threadList.set(await api.listThreads().catch(() => get(threadList)));
  noteThreads(get(threadList));
}, 100);

function noteThreads(list: { id: string; status: string }[]) {
  act({ type: "seen", list: list.map(({ id, status }) => ({ id, status })) });
}

async function renamed(id: string) {
  await refreshThreads();
  const t = get(threadList).find((x) => x.id === id);
  if (!t?.title) return;
  tabs.set(get(tabs).map((x) => (x.sessionId === id && x.title !== t.title ? { ...x, title: t.title } : x)));
  if (s.meta?.id === id) s.meta = { ...s.meta, title: t.title };
}

async function moved(id: string) {
  await refreshThreads();
  const t = get(threadList).find((x) => x.id === id);
  if (t && s.meta?.id === id) s.meta = { ...s.meta, cwd: t.cwd, project: t.project };
}

function clearLive() {
  cancelAnimationFrame(revealing);
  revealing = 0;
  revealAt = 0;
  s.live = emptyLive();
}

function showDraft() {
  navSeq++;
  s.shown = null;
  s.meta = null;
  s.stored = [];
  s.context = { used: 0, limit: 0 };
  clearLive();
}

// Keep recently opened get(threadList) warm in memory so switching sessions is
// instant without fading out or jumping; the fresh disk read reconciles
// quietly right behind it.
const THREAD_CACHE_MAX = 24;
const threadCache = new Map<string, { meta: SessionMeta; events: ChatEvent[] }>();
function cacheThread(id: string, m: SessionMeta, ev: ChatEvent[]) {
  if (!id) return;
  threadCache.delete(id);
  // Only what the store has: a reply being written is s.live, not kept.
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
  // The tab() this load is for: switching to a page tab() doesn't bump navSeq,
  // so a late reply must also check the tab() is still the one in front.
  const at = get(activeId);
  const targetTab = get(tabs).find((t) => t.id === at);
  host.keepPlace();
  s.shown = id;
  sawSession(id);
  if (s.unseen[id]) s.unseen = Object.fromEntries(Object.entries(s.unseen).filter(([k]) => k !== id));
  clearLive();
  const cached = threadCache.get(id);
  if (cached) {
    s.meta = cached.meta;
    showStored(id, cached.events);
    s.context = { used: cached.meta.context_tokens ?? 0, limit: cached.meta.context_limit ?? 0 };
    if (targetTab && targetTab.sessionId === id && takeSessionModel(targetTab.composer, cached.meta.model)) {
      host.composerChanged();
    }
    noteThreads([cached.meta]);
    if (targetTab && targetTab.sessionId === id && cached.meta.title) {
      patchTab(targetTab.id, { title: cached.meta.title });
    }
    void host.restorePlace();
  } else {
    s.meta = null;
    showStored(id, []);
    s.context = { used: 0, limit: 0 };
  }
  try {
    const [m, ev] = await api.getThread(id);
    if (my !== navSeq || get(activeId) !== at) return;
    const changed = !cached || eventsDiffer(cached.events, ev);
    cacheThread(id, m, ev);
    s.meta = m;
    if (changed) showStored(id, ev);
    s.context = { used: m.context_tokens ?? 0, limit: m.context_limit ?? 0 };
    const currentTab = get(tabs).find((t) => t.id === at);
    if (currentTab && currentTab.sessionId === id && takeSessionModel(currentTab.composer, m.model)) {
      host.composerChanged();
    }
    noteThreads([m]);
    if (currentTab && currentTab.sessionId === id && m.title) {
      patchTab(currentTab.id, { title: m.title });
    }
    if (changed) await host.restorePlace();
  } catch (e) {
    if (my === navSeq) toastError(e);
  }
}

// A message just sent stays on screen until the store has it. The run
// records it when it starts, which can come after the first reload (an agent
// still starting, a queued run); without this the bubble vanished and only
// "Thinking" showed.
const usersIn = (ev: ChatEvent[]) => ev.filter((e) => e.kind === "user").length;
/** Whose history `s.stored` holds. */
let storedFor = "";
function showStored(id: string, ev: ChatEvent[]) {
  // A read while a turn runs: what it saved leaves the s.live turn, and the
  // reply it was writing (the store does not have it yet) carries on s.live.
  const r = reconcile(ev, id === s.shown ? s.live : emptyLive());
  act({ type: "stored", key: id, users: usersIn(r.stored) });
  // A read of the session on screen hands back the same history plus the
  // new turn: keep the events it already shows, so only the new turn is
  // built again (all of them were, a long hitch as each reply ended).
  s.stored = id === s.shown && storedFor === id ? sameEvents(s.stored, r.stored) : r.stored;
  storedFor = id;
  if (id === s.shown) {
    s.live = r.live;
    if (s.live.pending && !revealing) revealing = requestAnimationFrame(revealLive);
  }
}
/** User messages the store had for a session when last read. */
function usersOf(id: string): number {
  if (id === s.shown) return usersIn(s.stored);
  return usersIn(threadCache.get(id)?.events ?? []);
}

async function reload(swap?: () => void) {
  if (!s.shown) return swap?.();
  const id = s.shown;
  const my = navSeq;
  let got: [SessionMeta, ChatEvent[]];
  try {
    got = await api.getThread(id);
  } catch (e) {
    if (my === navSeq && s.shown === id) toastError(e);
    return swap?.();
  }
  const [m, ev] = got;
  if (my !== navSeq || s.shown !== id) return;
  cacheThread(id, m, ev);
  s.meta = m;
  showStored(id, ev);
  swap?.();
  s.context = { used: m.context_tokens ?? s.context.used, limit: m.context_limit ?? s.context.limit };
}

/** The Environment card moved the session to another host.folder() or project. */
function relocated(m: SessionMeta) {
  if (m.id === s.shown) void reload();
  void refreshThreads();
}

/** Answers the session's proposed plan; false when that failed. */
async function settleProposal(session: string, accept: boolean): Promise<boolean> {
  try {
    const m = await api.answerPlanProposal(session, accept);
    if (s.meta?.id === session) s.meta = m;
    threadList.set(get(threadList).map((t) => (t.id === session ? { ...t, proposal: null } : t)));
    return true;
  } catch (e) {
    toastError(e);
    return false;
  }
}

/** Accept on a proposed plan: the answer goes to the agent as the
 *  person's next message (its turn ended when it proposed), from the tab()
 *  it was given in, and whatever they were typing stays in the composer. */
let accepting = "";
async function answerProposal(session: string) {
  const target = tab();
  if (target.sessionId !== session || accepting === session) return;
  accepting = session;
  try {
    if (await settleProposal(session, true)) await sendText(target, "Use this plan.");
  } finally {
    accepting = "";
  }
}

/** Sends given words (and files) from a tab() as the next message, leaving
 *  the draft in its composer as it is. */
function sendText(target: Tab, text: string, files: string[] = [], resend = false) {
  return send({ target, text, files, resend });
}

/** Sends the composer's draft, or given words from a tab() (sendText). With
 *  `resend`, the words are the session's last message, already in the
 *  thread: the engine s.sends it again without recording it twice. */
async function send(given?: { target: Tab; text: string; files: string[]; resend?: boolean }) {
  const target = given?.target ?? tab();
  target.composer = ensureComposer(target.composer);
  const draft = target.composer;
  const prompt = (given ? given.text : draft.input).trim();
  if (!prompt) return;
  /** Empties the composer, when it was the draft that went. */
  const clearDraft = () => {
    if (given) return;
    draft.input = "";
    draft.attachments = [];
    host.composerChanged();
  };
  if (!draft.model) {
    toast("Pick a model first");
    host.openModels();
    return;
  }
  // Words sent while a plan waits answer it: the card goes, the words go
  // to the agent as usual. Read from the session itself, not from what
  // the window last drew.
  const plans = target.sessionId && metaOf(target.sessionId)?.proposal?.items?.length ? target.sessionId : "";
  if (plans && !(await settleProposal(plans, false))) return;
  const files = given ? given.files : [...draft.attachments];
  if (!given && host.contextFile() && target.id === get(activeId)) files.push(host.contextFile());
  const place = placeOf(target);
  const agentOf = (model: string) => model.split("/")[0];
  const sessionModel = get(threadList).find((t) => t.id === target.sessionId)?.model ?? "";
  // Another agent takes the same thread over (parzi-runtime route): the
  // session and its history stay, the new agent is handed the conversation.
  const otherAgent = !!sessionModel && !!draft.model && agentOf(sessionModel) !== agentOf(draft.model);
  const fresh = !target.sessionId;
  const where = place.cwd;
  const key = target.sessionId ?? tabKey(target.id);
  const item = { tab: target.id, text: prompt, files, model: draft.model, effort: draft.effort, mode: get(permissionMode), cwd: where, remote: place.remote };
  if (isBusy(s.sends, key)) {
    // A new tab()'s first message is still on its way: there is nothing to queue behind yet.
    if (fresh) return;
    if (!act({ type: "hold", key, item }).ok) {
      toast(`The queue holds ${MAX_HELD} messages`);
      return;
    }
    clearDraft();
    return;
  }
  const wasDraft = get(threadList).find((t) => t.id === target.sessionId)?.status === "draft";
  if (target.sessionId && otherAgent && !wasDraft) toast(`${nameOf(agentOf(draft.model))} takes over this thread, with the conversation so far`);
  const resend = !!given?.resend && !fresh;
  // A resend adds no message to the thread, so nothing waits for one.
  act({ type: "begin", key, text: prompt, users: fresh ? 0 : usersOf(key) - (resend ? 1 : 0) });
  if (!given) forgetDraft(target);
  clearDraft();
  void host.scrollToBottom(true);
  try {
    if (resend && target.sessionId) {
      await api.resendLast({
        sessionId: target.sessionId,
        model: draft.model,
        cwd: where,
        effort: draft.effort,
        attachments: files,
        mode: get(permissionMode),
      });
    }
    const sid = resend && target.sessionId ? target.sessionId : await api.sendMessage({
      sessionId: fresh ? null : target.sessionId,
      model: draft.model,
      prompt,
      cwd: where,
      effort: draft.effort,
      attachments: files,
      mode: get(permissionMode),
      remote: place.remote,
      worktree: !target.sessionId && !place.remote ? draft.worktree : undefined,
    });
    act({ type: "started", key, sid });
    rememberModel(draft.model, draft.effort);
    if (fresh) patchTab(target.id, { sessionId: sid, title: (prompt || "New session").slice(0, 40) });
    else if (sid !== target.sessionId) patchTab(target.id, { sessionId: sid });
    if (get(activeId) === target.id) {
      s.shown = sid;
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
      host.composerChanged();
    }
    if (still) toast(`The queue holds ${MAX_HELD} messages`);
    else toastError(e);
  }
}

/** What the window knows of a session: the one on screen, or the list's. */
function metaOf(sid: string): SessionMeta | null {
  return (s.meta?.id === sid ? s.meta : get(threadList).find((x) => x.id === sid)) ?? null;
}

/** Where a message from this tab() runs: the remote or this PC, and in
 *  which host.folder() (a session's own, or the one picked for a new one). */
function placeOf(t: Tab): { remote: boolean; cwd: string } {
  const sid = t.sessionId;
  const remote = sid ? isRemote(sid) : !!get(remoteInfo) && (t.composer.remote ?? host.preferRemote());
  if (sid) return { remote, cwd: metaOf(sid)?.cwd ?? "" };
  return { remote, cwd: remote ? (t.composer.remoteCwd ?? "") : (t.cwd ?? "") };
}

function restore(sid: string, h: HeldItem) {
  const t = get(tabs).find((x) => x.id === h.tab) ?? get(tabs).find((x) => x.sessionId === sid);
  if (!t) return;
  t.composer = ensureComposer(t.composer);
  const c = t.composer;
  c.input = [h.text, c.input.trim()].filter(Boolean).join("\n\n");
  c.attachments = [...new Set([...h.files, ...c.attachments])];
  if (t.id === get(activeId)) {
    host.composerChanged();
  }
}

function unhold(sid: string, itemId?: string) {
  const { item } = act({ type: "take", key: sid, itemId });
  if (item) restore(sid, item);
}

/** Hands a queued message to the engine; the send state already counts it as isSending(). */
async function sendHeld(sid: string, h: HeldItem) {
  if (sid === s.shown) await reload();
  act({ type: "echo", key: sid, text: h.text, users: usersOf(sid) });
  if (sid === s.shown) void host.scrollToBottom(true);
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
      for (const t of get(tabs).filter((t) => t.sessionId === sid)) patchTab(t.id, { sessionId: id });
    }
    if (s.shown === sid) {
      s.shown = id;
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
  if (!s.shown || !isWorking(s.sends, s.shown)) return;
  const id = s.shown;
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

/** Stops the agent if it is at work and s.sends this queued message once it has let go. */
function sendHeldNow(itemId?: string) {
  if (!s.shown) return;
  const r = act({ type: "sendNow", key: s.shown, itemId });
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
  if (!s.shown) return;
  try {
    const m = await api.forkThread(s.shown);
    await refreshThreads();
    addTab(sessionTab(m.id, m.title || "Fork"));
    toast("Forked");
  } catch (e) {
    toastError(e);
  }
}

async function compact() {
  if (!s.shown) {
    toast("Nothing to compact yet");
    return;
  }
  const id = s.shown;
  s.compacting = true;
  let timer = 0;
  try {
    await Promise.race([
      (async () => {
        await api.compactThread(id);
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
    s.compacting = false;
  }
}

async function sideTask(fromHeld = false, itemId?: string) {
  const parent = s.shown;
  if (!parent || tab().kind !== "session" || !tab().sessionId) return;
  let text = "";
  let files: string[] = [];
  let taken: HeldItem | undefined;
  if (fromHeld) {
    taken = act({ type: "take", key: parent, itemId }).item;
    if (!taken) return;
    ({ text, files } = taken);
  } else {
    text = tab().composer.input.trim();
    files = host.contextFile() ? [...tab().composer.attachments, host.contextFile()] : [...tab().composer.attachments];
    if (!text) return;
    tab().composer.input = "";
    tab().composer.attachments = [];
    host.composerChanged();
  }
  const giveBack = () => {
    if (taken) act({ type: "putBack", key: parent, item: taken });
    else {
      tab().composer.input = [text, tab().composer.input].filter(Boolean).join("\n\n");
      tab().composer.attachments = [...files, ...tab().composer.attachments];
      host.composerChanged();
    }
  };
  if (!tab().composer.model) {
    toast("Pick a model first");
    host.openModels();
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
  const where = aimed.folder || (host.remoteOn() ? (s.meta?.cwd ?? "") : host.folder());
  const prompt = [aimed.text, sideBrief(s.meta?.title || tab().title, eventsNow(), aimed.title, parent)].filter(Boolean).join("\n\n");
  const id = await api.sendMessage({
    sessionId: null,
    model: tab().composer.model,
    prompt,
    cwd: where,
    effort: tab().composer.effort,
    attachments: files,
    mode: get(permissionMode),
    remote: host.remoteOn(),
    parent,
  });
  act({ type: "started", key: id, sid: id });
  void refreshThreads();
  const busySame = !aimed.folder && isWorking(s.sends, parent);
  toast(busySame ? "Side session started in this host.folder() too: the two may edit the same files" : `Side session started${aimed.title ? ` in ${aimed.title}` : ""}`);
  return id;
}

async function sendReply(text: string) {
  if (isSending() || isStreaming()) return;
  await sendText(tab(), text);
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


async function rewindTo(nth: number, text: string) {
  const from = s.shown;
  const target = tab();
  if (!from || target.kind !== "session") return;
  try {
    const m = await api.rewindThread(from, nth);
    patchTab(target.id, { sessionId: m.id, title: m.title });
    if (get(activeId) === target.id) {
      clearLive();
      s.shown = m.id;
      await reload();
    }
    tab().composer.input = text;
    host.composerChanged();
    host.focusComposer();
    void refreshThreads();
    toast("Rewound. Change the message and send; the full conversation stays in the thread.");
  } catch (e) {
    toastError(e);
  }
}

// Start on a draft: its brief goes as the first message, on the model in
// the composer; the plan it carries stays on the session.
function startDraft() {
  if (!s.meta || s.meta.status !== "draft" || isSending()) return;
  if (s.meta.brief?.trim()) void sendText(tab(), s.meta.brief);
  else void send();
}

function retryLast() {
  const last = [...eventsNow()].reverse().find((e) => e.kind === "user");
  if (!last || last.kind !== "user" || isStreaming() || isSending()) return;
  // Resend the files the message carried, not just its words.
  const text = last.text
    .replace(/\n?\[attached: [^\]]+\]/, "")
    .replace(/\n*<side-task[^>]*>[\s\S]*?<\/side-task>\n*/, "")
    .trimEnd();
  void sendText(tab(), text, attachedPaths(last.text), true);
}

async function remove(id: string) {
  const title = get(threadList).find((t) => t.id === id)?.title || s.meta?.title || "this session";
  const ok = await ask(`Delete "${title}" and its transcript?`, { title: "Delete session", kind: "warning" }).catch(() => false);
  if (!ok) return;
  try {
    await api.deleteThread(id);
    act({ type: "deleted", key: id });
    const open = get(tabs).filter((t) => t.sessionId === id).map((t) => t.id);
    for (const tid of open) closeTab(tid);
    void refreshThreads();
    toast("Session deleted");
  } catch (e) {
    toastError(e);
  }
}

/** Pins a session to the top of the session manager; s.shown at once, undone if saving fails. */
async function pinSession(id: string, pinned: boolean) {
  const was = get(threadList).find((t) => t.id === id)?.pinned ?? false;
  const put = (on: boolean) => (threadList.set(get(threadList).map((t) => (t.id === id ? { ...t, pinned: on } : t))));
  put(pinned);
  try {
    await api.setPinned(id, pinned);
  } catch (e) {
    put(was);
    toastError(e);
  }
}

async function clearFinishedSessions() {
  const idle = get(threadList).filter((t) => !isWorking(s.sends, t.id));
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
    const kept = new Set(get(threadList).map((t) => t.id));
    for (const t of idle.filter((t) => !kept.has(t.id))) act({ type: "deleted", key: t.id });
    for (const t of get(tabs).filter((t) => t.sessionId && !kept.has(t.sessionId))) closeTab(t.id);
    toast(count ? `Cleared ${count} sessions` : "Sessions cleared");
  } catch (e) {
    toastError(e);
  }
}

// Text arrives in bursts; it is s.shown at an even pace measured in time,
// not frames: at least 600 characters a second, faster when behind so the
// backlog clears in about a tenth of a second. Same speed at 60 or 120Hz.
let revealAt = 0;
function revealLive(now: number) {
  revealing = 0;
  if (!s.live.pending) return;
  const dt = Math.min(64, revealAt ? now - revealAt : 16);
  revealAt = now;
  s.live = reveal(s.live, Math.max(Math.ceil(dt * 0.6), Math.ceil((s.live.pending.length * dt) / 100)));
  if (s.live.pending) revealing = requestAnimationFrame(revealLive);
  else revealAt = 0;
}

const titleOf = (session: string) => get(threadList).find((t) => t.id === session)?.title || "Agent";

interface News {
  /** What is waited for; it goes from the screen once that is answered. */
  key?: string;
  news: "needs" | "done" | "problem";
  /** What a notification says, for when they are in another app. */
  away: NoticeText;
  answer?: Told["answer"];
  opened?: Told["opened"];
  /** Rings at the end, also in front (Ask Parzi). */
  bell?: boolean;
}

/** Tells the person about an agent they are not looking at. In another app
 *  they get a notification they can answer. With Parzi in front:
 *  - "needs": an approval, question or request. A toast that goes once
 *    it is answered, and a short tone.
 *  - "done": a run finished. Only its tab says so.
 *  - "problem": an error or a spending pause. A toast.
 *  A subagent's finish or error is news for the agent that started it,
 *  not the person. */
async function announce(session: string, what: string, n: News) {
  const needs = n.news === "needs";
  const child = get(threadList).some((t) => t.id === session && t.parent_id);
  if (child && !needs) return;
  const told = await tell({
    ...n.away,
    id: n.key ?? `run:${session}`,
    session,
    title: titleOf(session),
    about: needs ? "needs" : "ends",
    answer: n.answer,
    opened: n.opened,
  });
  if (told === "sent" || told === "gone") return;
  if (n.bell) ring(n.news === "done");
  if (told === "off") {
    if (needs) ring(false);
    return;
  }
  if ((session === s.shown && tab().kind === "session") || n.news === "done") return;
  // The side column lists what is waiting; a toast would say it twice.
  if (!host.infoShown()) keyedToast(n.key ?? `news:${session}`, `${titleOf(session)} ${what}`, { session, ms: needs ? 10000 : 6000 });
  if (needs) ring(false);
}

/** A run ended for good: no queued message follows it, and no helper of
 *  this session works on, whose end will wake it again. */
async function announceEnd(session: string, end: "done" | "failed" | "paused", error: string, bell: boolean) {
  if (end === "done" && get(threadList).some((t) => t.parent_id === session && isWorking(s.sends, t.id))) return;
  // Its last words are on the session once the list is read again.
  await refreshThreads();
  if (isWorking(s.sends, session)) return;
  const said = get(threadList).find((t) => t.id === session)?.last_run?.summary ?? "";
  const what = end === "done" ? "finished" : end === "paused" ? "paused at its spending limit" : "stopped with an error";
  await announce(session, what, { news: end === "done" ? "done" : "problem", away: endedNotice(end, end === "failed" ? error || said : end === "done" ? said : ""), bell });
}

/** Answers from a notification. A refusal (too late) is the notification's to tell. */
async function answerAway(key: string, session: string, text: string) {
  await api.answerQuestion(key, session, text).finally(() => settle(key));
}

/** Marks a run's end on its tab() until the session is opened. */
function markEnded(session: string, mark: SessionMark) {
  if (session === s.shown && tab().kind === "session") return;
  s.unseen = { ...s.unseen, [session]: mark };
}

function settle(key: string) {
  keyedToast(key, null);
  forget(key);
  s.approvals = s.approvals.filter((a) => a.key !== key);
  s.questions = s.questions.filter((q) => q.key !== key);
  s.requests = s.requests.filter((r) => r.key !== key);
}

const stopped = (error: string) => {
  const t = (error ?? "").trim().toLowerCase();
  return !!t && t.length <= 100 && (t.includes("cancelled") || t.includes("canceled"));
};

function onEvent(e: UiEvent) {
  if (e.kind === "approval") {
    const fresh = !s.approvals.some((a) => a.key === e.key);
    s.approvals = [...s.approvals.filter((a) => a.key !== e.key), { key: e.key, session: e.session, call: e.call }];
    if (fresh)
      void announce(e.session, `needs your approval: ${e.call?.label || e.call?.name || "an action"}`, {
        key: e.key,
        news: "needs",
        away: approvalNotice(e.call),
        answer: (action) => api.approveTool(e.key, e.session, action === "allow").finally(() => settle(e.key)),
      });
    return;
  }
  if (e.kind === "question") {
    const fresh = !s.questions.some((q) => q.key === e.key);
    s.questions = [...s.questions.filter((q) => q.key !== e.key), { key: e.key, session: e.session, question: e.question, options: e.options, details: e.details, multi: e.multi }];
    const options = e.options ?? [];
    if (fresh)
      void announce(e.session, `asks: ${e.question || "a question"}`, {
        key: e.key,
        news: "needs",
        away: questionNotice(e.question ?? "", options, e.multi),
        answer: (action, text) => answerAway(e.key, e.session, action === "reply" ? text : (options[Number(action.replace("option:", ""))] ?? "")),
      });
    return;
  }
  if (e.kind === "request") {
    const fresh = !s.requests.some((r) => r.key === e.key);
    s.requests = [...s.requests.filter((r) => r.key !== e.key), { key: e.key, session: e.session, request: e.request, kind: e.req_kind }];
    if (fresh)
      void announce(e.session, `needs something from you: ${e.request || "a request"}`, {
        key: e.key,
        news: "needs",
        away: requestNotice(e.request ?? "", e.req_kind),
        answer: (_, text) => answerAway(e.key, e.session, text),
      });
    return;
  }
  if (e.kind === "expired") {
    settle(e.key);
    return;
  }
  if (e.kind === "done" || e.kind === "error" || e.kind === "paused") {
    if (e.session !== s.shown) dropCachedThread(e.session);
    for (const k of [...s.approvals, ...s.questions, ...s.requests].filter((x) => x.session === e.session).map((x) => x.key)) settle(k);
    void refreshThreads();
    const outcome: Outcome =
      e.kind === "done" ? "done" : e.kind === "paused" ? "paused" : stopped(e.error) ? "stopped" : /exited before/i.test(e.error) ? "exited" : "failed";
    const was = isWorking(s.sends, e.session);
    // A finished run s.sends the next queued message (sendHeld reloads first).
    const next = act({ type: "ended", key: e.session, outcome }).effects.some((fx) => fx.do === "deliver");
    if (e.session === s.shown) {
      if (next) clearLive();
      else {
        // The turn on screen ends once its saved message is in place: ending
        // it first drops the working line and the s.live fold while the reply
        // still shows, then the saved message pops in.
        const id = e.session;
        if (was) s.closing = id;
        void reload(clearLive).finally(() => {
          if (s.closing === id) s.closing = "";
        });
      }
    }
    const bell = bellFor.delete(e.session);
    if (e.kind === "paused") {
      void announceEnd(e.session, "paused", "", bell);
      markEnded(e.session, "waiting");
    } else if (e.kind === "done") {
      if (!next) void announceEnd(e.session, "done", "", bell);
      markEnded(e.session, "done");
    } else if (!stopped(e.error)) {
      // A stop someone asked for (the person, or a parent agent) is not an error.
      void announceEnd(e.session, "failed", e.error ?? "", bell);
      markEnded(e.session, "failed");
    }
    return;
  }
  // The session changed outside a step (a plan proposed): read it again.
  if (e.kind === "refreshed") {
    if (e.session !== s.shown) dropCachedThread(e.session);
    void renamed(e.session);
    if (e.session === s.shown) void reload();
    return;
  }
  if (e.kind !== "context") act({ type: "activity", key: e.session });
  if (e.kind === "tool_result" && e.name === "session.rename" && e.ok) void renamed(e.session);
  if (e.kind === "tool_result" && (e.name === "project.switch" || e.name === "project.create") && e.ok) void moved(e.session);
  if (e.session !== s.shown) return;
  if (e.kind === "text") {
    s.live = addText(s.live, e.text, e.upto);
    if (!revealing) revealing = requestAnimationFrame(revealLive);
  } else if (e.kind === "reasoning") {
    s.live = addReasoning(s.live, e.text);
  } else if (e.kind === "artifact") {
    s.live = addEvent(s.live, { kind: "artifact", id: e.id, title: e.title, artifact_kind: e.artifact_kind, version: e.version, payload: e.payload, at: Math.floor(Date.now() / 1000) });
  } else if (e.kind === "todo") {
    // The store keeps the plan card in the same place; it is not s.shown.
    s.live = addEvent(s.live, { kind: "widget", fence: "parzi-todo", payload: e.todo });
  } else if (e.kind === "tool_call") {
    s.live = addCall(s.live, e.id, e.name, e.args);
  } else if (e.kind === "tool_result") {
    s.live = addResult(s.live, e.id, e.name, e.ok, e.ms, e.output ?? "");
  } else if (e.kind === "context") {
    s.context = { used: e.used, limit: e.limit };
  } else if (e.kind === "notice") {
    if (freshNotice(e.session, e.text)) toast(e.text);
  }
}

export {
  act, aimAt, announce, answerProposal, clearFinishedSessions, clearLive, compact, dropCachedThread, dropQueued, fillDraft, forgetDraft, fork, keepDraft,
  launchSide, markEnded, metaOf, moveQueued, noteThreads, onEvent, persistDrafts, pinSession, placeOf, refreshThreads, relocated, reload, remove, renamed,
  resumeQueue, retryLast, rewindTo, send, sendHeldNow, sendReply, sendText, settle, settleProposal, sideBrief, showDraft, showSession, sideTask, startDraft, stop, unhold,
};
