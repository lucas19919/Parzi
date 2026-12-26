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
</script>

<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import Icon from "./Icon.svelte";
  import Omnibar from "./Omnibar.svelte";
  import { board } from "./providerStore";
  import Thread from "./Thread.svelte";
  import { api, onRunEvent, type ChatEvent, type UiEvent } from "./api";
  import { addCall, addEvent, addReasoning, addResult, addText, emptyLive, reconcile, reveal, sameEvents, type Live } from "./liveEvents";
  import { DUR, EASE_OUT } from "./motion";
  import { sideQuotes } from "./paneStore";
  import { settledHeight } from "./settledHeight";
  import { addQuote, withQuotes, type Quote } from "./quotes";
  import { nameOf } from "./providerRows";
  import { eventsNow, permissionMode, refreshThreads, session as sessionState, settle, sideBrief, threadList } from "./sessionController";
  import { tooltip } from "./tooltip";

  /** A side chat in the pane: a second conversation beside the session, for
   *  a quick question that should not go into the main thread. Its first
   *  message carries a brief of what the session was asked and last said,
   *  and starts a child session of it; the rest go to that session. */
  /** This chat's pane tab, for text quoted into it (paneQuote). */
  export let item = "";
  export let session = "";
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

  const dispatch = createEventDispatcher<{ started: { session: string }; open: { session: string }; model: { model: string; effort: string } }>();

  // What this chat showed last time, so opening it again draws its messages
  // in the first frame instead of an empty pane that fills a moment later.
  let stored: ChatEvent[] = (session && lastSeen.get(session)) || [];
  let live: Live = emptyLive();
  let working = false;
  let text = "";
  let error = "";
  let scroller: HTMLElement | null = null;
  let omnibar: Omnibar;
  /** The model picked in this chat before, kept on its pane tab. */
  export let pickedModel = "";
  export let pickedEffort = "";
  // Its own model and effort: the one picked here before, else the one its
  // chat last ran on (load), else the session's composer. Never the
  // session's composer again once it has its own: a redraw used to send the
  // next message to whatever the session was set to.
  let chatModel = pickedModel || model;
  let chatEffort = pickedEffort || effort;
  let ownModel = !!pickedModel;
  // Drawn before the session's composer knew its model (a restart with an
  // unused chat open): taken once it does.
  $: if (!chatModel && model) {
    chatModel = model;
    chatEffort = chatEffort || effort;
  }
  $: keepModel(chatModel, chatEffort);
  function keepModel(m: string, e: string) {
    if (!m || (m === pickedModel && e === pickedEffort)) return;
    // Still the session's composer's: not a choice made here.
    if (!ownModel && m === model && e === effort) return;
    pickedModel = m;
    pickedEffort = e;
    ownModel = true;
    dispatch("model", { model: m, effort: e });
  }
  let attachments: string[] = [];
  let quotes: Quote[] = [];
  let permission = get(permissionMode);
  let askHeight = 0;

  $: approval = session ? ($sessionState.approvals.find((a) => a.session === session) ?? null) : null;
  $: question = session ? ($sessionState.questions.find((q) => q.session === session) ?? null) : null;
  $: agent = nameOf((session ? $threadList.find((t) => t.id === session)?.model : model)?.split("/")[0] ?? "");

  let loadedFor = "";
  $: if (session && session !== loadedFor) {
    loadedFor = session;
    void load();
  }

  async function load() {
    const id = session;
    const got = await api.getThread(id).catch(() => null);
    if (!got || id !== session) return;
    if (!ownModel && got[0].model) {
      chatModel = got[0].model;
      chatEffort = got[0].effort || chatEffort;
    }
    const r = reconcile(got[1], live);
    const arriving = !stored.length && r.stored.length > 0;
    stored = sameEvents(stored, r.stored);
    live = r.live;
    working = got[0].status === "active" || got[0].status === "queued";
    remember(id, stored);
    await toBottom();
    if (arriving) settleAtBottom();
    // First sight of this chat's messages: they fade in at the bottom rather
    // than appear at the top and jump down.
    if (arriving) scroller?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: DUR, easing: EASE_OUT });
  }

  async function toBottom() {
    await tick();
    if (scroller) scroller.scrollTop = scroller.scrollHeight;
  }

  /** Just opened, a long thread draws its older turns a frame after the
   *  newest: held at the bottom as it grows, before each paint, so the view
   *  never shows the middle and snaps down. Reaching up lets go. */
  function settleAtBottom(ms = 600) {
    const node = scroller;
    if (!node) return;
    const ro = new ResizeObserver(() => (node.scrollTop = node.scrollHeight));
    ro.observe(node);
    for (const child of Array.from(node.children)) ro.observe(child);
    const stop = () => {
      ro.disconnect();
      node.removeEventListener("wheel", stop);
    };
    node.addEventListener("wheel", stop, { passive: true });
    setTimeout(stop, ms);
  }

  async function send() {
    const asked = text.trim();
    if (!asked || working) return;
    const prompt = withQuotes(asked, quotes);
    const held = quotes;
    if (!chatModel) {
      error = "Pick a model first.";
      omnibar?.openModels();
      return;
    }
    const first = !session;
    const files = attachments;
    text = "";
    attachments = [];
    quotes = [];
    error = "";
    working = true;
    stored = [...stored, { kind: "user", text: prompt } as ChatEvent];
    void toBottom();
    try {
      const id = await api.sendMessage({
        sessionId: session || null,
        model: chatModel,
        prompt: first ? [prompt, sideBrief(parentTitle, seed.length ? seed : eventsNow(), "", parent)].join("\n\n") : prompt,
        cwd: folder,
        effort: chatEffort,
        attachments,
        mode: permission,
        parent: first ? parent || null : undefined,
      });
      if (first) {
        loadedFor = id;
        session = id;
        dispatch("started", { session: id });
      }
      void refreshThreads();
    } catch (e) {
      error = String(e);
      working = false;
      text = asked;
      quotes = held;
      attachments = files;
      stored = stored.slice(0, -1);
    }
  }

  /** A message of yours back in the composer, to change and send again. */
  function edit(t: string, qs: Quote[] = []) {
    text = t;
    quotes = qs;
    omnibar?.focus();
  }

  /** Takes a message back: the chat goes on from before it, its words in the
   *  composer. The first message (or a subagent's own request) has nothing
   *  before it, so taking it back starts the chat afresh. */
  async function rewind(nth: number, t: string, qs: Quote[] = []) {
    if (working) return;
    const at = nth - seed.filter((e) => e.kind === "user").length;
    if (at < 0 || !session) return edit(t, qs);
    try {
      if (at === 0) {
        session = "";
        loadedFor = "";
        stored = [];
        live = emptyLive();
      } else {
        const m = await api.rewindThread(session, at);
        session = m.id;
        loadedFor = "";
        live = emptyLive();
      }
      dispatch("started", { session });
      error = "";
      edit(t, qs);
      void refreshThreads();
    } catch (e) {
      error = String(e);
    }
  }

  /** Sends your last message again, after a limit or a failed start, on
   *  the model picked now; the thread keeps one copy of it. */
  async function retry() {
    if (!session || working) return;
    error = "";
    working = true;
    try {
      await api.resendLast({ sessionId: session, model: chatModel, cwd: folder, effort: chatEffort, attachments: [], mode: permission });
    } catch (e) {
      error = String(e);
      working = false;
    }
  }

  /** Starts this chat over: the next message opens a new session beside the
   *  parent, briefed on it like a first one. What is typed or quoted in the
   *  composer stays, and the old chat stays among the parent's sessions. */
  async function clear() {
    const old = session;
    if (!old) return;
    if (working) {
      try {
        await api.killRun(old);
      } catch (e) {
        error = String(e);
        return;
      }
      if (session !== old) return;
    }
    session = "";
    loadedFor = "";
    stored = [];
    live = emptyLive();
    working = false;
    error = "";
    dispatch("started", { session: "" });
    omnibar?.focus();
  }

  async function stop() {
    if (!session) return;
    await api.killRun(session).catch((e) => (error = String(e)));
  }

  function onEvent(e: UiEvent) {
    if (!session || e.session !== session) return;
    if (e.kind === "text") live = reveal(addText(live, e.text, e.upto), Number.MAX_SAFE_INTEGER);
    else if (e.kind === "reasoning") live = addReasoning(live, e.text);
    else if (e.kind === "tool_call") live = addCall(live, e.id, e.name, e.args);
    else if (e.kind === "tool_result") live = addResult(live, e.id, e.name, e.ok, e.ms, e.output ?? "");
    else if (e.kind === "artifact") live = addEvent(live, { kind: "artifact", id: e.id, title: e.title, artifact_kind: e.artifact_kind, version: e.version, payload: e.payload, at: Math.floor(Date.now() / 1000) });
    else if (e.kind === "done" || e.kind === "error" || e.kind === "paused") {
      working = false;
      if (e.kind === "error" && !/cancel/i.test(e.error)) error = e.error;
      void load().then(() => (live = emptyLive()));
      return;
    } else return;
    working = true;
    void toBottom();
  }

  /** Quoted text lands in the composer, after whatever is typed there. */
  function takeQuote(q: Record<string, Quote[]>) {
    const taken = item ? q[item] : undefined;
    if (!taken?.length) return;
    quotes = taken.reduce(addQuote, quotes);
    queueMicrotask(() =>
      sideQuotes.update((all) => {
        const { [item]: _, ...rest } = all;
        return rest;
      }),
    );
    void tick().then(() => omnibar?.focus());
  }

  onMount(() => {
    const unQuote = sideQuotes.subscribe(takeQuote);
    const un = onRunEvent(onEvent);
    // Messages kept from last time: at the bottom before the first paint.
    if (stored.length && scroller) {
      scroller.scrollTop = scroller.scrollHeight;
      settleAtBottom();
    }
    void tick().then(() => omnibar?.focus());
    return () => {
      if (session) remember(session, stored);
      unQuote();
      void un.then((f) => f()).catch(() => {});
    };
  });
</script>

<!-- The pane's tab already says Side chat: no heading, no blurb. The thread
     scrolls under the composer, which sits where the session's does. -->
<div class="chat" style:--ask="{askHeight}px">
  {#if session}
    <div class="top">
      <button class="icon-btn" aria-label="Clear context" use:tooltip={"Clear context"} on:click={() => void clear()}>
        <Icon name="eraser" />
      </button>
      <button class="icon-btn" aria-label="Open as its own tab" use:tooltip={"Open as its own tab"} on:click={() => dispatch("open", { session })}>
        <Icon name="external" />
      </button>
    </div>
  {/if}
  <div class="scroll" bind:this={scroller}>
    {#if seed.length || stored.length || live.events.length}
      <Thread
        events={seed.length ? [...seed, ...stored] : stored}
        liveEvents={live.events}
        streaming={working || (!session && seedRunning)}
        {session}
        {folder}
        {approval}
        {question}
        agentName={agent}
        sessions={$threadList}
        on:voted={(e) => settle(e.detail.key)}
        on:answered={(e) => settle(e.detail.key)}
        on:openSession={(e) => dispatch("open", { session: e.detail.id })}
        on:edited={(e) => edit(e.detail.text, e.detail.quotes)}
        on:rewind={(e) => void rewind(e.detail.nth, e.detail.text, e.detail.quotes)}
        on:retry={() => void retry()}
        on:pickModel={() => omnibar?.openModels()}
      />
    {/if}
  </div>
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
      hint={quotes.length ? "" : "Ask a question"}
      {folder}
      folderLocked
      started
      streaming={working}
      board={$board}
      on:send={() => void send()}
      on:dropQuote={(e) => (quotes = quotes.filter((q) => q.text !== e.detail.text))}
      on:stop={() => void stop()}
    />
  </div>
</div>

<style>
  .chat {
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
    container-type: inline-size;
    padding-bottom: calc(var(--ask) + calc(var(--space) * 8));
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
