<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import Icon from "./Icon.svelte";
  import Omnibar from "./Omnibar.svelte";
  import { board } from "./providerStore";
  import Thread from "./Thread.svelte";
  import { api, onRunEvent, type ChatEvent, type UiEvent } from "./api";
  import { addCall, addEvent, addReasoning, addResult, addText, emptyLive, reconcile, reveal, type Live } from "./liveEvents";
  import { nameOf } from "./providerRows";
  import { eventsNow, permissionMode, refreshThreads, session as sessionState, settle, sideBrief, threadList } from "./sessionController";
  import { tooltip } from "./tooltip";

  /** A side chat in the pane: a second conversation beside the session, for
   *  a quick question that should not go into the main thread. Its first
   *  message carries a brief of what the session was asked and last said,
   *  and starts a child session of it; the rest go to that session. */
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

  const dispatch = createEventDispatcher<{ started: { session: string }; open: { session: string } }>();

  let stored: ChatEvent[] = [];
  let live: Live = emptyLive();
  let working = false;
  let text = "";
  let error = "";
  let scroller: HTMLElement | null = null;
  let omnibar: Omnibar;
  // Its own model and effort, starting from the session's composer.
  let chatModel = model;
  let chatEffort = effort;
  let attachments: string[] = [];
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
    const r = reconcile(got[1], live);
    stored = r.stored;
    live = r.live;
    working = got[0].status === "active" || got[0].status === "queued";
    void toBottom();
  }

  async function toBottom() {
    await tick();
    scroller?.scrollTo({ top: scroller.scrollHeight });
  }

  async function send() {
    const prompt = text.trim();
    if (!prompt || working) return;
    if (!chatModel) {
      error = "Pick a model first.";
      omnibar?.openModels();
      return;
    }
    const first = !session;
    const files = attachments;
    text = "";
    attachments = [];
    error = "";
    working = true;
    stored = [...stored, { kind: "user", text: prompt } as ChatEvent];
    void toBottom();
    try {
      const id = await api.sendMessage({
        sessionId: session || null,
        model: chatModel,
        prompt: first ? [prompt, sideBrief(parentTitle, seed.length ? seed : eventsNow(), "")].join("\n\n") : prompt,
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
      text = prompt;
      attachments = files;
      stored = stored.slice(0, -1);
    }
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

  onMount(() => {
    const un = onRunEvent(onEvent);
    void tick().then(() => omnibar?.focus());
    return () => void un.then((f) => f()).catch(() => {});
  });
</script>

<!-- The pane's tab already says Side chat: no heading, no blurb. The thread
     scrolls under the composer, which sits where the session's does. -->
<div class="chat" style:--ask="{askHeight}px">
  {#if session}
    <button class="icon-btn open" aria-label="Open as its own tab" use:tooltip={"Open as its own tab"} on:click={() => dispatch("open", { session })}>
      <Icon name="external" />
    </button>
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
      />
    {/if}
  </div>
  <!-- The same composer as the session's, so the two read as one kind of thing. -->
  <div class="ask" bind:clientHeight={askHeight}>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <Omnibar
      bind:this={omnibar}
      bind:input={text}
      bind:model={chatModel}
      bind:effort={chatEffort}
      bind:permission
      bind:attachments
      {folder}
      folderLocked
      started
      streaming={working}
      board={$board}
      on:send={() => void send()}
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
  .open {
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 2);
    z-index: 2;
  }
  /* The thread is laid out for a wide column; here it gets the pane's width.
     Its foot clears the composer as a session's does. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    container-name: thread-scroll;
    container-type: inline-size;
    padding-bottom: calc(var(--ask) + calc(var(--space) * 8));
    user-select: text;
    --read: 100%;
    --blur: none;
  }
  .error {
    margin: 0 0 calc(var(--space) * 2);
    color: var(--bad-text);
    font-size: var(--fs-sm);
  }
  /* Where the session's composer sits on its card (App.svelte .composer.docked):
     14px off the foot, 32px in from each side. */
  .ask {
    position: absolute;
    left: 32px;
    right: 32px;
    bottom: 14px;
    z-index: 1;
  }
</style>
