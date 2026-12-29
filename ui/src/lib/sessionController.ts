import { ask } from "@tauri-apps/plugin-dialog";
import { get, writable } from "svelte/store";
import { api, brain, type AgentRequest, type ChatEvent, type Question, type SessionMeta, type UiEvent } from "./api";
import type { SessionMark } from "./activity";
import { draftAt, draftKey, dropDraftAt, flushDrafts, keepDraftAt } from "./drafts";
import { attachedPaths, saidIn, withAttached } from "./format";
import { flushHeld, loadHeld, MAX_HELD, saveHeld, stillWorking, type HeldItem } from "./held";
import type { Approval } from "./live";
import { applyRun, emptyLive, isUnsaved, pacer, reconcile, sameEvents, type Live } from "./liveEvents";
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
import { part } from "./storePart";
import { activeId, activeTab, addTab, closeTab, patchTab, tabs } from "./tabStore";
import { ensureComposer, rememberModel, sessionTab, type Tab } from "./tabs";
import { coalesce } from "./threadList";
import { keyedToast, toast, toastError } from "./toast";

/** The session on screen and every run behind it: what the thread holds,
 *  the turn streaming in, what waits on the person (approvals, questions,
 *  requests), sending, queueing, stopping, rewinding and retrying,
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
  /** The session being summarised, "" when none is. */
  compacting: string;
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
  compacting: "",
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

/** The parts a side chat follows: they speak up only when they change, not
 *  with every word of the reply in front. */
export const sendsNow = part(session, (all) => all.sends);
export const approvalsNow = part(session, (all) => all.approvals);
export const questionsNow = part(session, (all) => all.questions);
export const requestsNow = part(session, (all) => all.requests);
export const compactingNow = part(session, (all) => all.compacting);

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

/** A chat drawn beside the one in front (a side chat). It keeps its own
 *  messages; what happens to its session reaches it here. */
export interface ChatView {
  /** It is on screen, not in a pane that is shut. */
  visible(): boolean;
  /** User messages it has from the store. */
  users(): number;
  /** Reads its session again. With `swap`, what the turn streamed makes way for what was saved. */
  reload(swap: boolean): Promise<void>;
  event(e: UiEvent): void;
  /** Its session goes on under another id. */
  moved(id: string): void;
}
const views = new Map<string, ChatView>();

/** Follows `id` for a side chat; returns the undo. */
export function watchChat(id: string, view: ChatView): () => void {
  views.set(id, view);
  if (view.visible()) seen(id);
  return () => {
    if (views.get(id) === view) views.delete(id);
  };
}

/** The person has this session in front of them, in its tab or a side chat. */
const lookedAt = (id: string): boolean => (id === s.shown && tab().kind === "session") || !!views.get(id)?.visible();

/** Someone opened it: how its last run ended is no news any more. */
function seen(id: string) {
  sawSession(id);
  if (s.unseen[id]) s.unseen = Object.fromEntries(Object.entries(s.unseen).filter(([k]) => k !== id));
}

/** Reads a session again wherever it is drawn. */
async function reloadChat(id: string, swap: boolean): Promise<void> {
  await Promise.all([id === s.shown ? reload(swap ? clearLive : undefined) : undefined, views.get(id)?.reload(swap)]);
}

/** The remote is back: its sessions on screen are read again. */
export function reloadRemote() {
  for (const id of new Set([s.shown ?? "", ...views.keys()])) if (isRemote(id)) void reloadChat(id, false);
}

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

const pace = pacer(
  () => s.live,
  (live) => (s.live = live),
);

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

function fillDraft(t: Tab) {
  const c = t.composer;
  if (t.kind !== "session" || c.input.trim() || c.attachments.length) return;
  const d = draftAt(draftKey(t));
  if (!d) return;
  c.input = d.input;
  c.attachments = [...d.attachments];
}

function keepDraft(t: Tab | undefined, d: { input: string; attachments: string[] }) {
  if (t?.kind === "session") keepDraftAt(draftKey(t), d);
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
  pace.stop();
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
  seen(id);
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
    pace.go();
  }
}
/** User messages the store had for a session when last read. */
function usersOf(id: string): number {
  if (id === s.shown) return usersIn(s.stored);
  return views.get(id)?.users() ?? usersIn(threadCache.get(id)?.events ?? []);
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

/** The Environment card moved the session to another folder or project. */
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

type Message = Omit<HeldItem, "id">;

interface HandOver {
  /** The words are the session's last message, already in the thread: the
   *  engine sends it again without recording it twice. */
  resend?: boolean;
  /** The session a new one sits beside. */
  parent?: string;
  worktree?: string;
  /** Goes to the agent with the message; the thread doesn't show it. */
  brief?: string;
}

type Sent = { went: "sent"; sid: string } | { went: "held" } | { went: "full" } | { went: "failed"; error: unknown };

/** Hands a message to the engine, or queues it while the session is at
 *  work. `sid` is null for a session this message starts, kept under `key`
 *  until it has an id. */
async function handOver(key: string, sid: string | null, m: Message, o: HandOver = {}): Promise<Sent> {
  if (isBusy(s.sends, key)) return act({ type: "hold", key, item: m }).ok ? { went: "held" } : { went: "full" };
  // The engine resends only on this PC; elsewhere it goes as a new message.
  const again = !!o.resend && !!sid && !m.remote;
  const shown = withAttached(m.text, m.files);
  act({ type: "begin", key, text: shown, users: sid ? usersOf(key) : 0, again });
  const args = { model: m.model, cwd: m.cwd, effort: m.effort, attachments: m.files, mode: m.mode };
  try {
    if (again) await api.resendLast({ sessionId: sid, ...args });
    const to = again
      ? sid
      : await api.sendMessage({
          sessionId: sid,
          prompt: [m.text, o.brief].filter(Boolean).join("\n\n"),
          remote: m.remote,
          parent: o.parent,
          worktree: o.worktree,
          ...args,
        });
    act({ type: "started", key, sid: to });
    void refreshThreads();
    return { went: "sent", sid: to };
  } catch (error) {
    // The engine is still letting go of the last run: the message waits in the queue.
    const still = !!sid && stillWorking(error);
    const kept = act({ type: "failed", key, item: still ? m : undefined, stillWorking: still }).ok;
    if (!still) return { went: "failed", error };
    console.info("queue: still working; the message stays queued", { session: key });
    return { went: kept ? "held" : "full" };
  }
}

export const QUEUE_FULL = `The queue holds ${MAX_HELD} messages`;

/** Sends from a side chat, whose pane tab `item` stands for its session until it has one. */
export async function sendSide(item: string, sid: string, m: Omit<Message, "tab">, o: HandOver = {}): Promise<Sent> {
  const key = sid || tabKey(item);
  // Its first message is still on its way: there is nothing to queue behind yet.
  if (!sid && isBusy(s.sends, key)) return { went: "full" };
  return handOver(key, sid || null, { tab: item, ...m }, o);
}

/** Sends the composer's draft, or given words from a tab() (sendText). */
async function send(given?: { target: Tab; text: string; files: string[]; resend?: boolean }) {
  const target = given?.target ?? tab();
  target.composer = ensureComposer(target.composer);
  const draft = target.composer;
  const prompt = (given ? given.text : draft.input).trim();
  const files = given ? given.files : [...draft.attachments];
  if (!given && host.contextFile() && target.id === get(activeId)) files.push(host.contextFile());
  // The file open beside the chat is no message of its own.
  if (!prompt && !(given ? given.files : draft.attachments).length) return;
  /** Empties the composer, when it was the draft that went. */
  const clearDraft = () => {
    if (given) return;
    dropDraftAt(draftKey(target));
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
  const place = placeOf(target);
  const agentOf = (model: string) => model.split("/")[0];
  const sessionModel = get(threadList).find((t) => t.id === target.sessionId)?.model ?? "";
  // Another agent takes the same thread over (parzi-runtime route): the
  // session and its history stay, the new agent is handed the conversation.
  const otherAgent = !!sessionModel && !!draft.model && agentOf(sessionModel) !== agentOf(draft.model);
  const fresh = !target.sessionId;
  const key = target.sessionId ?? tabKey(target.id);
  const item: Message = { tab: target.id, text: prompt, files, model: draft.model, effort: draft.effort, mode: get(permissionMode), cwd: place.cwd, remote: place.remote };
  const busy = isBusy(s.sends, key);
  // A new tab()'s first message is still on its way: there is nothing to queue behind yet.
  if (busy && fresh) return;
  const wasDraft = get(threadList).find((t) => t.id === target.sessionId)?.status === "draft";
  if (!busy && target.sessionId && otherAgent && !wasDraft) toast(`${nameOf(agentOf(draft.model))} takes over this thread, with the conversation so far`);
  const going = handOver(key, target.sessionId ?? null, item, { resend: given?.resend, worktree: fresh && !place.remote ? draft.worktree : undefined });
  clearDraft();
  if (!busy) void host.scrollToBottom(true);
  const sent = await going;
  if (sent.went === "held") return;
  if (sent.went === "sent") {
    rememberModel(draft.model, draft.effort);
    if (fresh) patchTab(target.id, { sessionId: sent.sid, title: (prompt || "Picture").slice(0, 40) });
    else if (sent.sid !== target.sessionId) patchTab(target.id, { sessionId: sent.sid });
    if (get(activeId) === target.id) {
      s.shown = sent.sid;
      await reload();
    }
    return;
  }
  // What failed goes back to the composer, unless the person is already
  // typing something else there. The open file goes along by itself again.
  if (!draft.input.trim() && !draft.attachments.length) {
    draft.input = prompt;
    draft.attachments = files.filter((f) => given || f !== host.contextFile());
    host.composerChanged();
  }
  if (sent.went === "full") toast(QUEUE_FULL);
  else toastError(sent.error);
}

/** What the window knows of a session: the one on screen, or the list's. */
function metaOf(sid: string): SessionMeta | null {
  return (s.meta?.id === sid ? s.meta : get(threadList).find((x) => x.id === sid)) ?? null;
}

/** Where a message from this tab() runs: the remote or this PC, and in
 *  which folder (a session's own, or the one picked for a new one). */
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

/** Takes a message out of a session's queue. */
export function takeHeld(sid: string, itemId?: string): HeldItem | undefined {
  return act({ type: "take", key: sid, itemId }).item;
}

function unhold(sid: string, itemId?: string) {
  const item = takeHeld(sid, itemId);
  if (item) restore(sid, item);
}

/** Hands a queued message to the engine; the send state already counts it as isSending(). */
async function sendHeld(sid: string, h: HeldItem) {
  // The turn before it stays on screen until what it saved is in.
  await reloadChat(sid, true);
  act({ type: "echo", key: sid, text: withAttached(h.text, h.files), users: usersOf(sid) });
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
      views.get(sid)?.moved(id);
      if (s.shown === sid) s.shown = id;
    }
    await reloadChat(id, false);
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

/** Stops a session's run. What it wrote stays on screen until the saved
 *  words are read back (stopSession). */
function stop(id = s.shown ?? "") {
  act({ type: "stop", key: id });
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
function sendHeldNow(itemId?: string, id = s.shown ?? "") {
  act({ type: "sendNow", key: id, itemId });
}

/** Carries out a stop: the engine's kill returns once the run is gone. */
async function stopSession(id: string) {
  try {
    await api.killRun(id);
  } catch (e) {
    toastError(e);
  }
  // A message that goes out now reads the session again itself (sendHeld).
  if (!act({ type: "stopped", key: id }).effects.length) await reloadChat(id, true);
  void refreshThreads();
}

async function compact(id = s.shown ?? "") {
  if (!id) {
    toast("Nothing to compact yet");
    return;
  }
  if (s.compacting) return;
  s.compacting = id;
  let timer = 0;
  try {
    await Promise.race([
      (async () => {
        await api.compactThread(id);
        await reloadChat(id, false);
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
    s.compacting = "";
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
    files = [...tab().composer.attachments];
    if (!text && !files.length) return;
    if (host.contextFile()) files.push(host.contextFile());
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
  toast(busySame ? "Side session started in this folder too: the two may edit the same files" : `Side session started${aimed.title ? ` in ${aimed.title}` : ""}`);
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

async function rewindTo(nth: number, text: string, files: string[]) {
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
    target.composer.input = text;
    target.composer.attachments = files;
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
  void sendText(tab(), saidIn(last.text), attachedPaths(last.text), true);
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

/** Pins a session to the top of the session manager; shown at once, undone if saving fails. */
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
  if (lookedAt(session) || n.news === "done") return;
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
  if (lookedAt(session)) return;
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
    // A finished run sends the next queued message (sendHeld reloads first).
    const next = act({ type: "ended", key: e.session, outcome }).effects.some((fx) => fx.do === "deliver");
    if (!next) void views.get(e.session)?.reload(true);
    if (e.session === s.shown && !next) {
      // The turn on screen ends once its saved message is in place: ending
      // it first drops the working line and the live fold while the reply
      // still shows, then the saved message pops in.
      const id = e.session;
      if (was) s.closing = id;
      void reload(clearLive).finally(() => {
        if (s.closing === id) s.closing = "";
      });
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
    void reloadChat(e.session, false);
    return;
  }
  if (e.kind !== "context") act({ type: "activity", key: e.session });
  if (e.kind === "tool_result" && e.name === "session.rename" && e.ok) void renamed(e.session);
  if (e.kind === "tool_result" && (e.name === "project.switch" || e.name === "project.create") && e.ok) void moved(e.session);
  views.get(e.session)?.event(e);
  if (e.kind === "notice" && lookedAt(e.session) && freshNotice(e.session, e.text)) toast(e.text);
  if (e.session !== s.shown) return;
  if (e.kind === "context") {
    s.context = { used: e.used, limit: e.limit };
    return;
  }
  const live = applyRun(s.live, e);
  if (live !== s.live) s.live = live;
  pace.go();
}

export {
  act, aimAt, announce, answerProposal, clearFinishedSessions, clearLive, compact, dropCachedThread, dropQueued, fillDraft, keepDraft,
  launchSide, markEnded, metaOf, moveQueued, noteThreads, onEvent, persistDrafts, pinSession, placeOf, refreshThreads, relocated, reload, remove, renamed,
  resumeQueue, retryLast, rewindTo, send, sendHeldNow, sendReply, sendText, settle, settleProposal, sideBrief, showDraft, showSession, sideTask, startDraft, stop, unhold,
};
