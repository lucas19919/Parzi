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
        prompt: first ? [prompt, sideBrief(parentTitle, eventsNow(), "")].join("\n\n") : prompt,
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

<div class="chat">
  <div class="head">
    <span class="t-section">Side chat</span>
    {#if parentTitle}<span class="about" title={parentTitle}>beside {parentTitle}</span>{/if}
    {#if session}
      <button class="icon-btn open" aria-label="Open as its own tab" use:tooltip={"Open as its own tab"} on:click={() => dispatch("open", { session })}>
        <Icon name="external" />
      </button>
    {/if}
  </div>
  <div class="scroll" bind:this={scroller}>
    {#if !stored.length && !live.events.length}
      <p class="empty">Ask something on the side. It knows what this session was asked and last said, and the main thread stays as it is.</p>
    {:else}
      <Thread
        events={stored}
        liveEvents={live.events}
        streaming={working}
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
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <!-- The same composer as the session's, so the two read as one kind of thing. -->
  <div class="ask">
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
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .head {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: calc(var(--space) * 2) calc(var(--space) * 3) calc(var(--space) * 2) calc(var(--space) * 4);
  }
  .about {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .open {
    margin-left: auto;
  }
  /* The thread is laid out for a wide column; here it gets the pane's width. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    container-name: thread-scroll;
    container-type: inline-size;
    padding-bottom: calc(var(--space) * 4);
    user-select: text;
    --read: 100%;
  }
  .empty {
    margin: calc(var(--space) * 6) calc(var(--space) * 4);
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .error {
    margin: 0 calc(var(--space) * 3) calc(var(--space) * 2);
    color: var(--bad-text);
    font-size: var(--fs-sm);
  }
  .ask {
    flex: none;
    margin: 0 calc(var(--space) * 3) calc(var(--space) * 3);
  }
</style>
