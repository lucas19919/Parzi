<script lang="ts" context="module">
  import type { ChatEvent as Seen } from "./api";
  /** The last messages each side chat showed, by session; a handful, newest last. */
  const lastSeen = new Map<string, Seen[]>();
  const KEEP_SEEN = 12;
  function remember(session: string, events: Seen[]) {
    if (!events.length) return;
    lastSeen.delete(session);
    lastSeen.set(session, events);
    while (lastSeen.size > KEEP_SEEN) lastSeen.delete(lastSeen.keys().next().value as string);
  }
  /** What each side chat's agent may do, picked in it, while the app runs. */
  const permissionOf = new Map<string, string>();
</script>

<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import Icon from "./Icon.svelte";
  import Omnibar from "./Omnibar.svelte";
  import { board } from "./providerStore";
  import Thread from "./Thread.svelte";
  import ToEnd from "./ToEnd.svelte";
  import { api, type ChatEvent, type UiEvent } from "./api";
  import { heldRowsOf } from "./appRules";
  import { draftAt, keepDraftAt, sideDraftKey } from "./drafts";
  import { follower } from "./follow";
  import { attachedPaths, saidIn } from "./format";
  import { asksOf, waits } from "./live";
  import { applyRun, emptyLive, pacer, reconcile, sameEvents, type Live } from "./liveEvents";
  import { DUR, EASE_OUT } from "./motion";
  import { paneChatModel, paneChatStarted, showTerminal, sideQuotes } from "./paneStore";
  import { nameOf } from "./providerRows";
  import { addQuote, splitQuoted, withQuotes, type Quote } from "./quotes";
  import { isRemote, remoteBoard } from "./remote";
  import { echoOf, isPaused, isWorking, tabKey } from "./sendState";
  import {
    QUEUE_FULL, act, approvalsNow, compact, compactingNow, dropQueued, eventsNow, moveQueued, noteThreads, permissionMode, questionsNow, refreshThreads, requestsNow,
    resumeQueue, sendHeldNow, sendSide, sendsNow, settle, settleProposal, sideBrief, stop, takeHeld, threadList, watchChat,
  } from "./sessionController";
  import { settledHeight } from "./settledHeight";
  import type { PaneItem } from "./sidePane";
  import { terminalList } from "./terminals";
  import { toastError } from "./toast";
  import { tooltip } from "./tooltip";

  /** A side chat in the pane: a second conversation beside the session, for
   *  a quick question that should not go into the main thread. Its first
   *  message carries a brief of what the session was asked and last said,
   *  and starts a child session of it; the rest go to that session.
   *  Sending, queueing and stopping are the session's own
   *  (lib/sessionController), so they go on while another tab is in front;
   *  this only draws one chat and holds its composer. */
  /** This chat's pane tab: its session, and the model picked in it. */
  export let item: PaneItem;
  /** The session this chat sits beside. */
  export let parent = "";
  export let parentTitle = "";
  export let model = "";
  export let effort = "";
  export let folder = "";
  /** What the thread starts with before its own session: a subagent's
   *  request and answer. The first message is briefed on these. */
  export let seed: ChatEvent[] = [];
  /** The seed is still being answered. */
  export let seedRunning = false;

  const dispatch = createEventDispatcher<{ open: { session: string }; settings: { section: string } }>();
  const id = item.id;

  $: session = item.session ?? "";
  $: key = session || tabKey(id);
  $: meta = session ? ($threadList.find((t) => t.id === session) ?? null) : null;
  // It runs where the session beside it does, in that session's folder.
  $: beside = $threadList.find((t) => t.id === parent) ?? null;
  $: remote = isRemote(session || parent);
  $: cwd = remote ? (meta?.cwd ?? beside?.cwd ?? "") : folder;

  // What this chat showed last time, so opening it again draws its messages
  // in the first frame instead of an empty pane that fills a moment later.
  let stored: ChatEvent[] = (item.session && lastSeen.get(item.session)) || [];
  let live: Live = emptyLive();
  const pace = pacer(
    () => live,
    (next) => (live = next),
  );
  /** The turn that ended stays as it is until what it saved is read. */
  let closing = false;
  let error = "";
  let root: HTMLElement;
  let scroller: HTMLElement | null = null;
  let moreBelow = false;
  const follow = follower((below) => (moreBelow = below));
  let omnibar: Omnibar;

  const draftKey = sideDraftKey(id);
  const draft = draftAt(draftKey);
  let text = draft?.input ?? "";
  let attachments: string[] = [...(draft?.attachments ?? [])];
  let quotes: Quote[] = [...(draft?.quotes ?? [])];
  $: keepDraftAt(draftKey, { input: text, attachments, quotes });
  let permission = permissionOf.get(id) ?? get(permissionMode);
  $: permissionOf.set(id, permission);
  let askHeight = 0;

  // Its own model and effort: the one picked here before, else the one its
  // chat last ran on (load), else the session's composer. Never the
  // session's composer again once it has its own: a redraw used to send the
  // next message to whatever the session was set to.
  let chatModel = item.model || model;
  let chatEffort = item.effort || effort;
  let ownModel = !!item.model;
  // Drawn before the session's composer knew its model (a restart with an
  // unused chat open): taken once it does.
  $: if (!chatModel && model) {
    chatModel = model;
    chatEffort = chatEffort || effort;
  }
  $: keepModel(chatModel, chatEffort);
  function keepModel(m: string, e: string) {
    if (!m || (m === item.model && e === item.effort)) return;
    // Still the session's composer's: not a choice made here.
    if (!ownModel && m === model && e === effort) return;
    ownModel = true;
    paneChatModel(id, m, e);
  }

  $: working = isWorking($sendsNow, key) || closing;
  $: echo = echoOf($sendsNow, key)?.text ?? null;
  $: events = withEcho(seed, stored, echo);
  function withEcho(before: ChatEvent[], saved: ChatEvent[], sent: string | null): ChatEvent[] {
    if (sent === null) return before.length ? [...before, ...saved] : saved;
    return [...before, ...saved, { kind: "user", text: sent }];
  }
  $: asks = asksOf(session, { approvals: $approvalsNow, questions: $questionsNow, requests: $requestsNow, terminals: $terminalList, meta });
  $: provider = (meta?.model || chatModel).split("/")[0];
  $: queue = heldRowsOf($sendsNow.queue[session] ?? []);
  $: compacting = !!session && $compactingNow === session;
  $: hint = compacting ? "Summarising the conversation…" : asks.proposal ? "Say what to change, or accept the plan above" : quotes.length || working ? "" : "Ask a question";

  // A slow agent that is not running starts with the first words of a message, not once it is sent.
  $: startAhead(!!text.trim());
  function startAhead(typing: boolean) {
    if (typing && !working && !remote && chatModel) void api.warmAgent(chatModel.split("/")[0], session).catch(() => {});
  }

  let unwatch = () => {};
  let loadedFor = "";
  $: if (session !== loadedFor) attend(session);
  function attend(to: string) {
    unwatch();
    unwatch = () => {};
    loadedFor = to;
    if (!to) {
      stored = [];
      clearLive();
      return;
    }
    unwatch = watchChat(to, {
      visible: () => !!root?.offsetWidth,
      users: () => stored.filter((e) => e.kind === "user").length,
      reload,
      event: onEvent,
      moved: (next) => paneChatStarted(id, next),
    });
    void reload(false);
  }

  function clearLive() {
    pace.stop();
    live = emptyLive();
  }

  async function reload(swap: boolean) {
    const at = session;
    if (swap && live.events.length) closing = true;
    const got = await api.getThread(at).catch(() => null);
    if (at !== session) return;
    closing = false;
    if (!got) {
      if (swap) clearLive();
      return;
    }
    const [m, saved] = got;
    if (!ownModel && m.model) {
      chatModel = m.model;
      chatEffort = m.effort || chatEffort;
    }
    const r = reconcile(saved, live);
    const arriving = !stored.length && !live.events.length && echo === null && r.stored.length > 0;
    stored = sameEvents(stored, r.stored);
    if (swap) clearLive();
    else {
      live = r.live;
      pace.go();
    }
    act({ type: "stored", key: at, users: stored.filter((e) => e.kind === "user").length });
    noteThreads([m]);
    remember(at, stored);
    if (!arriving) return;
    // First sight of this chat's messages: they fade in at the bottom rather
    // than appear at the top and jump down.
    await tick();
    follow.toBottom();
    scroller?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: DUR, easing: EASE_OUT });
  }

  function onEvent(e: UiEvent) {
    const next = applyRun(live, e);
    if (next !== live) live = next;
    pace.go();
  }

  async function say(prompt: string, files: string[], resend = false): Promise<boolean> {
    if (!chatModel) {
      error = "Pick a model first.";
      omnibar?.openModels();
      return false;
    }
    error = "";
    const brief = session ? "" : sideBrief(parentTitle, seed.length ? seed : eventsNow(), "", parent);
    const queued = working;
    const going = sendSide(
      id,
      session,
      { text: prompt, files, model: chatModel, effort: chatEffort, mode: permission, cwd, remote },
      { resend, brief, parent: session ? undefined : parent || undefined },
    );
    if (!queued) void tick().then(() => follow.toBottom(true));
    const sent = await going;
    if (sent.went === "sent") {
      if (sent.sid !== session) paneChatStarted(id, sent.sid);
      else void reload(false);
    } else if (sent.went === "full") error = session ? QUEUE_FULL : "";
    else if (sent.went === "failed") error = String(sent.error);
    return sent.went === "sent" || sent.went === "held";
  }

  async function send() {
    const asked = text.trim();
    if (!asked && !attachments.length) return;
    // Words sent while a plan waits answer it: the card goes, the words go to the agent.
    if (asks.proposal && !(await settleProposal(session, false))) return;
    const was = { text: asked, quotes, attachments };
    text = "";
    quotes = [];
    attachments = [];
    if (await say(withQuotes(asked, was.quotes), was.attachments)) return;
    if (text.trim() || attachments.length || quotes.length) return;
    ({ text, quotes, attachments } = was);
  }

  /** A message of yours back in the composer, to change and send again. */
  function edit(t: string, qs: Quote[] = [], files: string[] = []) {
    text = t;
    quotes = qs;
    attachments = files;
    omnibar?.focus();
  }

  /** A queued message back in the composer, in front of what is typed. */
  function unhold(itemId: string) {
    const held = takeHeld(session, itemId);
    if (!held) return;
    const said = splitQuoted(held.text);
    edit([said.text, text.trim()].filter(Boolean).join("\n\n"), said.quotes.reduce(addQuote, quotes), [...new Set([...held.files, ...attachments])]);
  }

  /** Takes a message back: the chat goes on from before it, its words in the
   *  composer. The first message (or a subagent's own request) has nothing
   *  before it, so taking it back starts the chat afresh. */
  async function rewind(nth: number, t: string, qs: Quote[], files: string[]) {
    if (working) return;
    const at = nth - seed.filter((e) => e.kind === "user").length;
    try {
      if (at >= 0 && session) {
        paneChatStarted(id, at === 0 ? "" : (await api.rewindThread(session, at)).id);
        clearLive();
        void refreshThreads();
      }
      error = "";
      edit(t, qs, files);
    } catch (e) {
      error = String(e);
    }
  }

  /** Sends your last message again with its files, after a limit or a failed
   *  start, on the model picked now; the thread keeps one copy of it. */
  function retry() {
    if (!session || working) return;
    const last = [...stored].reverse().find((e) => e.kind === "user");
    if (last?.kind === "user") void say(saidIn(last.text), attachedPaths(last.text), true);
  }
  /** Another model picked after a limit: the message goes again on it. */
  let retryFrom = "";
  function pickAndRetry() {
    retryFrom = chatModel;
    omnibar?.openModels();
  }
  $: if (retryFrom && (working || chatModel !== retryFrom)) {
    retryFrom = "";
    if (!working) retry();
  }

  /** Starts this chat over: the next message opens a new session beside the
   *  parent, briefed on it like a first one. What is typed or quoted in the
   *  composer stays, and the old chat stays among the parent's sessions. */
  function clear() {
    if (!session) return;
    stop(session);
    paneChatStarted(id, "");
    error = "";
    omnibar?.focus();
  }

  function command(name: string) {
    if (name === "new") clear();
    else if (name === "compact") void compact(session);
    else if (name === "stop") stop(session);
    else if (name === "settings") dispatch("settings", { section: "general" });
  }

  async function acceptPlan() {
    if (await settleProposal(session, true)) void say("Use this plan.", []);
  }

  /** Quoted text lands in the composer, after whatever is typed there. */
  function takeQuote(q: Record<string, Quote[]>) {
    const taken = q[id];
    if (!taken?.length) return;
    quotes = taken.reduce(addQuote, quotes);
    queueMicrotask(() =>
      sideQuotes.update((all) => {
        const { [id]: _, ...rest } = all;
        return rest;
      }),
    );
    void tick().then(() => omnibar?.focus());
  }

  onMount(() => {
    const unQuote = sideQuotes.subscribe(takeQuote);
    // Messages kept from last time: at the bottom before the first paint.
    if (stored.length) follow.toBottom();
    void tick().then(() => omnibar?.focus());
    return () => {
      if (session) remember(session, stored);
      pace.stop();
      unwatch();
      unQuote();
    };
  });
</script>

<!-- The pane's tab already says Side chat: no heading, no blurb. The thread
     scrolls under the composer, which sits where the session's does. -->
<div class="chat" data-drop-zone bind:this={root} style:--ask="{askHeight}px">
  {#if session}
    <div class="top">
      <button class="icon-btn" aria-label="Clear context" use:tooltip={"Clear context"} on:click={clear}>
        <Icon name="eraser" />
      </button>
      <button class="icon-btn" aria-label="Open as its own tab" use:tooltip={"Open as its own tab"} on:click={() => dispatch("open", { session })}>
        <Icon name="external" />
      </button>
    </div>
  {/if}
  <div class="scroll" bind:this={scroller} use:follow.attach>
    {#if events.length || live.events.length}
      <Thread
        {events}
        liveEvents={live.events}
        streaming={working || (!session && seedRunning)}
        {session}
        folder={remote ? "" : folder}
        {...asks}
        askerTitle={meta?.title ?? ""}
        agentName={nameOf(provider)}
        {provider}
        sessions={$threadList}
        on:voted={(e) => settle(e.detail.key)}
        on:answered={(e) => settle(e.detail.key)}
        on:proposal={() => void acceptPlan()}
        on:reviseProposal={() => omnibar?.focus()}
        on:openSession={(e) => dispatch("open", { session: e.detail.id })}
        on:edited={(e) => edit(e.detail.text, e.detail.quotes, e.detail.files)}
        on:rewind={(e) => void rewind(e.detail.nth, e.detail.text, e.detail.quotes, e.detail.files)}
        on:retry={retry}
        on:compact={() => void compact(session)}
        on:reply={(e) => !working && void say(e.detail.text, [])}
        on:pickModel={pickAndRetry}
        on:showTerminal={(e) => showTerminal(e.detail.id)}
      />
    {/if}
  </div>
  <ToEnd show={moreBelow} waits={waits(asks)} on:click={() => follow.toBottom(true)} />
  <!-- The same composer as the session's, so the two read as one kind of thing. -->
  <div class="ask" use:settledHeight={{ set: (h) => (askHeight = h) }}>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <Omnibar
      bind:this={omnibar}
      bind:input={text}
      bind:model={chatModel}
      bind:effort={chatEffort}
      bind:permission
      bind:attachments
      {quotes}
      {hint}
      folder={remote ? "" : folder}
      folderLocked
      started
      streaming={working}
      {queue}
      queuePaused={!!session && isPaused($sendsNow, session)}
      board={remote ? $remoteBoard : $board}
      on:send={() => void send()}
      on:dropQuote={(e) => (quotes = quotes.filter((q) => q.text !== e.detail.text))}
      on:stop={() => stop(session)}
      on:command={(e) => command(e.detail.name)}
      on:unavailable={() => dispatch("settings", { section: remote ? "remote" : "providers" })}
      on:unhold={(e) => unhold(e.detail.id)}
      on:dropHeld={(e) => dropQueued(session, e.detail.id)}
      on:moveHeld={(e) => moveQueued(session, e.detail.id, e.detail.to)}
      on:resumeQueue={() => resumeQueue(session)}
      on:sendHeldNow={(e) => sendHeldNow(e.detail.id, session)}
    />
  </div>
</div>

<style>
  .chat {
    --foot: calc(var(--ask) + var(--space) * 8);
    /* Messages start, and a new one stops, under the buttons at the top, not behind them. */
    --head: calc(var(--space) * 12);
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .top {
    display: flex;
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 2);
    z-index: 2;
    /* Solid, so text scrolling under the buttons does not show through. */
    background: var(--card);
    border-radius: var(--radius-ctl);
  }
  /* The thread and its composer are a session's: the same reading column,
     centred, so a side chat filling the window reads like a session. Its
     foot clears the composer as a session's does. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    container-name: thread-scroll;
    container-type: size;
    padding-bottom: var(--foot);
    user-select: text;
    --blur: none;
  }
  .error {
    margin: 0 0 calc(var(--space) * 2);
    color: var(--bad-text);
    font-size: var(--fs-sm);
  }
  /* Where and how wide the session's composer sits on its card (App.svelte
     .composer.docked): 14px off the foot, centred, the reading width at most
     and 32px in from each side. */
  .ask {
    position: absolute;
    left: 50%;
    bottom: 14px;
    z-index: 1;
    width: min(var(--read), calc(100% - 64px));
    transform: translateX(-50%);
  }
</style>
