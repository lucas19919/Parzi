<script context="module" lang="ts">
  import { writable } from "svelte/store";
  import { readJSON, writeJSON } from "./storage.ts";

  /** Fold the composer to one line while reading a session (Settings-free:
   *  the chevron in its tools turns it on and off, for every composer). */
  const FOLD = "parzi.composerFold.v1";
  export const folding = writable<boolean>(readJSON(FOLD, false, (v) => typeof v === "boolean"));
  folding.subscribe((v) => writeJSON(FOLD, v));
</script>

<script lang="ts">
  import { DUR, SLIDE } from "./motion";
  import { createEventDispatcher, onDestroy, tick } from "svelte";
  import { fade, fly, scale, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { open } from "@tauri-apps/plugin-dialog";
  import Icon from "./Icon.svelte";
  import QuoteCard from "./QuoteCard.svelte";
  import type { Quote } from "./quotes";
  import ModelPicker from "./ModelPicker.svelte";
  import ProjectMenu from "./ProjectMenu.svelte";
  import { api, type ProviderStatus } from "./api";
  import { effortLabel, effortsFor, familyOf, fitEffort, seesImages, shownOf } from "./providerRows";
  import { permissionBlocked } from "./permission";
  import { folderName } from "./tabs";
  import { relativeTo, shortAttachment as shortName } from "./paths";
  import { popover, placeAbove } from "./popover";
  import { tooltip } from "./tooltip";
  import type { IconName } from "./icons";
  import { viewImage } from "./imageViewer";
  import { resetsIn } from "./format";
  import { limitsFor, ringWindow } from "./limits";
  import { setOverlay } from "./overlay";

  export let input = "";
  export let model = "";
  export let effort = "medium";
  export let permission = "full";
  export let policy = "";
  export let attachments: string[] = [];
  /** Passages quoted into a side chat: shown as cards, sent in front of the message. */
  export let quotes: Quote[] = [];
  /** The file open beside the chat: sent with the message unless dropped. */
  export let context = "";
  export let folder = "";
  export let folderLocked = false;
  export let started = false;
  export let branch = "";
  export let streaming = false;
  export let queue: { id: string; text: string; detail?: string }[] = [];
  export let queuePaused = false;
  export let canSide = false;
  export let board: ProviderStatus[] = [];
  export let hero = false;
  /** Says what sending does now, over the usual placeholder (a plan waiting for an answer). */
  export let hint = "";
  export let project: { slug: string; title: string; tokens: number } | null = null;
  export let remoteHost = "";
  export let remote = false;
  export let remoteLocked = false;
  export let remoteCwd = "";

  const dispatch = createEventDispatcher<{
    send: void;
    dropQuote: { text: string };
    unhold: { id: string };
    side: void;
    sideHeld: { id: string };
    sendHeldNow: { id: string };
    dropHeld: { id: string };
    moveHeld: { id: string; to: number };
    resumeQueue: void;
    stop: void;
    command: { name: string };
    unavailable: { provider: string };
    folder: { path: string };
    project: { path?: string };
    remote: { on: boolean };
    remoteFolder: { path: string };
    dropContext: void;
  }>();

  // The plan limits of the model in use: the ring shows the session window,
  // the tooltip every window that applies (weekly, monthly, model-only).
  $: usageWindows = limitsFor(board.find((b) => b.provider === (model.split("/")[0] || ""))?.usage ?? [], model);
  $: ring = ringWindow(usageWindows);
  $: usageRows = usageWindows.map((w) => `${w.label} ${Math.round(w.used_percent)}%${resetsIn(w.resets_at) ? ` · ${resetsIn(w.resets_at)}` : ""}`);

  const PERMS: { id: string; title: string; label: string; icon: IconName }[] = [

    { id: "supervised", title: "Ask", label: "Ask", icon: "lock" },
    { id: "auto", title: "Auto", label: "Auto", icon: "spark" },
    { id: "full", title: "Full", label: "Full", icon: "unlock" },
  ];

  const SLASH = [
    { name: "new", hint: "New session" },
    { name: "fork", hint: "Branch this session" },
    { name: "compact", hint: "Summarize to free context" },
    { name: "stop", hint: "Stop the run" },
    { name: "model", hint: "Pick a model" },
    { name: "effort", hint: "Cycle effort" },
    { name: "settings", hint: "Open settings" },
  ];

  const IMAGE = /\.(png|jpe?g|gif|webp|bmp|svg|avif)$/i;
  const MAX_ATTACH = 8;

  let textarea: HTMLTextAreaElement | null = null;
  let picker: ModelPicker;
  let permBtn: HTMLButtonElement | null = null;
  let permOpen = false;
  let permStyle = "";
  let effortBtn: HTMLButtonElement | null = null;
  let effortOpen = false;
  // Folded: one line with the send button, while nothing is going on in it.
  // Pointing at it, clicking into it or typing opens it again.
  let pointing = false;
  let leaveTimer = 0;
  let pickerOpen = false;
  let within = false;
  /** Just folded with the pointer still on it: stays folded until the
   *  pointer leaves or presses. */
  let hushed = false;

  /** Focus that keeps the composer open: a control reached by keyboard.
   *  The message field doesn't count, as it has focus nearly all the time,
   *  and nor does a button just clicked. */
  function steering(t: EventTarget | null): t is HTMLElement {
    return t instanceof HTMLElement && t.tagName !== "TEXTAREA" && t.matches(":focus-visible");
  }

  function toggleFold() {
    folding.update((v) => !v);
    if ($folding) {
      hushed = true;
      pointing = false;
      within = false;
    }
    // The chevron fades out under the pointer: typing goes on in the field.
    textarea?.focus();
  }
  $: busy = !!input?.trim() || !!attachments?.length || !!quotes.length || pickerOpen || permOpen || effortOpen || projOpen || branchOpen || !!slashItems.length || !!atItems.length;
  $: folded = $folding && started && !hero && !pointing && !within && !busy;
  let effortStyle = "";
  let projBtn: HTMLButtonElement | null = null;
  export let worktree = "";
  let branchBtn: HTMLButtonElement | null = null;
  let branchOpen = false;
  let branchStyle = "";
  let branchList: string[] = [];
  let dragId: string | null = null;
  let dragOver = -1;
  function queueDrop(to: number) {
    if (dragId) dispatch("moveHeld", { id: dragId, to });
    dragId = null;
    dragOver = -1;
  }
  let worktreeFor = folder;
  $: if (folder !== worktreeFor) {
    worktreeFor = folder;
    worktree = "";
  }

  async function toggleBranch() {
    if (folderLocked) return;
    branchOpen = !branchOpen;
    if (!branchOpen || !branchBtn) return;
    branchStyle = placeAbove(branchBtn, 280);
    branchList = (await api.gitBranches(folder).catch(() => ({ current: branch, all: [] as string[] }))).all;
  }

  function pickBranch(base: string) {
    worktree = base;
    branchOpen = false;
    textarea?.focus();
  }
  let projOpen = false;
  let atItems: string[] = [];
  let atIndex = 0;
  let slashIndex = 0;
  let thumbs: Record<string, string | null> = {};
  let attachError = "";
  let attachErrorTimer = 0;
  $: if (attachError) {
    clearTimeout(attachErrorTimer);
    attachErrorTimer = window.setTimeout(() => (attachError = ""), 6000);
  }
  let atSeq = 0;
  let atTimer = 0;
  let thumbsKey = "";
  let focused = false;

  $: {
    const family = familyOf(model, board);
    if (family) {
      model = family.model;
      effort = family.effort;
    }
  }
  $: efforts = effortsFor(model, board);
  $: {
    const next = fitEffort(effort, efforts);
    if (next !== effort) effort = next;
  }
  $: if (efforts.length < 2) effortOpen = false;
  $: perm = PERMS.find((p) => p.id === permission) ?? PERMS[0];
  $: slashQuery = /^\/\w*$/.test(input.trim()) ? input.trim().slice(1).toLowerCase() : null;
  $: slashItems =
    slashQuery === null ? [] : SLASH.filter((c) => c.name.startsWith(slashQuery));
  $: if (slashIndex >= slashItems.length) slashIndex = 0;
  $: {
    const files = Array.isArray(attachments) ? attachments : [];
    const key = `${folder}\n${files.join("\n")}`;
    if (key !== thumbsKey) {
      thumbsKey = key;
      void loadThumbs(files, folder);
    }
  }
  $: if (!Array.isArray(attachments)) attachments = [];
  $: if (!Array.isArray(queue)) queue = [];

  export function focus() {
    textarea?.focus();
  }

  export function openModels() {
    picker?.show();
  }

  $: placeholder = hint
    ? hint
    : quotes.length
    ? quotes.length > 1 ? "Ask about these" : "Ask about this"
    : streaming
    ? "Queue a message for when it's done"
    : folder || remoteCwd
        ? "Describe a task or ask a question"
        : "Ask anything";
  $: blind = !!model && (attachments ?? []).some((a) => IMAGE.test(a)) && !seesImages(model, board);
  $: canSubmit = !!input.trim();

  function submit() {
    const text = input.trim();
    if (!canSubmit) return;
    dispatch("send");
  }

  function runSlash(name: string) {
    input = "";
    if (name === "model") picker?.show();
    else if (name === "effort") cycleEffort();
    else dispatch("command", { name });
  }

  function cycleEffort() {
    if (!efforts.length) return;
    effort = efforts[(Math.max(0, efforts.indexOf(effort)) + 1) % efforts.length];
  }

  function move(list: unknown[], i: number, delta: number) {
    return (i + delta + list.length) % Math.max(1, list.length);
  }

  function onKeydown(e: KeyboardEvent) {
    if (slashItems.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      slashIndex = move(slashItems, slashIndex, e.key === "ArrowDown" ? 1 : -1);
    } else if (atItems.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      atIndex = move(atItems, atIndex, e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && canSide) {
      e.preventDefault();
      if (input.trim()) dispatch("side");
    } else if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (slashItems.length) runSlash(slashItems[slashIndex].name);
      else if (atItems.length) pickMention(atItems[atIndex]);
      else submit();
    } else if (e.key === "Escape" && (slashItems.length || atItems.length)) {
      e.stopPropagation();
      atItems = [];
      input = input.replace(/^\/\w*$/, "");
    }
  }

  async function autosize(text: string) {
    await tick();
    const el = textarea;
    if (!el) return;
    if (!text) {
      el.style.height = "";
      return;
    }
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, Math.round(window.innerHeight * 0.4))}px`;
  }

  $: if (textarea) void autosize(input);
  // The lists open above the box; over a page they would sit under its
  // native view, so the page steps aside (lib/overlay.ts) while one is open.
  $: setOverlay("composer-lists", slashItems.length > 0 || atItems.length > 0);
  onDestroy(() => setOverlay("composer-lists", false));

  async function onInput() {
    const at = /@([\w./-]*)$/.exec(input);
    if (!at || !folder) {
      atItems = [];
      clearTimeout(atTimer);
      return;
    }
    const query = at[1].split("/").pop() ?? "";
    const seq = ++atSeq;
    clearTimeout(atTimer);
    atTimer = window.setTimeout(async () => {
      try {
        const found = await api.listFiles(folder, query);
        if (seq !== atSeq) return;
        atItems = found.slice(0, 8);
        atIndex = 0;
      } catch {
        if (seq === atSeq) atItems = [];
      }
    }, 150);
  }

  function pickMention(item: string) {
    input = input.replace(/@[\w./-]*$/, `@${item} `);
    addAttachments([item]);
    atItems = [];
    textarea?.focus();
  }

  function addAttachments(paths: string[]) {
    const next = paths.map((p) => relativeTo(p, folder)).filter((p) => p && !attachments.includes(p));
    if (attachments.length + next.length > MAX_ATTACH) attachError = `Up to ${MAX_ATTACH} files a message: the rest were left out.`;
    if (next.length) attachments = [...attachments, ...next].slice(0, MAX_ATTACH);
  }

  async function loadThumbs(list: string[], root: string) {
    const keep: Record<string, string | null> = {};
    for (const a of list) {
      if (!IMAGE.test(a)) continue;
      keep[a] = a in thumbs ? thumbs[a] : await api.readImageDataUrl(a, root).catch(() => null);
    }
    thumbs = keep;
  }

  async function pickFiles() {
    try {
      const picked = await open({ multiple: true, directory: false, defaultPath: folder || undefined });
      if (!picked) return;
      addAttachments(Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      attachError = String(e);
    }
  }

  function toggleProject() {
    if (folderLocked) return;
    projOpen = !projOpen;
  }

  $: remoteProject = remote && remoteCwd ? folderName(remoteCwd) : "";

  function readDataUrl(file: File) {
    return new Promise<string>((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(String(r.result ?? ""));
      r.onerror = () => reject(r.error);
      r.readAsDataURL(file);
    });
  }

  async function stageImages(files: FileList) {
    attachError = "";
    const images = [...files].filter((f) => f.type.startsWith("image/") || IMAGE.test(f.name));
    const room = Math.max(0, MAX_ATTACH - attachments.length);
    if (images.length > room) attachError = `Up to ${MAX_ATTACH} files a message: the rest were left out.`;
    for (const f of images.slice(0, room)) {
      try {
        const b64 = (await readDataUrl(f)).split(",", 2)[1] ?? "";
        if (b64) addAttachments([await api.stageImage(f.name || "pasted.png", b64)]);
      } catch (e) {
        attachError = `Couldn't attach ${f.name || "image"}: ${e}`;
      }
    }
  }

  function onPaste(e: ClipboardEvent) {
    const data = e.clipboardData;
    if (!data) return;
    const types = [...data.types];
    const text = data.getData("text/plain");
    if (text.trim()) {
      console.info("paste", { types, inserted: "text" });
      return;
    }
    const files = data.files;
    if (!files?.length || ![...files].some((f) => f.type.startsWith("image/"))) {
      console.info("paste", { types, inserted: "none" });
      return;
    }
    console.info("paste", { types, inserted: "image" });
    e.preventDefault();
    void stageImages(files);
  }

  function onDrop(e: DragEvent) {
    const files = e.dataTransfer?.files;
    if (files?.length) void stageImages(files);
  }

  function togglePerm() {
    effortOpen = false;
    permOpen = !permOpen;
    if (permOpen && permBtn) permStyle = placeAbove(permBtn, 260);
  }

  function toggleEffort() {
    if (efforts.length < 2) return;
    permOpen = false;
    effortOpen = !effortOpen;
    if (effortOpen && effortBtn) effortStyle = placeAbove(effortBtn, 220);
  }
</script>

<div
  class="ob"
  class:hero
  data-pop-frame
  role="presentation"
  on:pointerenter={() => {
    clearTimeout(leaveTimer);
    if (!hushed) pointing = true;
  }}
  on:pointerleave={() => {
    clearTimeout(leaveTimer);
    hushed = false;
    leaveTimer = window.setTimeout(() => (pointing = false), 450);
  }}
  on:pointerdown={() => {
    hushed = false;
    pointing = true;
  }}
  on:focusin={(e) => (within = steering(e.target))}
  on:focusout={(e) => (within = steering(e.relatedTarget) && e.currentTarget.contains(e.relatedTarget))}
>
  {#if queue.length}

    <!-- One card for the queue: what waits and that it sends itself. Click a
         message to edit it, drag a row to reorder; the actions show on hover. -->
    <div class="queue" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
      <div class="queue-head">
        <span class="queue-title">{queuePaused ? "Paused" : "Queued"} · {queue.length}</span>
        <span class="queue-note">{queuePaused ? "nothing sends until you resume" : "sends when the agent is done"}</span>
        {#if queuePaused}<button class="queue-resume" on:click={() => dispatch("resumeQueue")}>Resume</button>{/if}
      </div>
      <div class="queue-rows" role="list" aria-label="Queued messages">
        {#each queue as item, i (item.id)}
          <div
            class="queue-item"
            class:dragover={dragOver === i}
            role="listitem"
            draggable="true"
            transition:slide={{ duration: SLIDE, easing: cubicOut }}
            on:dragstart={() => (dragId = item.id)}
            on:dragend={() => ((dragId = null), (dragOver = -1))}
            on:dragover|preventDefault={() => (dragOver = i)}
            on:dragleave={() => (dragOver = -1)}
            on:drop|preventDefault={() => queueDrop(i)}
          >
            <span class="queue-num">{i + 1}</span>
            <button
              class="queue-text"
              title={item.text}
              aria-label="Edit: {item.text}"
              on:click={() => dispatch("unhold", { id: item.id })}
              on:keydown={(e) => {
                if (e.altKey && e.key === "ArrowUp" && i > 0) dispatch("moveHeld", { id: item.id, to: i - 1 });
                if (e.altKey && e.key === "ArrowDown" && i < queue.length - 1) dispatch("moveHeld", { id: item.id, to: i + 1 });
              }}
            >
              <span>{item.text}</span>
              {#if item.detail}<span class="queue-detail">{item.detail}</span>{/if}
            </button>
            <span class="queue-acts">
              <button aria-label="Send now: {item.text}" use:tooltip={"Send now: stop the agent and send this"} on:click={() => dispatch("sendHeldNow", { id: item.id })}><Icon name="arrowUp" size={12} /></button>
              <button aria-label="Side session: {item.text}" use:tooltip={"Run it now in a side session"} on:click={() => dispatch("sideHeld", { id: item.id })}><Icon name="fork" size={12} /></button>
              <button aria-label="Drop: {item.text}" use:tooltip={"Drop"} on:click={() => dispatch("dropHeld", { id: item.id })}><Icon name="close" size={12} /></button>
            </span>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if !started}
      {#if remote}
      <div class="where" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
        <span>Let's build {remoteProject ? "in" : "on"}</span>
        <button
          bind:this={projBtn}
          class="where-name"
          class:quiet={!remoteProject && !remoteHost}
          aria-haspopup={folderLocked ? undefined : "menu"}
          aria-expanded={folderLocked ? undefined : projOpen}
          on:click|stopPropagation={toggleProject}
          use:tooltip={remoteCwd ? `Runs on ${remoteHost} in ${remoteCwd}` : `Runs on ${remoteHost}, in its own scratch folder`}
        >{remoteProject || remoteHost || "a project"}</button>
        {#if remoteProject && remoteHost}<span>on {remoteHost}</span>{/if}
      </div>
    {:else}
      <div class="where" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
        <span>Let's build in</span>
        <button
          bind:this={projBtn}
          class="where-name"
          class:quiet={!project && !folder}
          aria-haspopup={folderLocked ? undefined : "menu"}
          aria-expanded={folderLocked ? undefined : projOpen}
          on:click|stopPropagation={toggleProject}
          use:tooltip={project ? `Project ${project.title}` : folder ? folder : "Pick a folder to work in"}
        >{project ? project.title : folder ? folderName(folder) : "a project"}</button>
        {#if folder && branch}
          <span>on</span>
          <button
            bind:this={branchBtn}
            class="where-branch"
            aria-haspopup={folderLocked ? undefined : "menu"}
            aria-expanded={folderLocked ? undefined : branchOpen}
            on:click|stopPropagation={toggleBranch}
            use:tooltip={folderLocked ? `On ${branch}` : worktree ? `A worktree of its own, from ${worktree}` : `In the folder, on ${branch}`}
          >{worktree && !folderLocked ? `new from ${worktree}` : branch}</button>
        {/if}
      </div>
    {/if}
  {/if}

  <div class="box" class:folded role="group" aria-label="Composer" on:dragover|preventDefault on:drop|preventDefault={onDrop}>
    {#if slashItems.length || atItems.length}
      <div class="suggest" data-ui-list transition:fade={{ duration: DUR }}>
        {#each slashItems as cmd, i (cmd.name)}
          <button class:on={i === slashIndex} on:click={() => runSlash(cmd.name)} on:mousemove={() => (slashIndex = i)}>
            <span class="mono">/{cmd.name}</span><span class="hint">{cmd.hint}</span>
          </button>
        {/each}
        {#each atItems as item, i (item)}
          <button class="mono" class:on={i === atIndex} on:click={() => pickMention(item)}>{item}</button>
        {/each}
      </div>
    {/if}

    {#if blind}
      <div class="held blind" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
        <Icon name="image" size={12} />
        <span class="held-text">{shownOf(model, board).name} can't see images</span>
        <button class="held-side" on:click={() => picker?.show()}>Change model</button>
      </div>
    {/if}

    {#if quotes.length}
      <div class="quoted" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
        {#each quotes as q (q.text)}
          <QuoteCard quote={q} removable on:drop={() => dispatch("dropQuote", { text: q.text })} />
        {/each}
      </div>
    {/if}
    {#if (attachments?.length ?? 0) || context}
      <div class="attachments" transition:slide={{ duration: SLIDE, easing: cubicOut }}>
        {#if context}
          <span class="chip context" transition:scale={{ duration: DUR, start: 0.9 }} use:tooltip={"Open beside the chat: it goes with your message"}>
            <Icon name="file" size={12} />
            <span class="chip-name" title={context}>{shortName(context)}</span>
            <button use:tooltip={"Leave it out"} aria-label="Leave {shortName(context)} out" on:click={() => dispatch("dropContext")}>
              <Icon name="close" size={12} />
            </button>
          </span>
        {/if}
        {#each attachments ?? [] as a (a)}
          <span class="chip" transition:scale={{ duration: DUR, start: 0.9 }}>
            {#if thumbs[a]}
              <button class="thumb" aria-label="View {shortName(a)}" use:tooltip={"View"} on:click={() => viewImage(thumbs[a] ?? "", shortName(a))}>
                <img src={thumbs[a]} alt="" draggable="false" />
              </button>
            {:else}<Icon name="file" size={12} />{/if}
            <span class="chip-name" title={a}>{shortName(a)}</span>
            <button use:tooltip={`Remove ${a}`} on:click={() => (attachments = attachments.filter((x) => x !== a))}>
              <Icon name="close" size={12} />
            </button>
          </span>
        {/each}
      </div>
    {/if}

    <textarea
      bind:this={textarea}
      bind:value={input}
      rows="1"
      aria-label="Message"
      {placeholder}
      on:keydown={onKeydown}
      on:input={onInput}
      on:focus={() => (focused = true)}
      on:blur={() => (focused = false)}
      on:paste={onPaste}
    />

    <div class="tools">
      <ModelPicker bind:this={picker} bind:value={model} bind:open={pickerOpen} {board} on:unavailable />
      {#if efforts.length > 1}
        <button
          bind:this={effortBtn}
          class="text"
          class:open={effortOpen}
          use:tooltip={"Effort"}
          aria-haspopup="menu"
          aria-expanded={effortOpen}
          on:click|stopPropagation={toggleEffort}
        >{effortLabel(effort)}</button>
      {/if}
      <button
        bind:this={permBtn}
        class="text perm-btn"
        class:open={permOpen}
        aria-haspopup="menu"
        aria-expanded={permOpen}
        on:click|stopPropagation={togglePerm}
      >{perm.label}</button>
      {#if remoteHost}
        <button
          class="text"
          disabled={remoteLocked}
          aria-pressed={remote}
          use:tooltip={remoteLocked ? "A session stays where it started" : remote ? "Run on this computer instead" : `Run on ${remoteHost} instead`}
          on:click|stopPropagation={() => dispatch("remote", { on: !remote })}
        >
          <span class="truncate">{remote ? remoteHost : "This computer"}</span>
        </button>
      {/if}
      <div class="acts">
        {#if started && !hero}
          <button
            class="icon fold"
            class:on={$folding}
            aria-pressed={$folding}
            aria-label={$folding ? "Keep the composer open" : "Fold the composer while reading"}
            use:tooltip={$folding ? "Keep the composer open" : "Fold the composer while reading"}
            on:click={toggleFold}
          ><Icon name="chevDown" /></button>
        {/if}
        {#if ring}
          <span
            class="icon usage"
            class:hot={ring.used_percent >= 80}
            role="img"
            use:tooltip={usageRows.join("\n")}
            aria-label={`Plan limits: ${usageRows.join(", ")}`}
          >
            <svg class="ring" viewBox="0 0 16 16" aria-hidden="true">
              <circle class="track" cx="8" cy="8" r="6" pathLength="100" />
              <circle class="fill" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="{Math.min(100, ring.used_percent)} 100" transform="rotate(-90 8 8)" />
            </svg>
            <span class="usage-n">{Math.round(Math.min(100, ring.used_percent))}%</span>
          </span>
        {/if}
        <button class="icon" aria-label="Attach files" use:tooltip={"Attach files"} on:click={pickFiles}><Icon name="paperclip" /></button>

        {#if streaming && !canSubmit}
          <button class="go stop" use:tooltip={"Stop"} on:click={() => dispatch("stop")}><svg class="square" width="9" height="9" viewBox="0 0 9 9" aria-hidden="true"><rect width="9" height="9" rx="2" /></svg></button>
        {:else}
          <button class="go" class:ready={canSubmit} use:tooltip={"Send (Enter)"} disabled={!canSubmit} on:click={submit}>
            <Icon name="arrowUp" />
          </button>
        {/if}
      </div>
    </div>
  </div>

  {#if attachError}<div class="error" role="alert">{attachError}</div>{/if}

  {#if projOpen}
    <ProjectMenu
      anchor={projBtn}
      {folder}
      {project}
      {branch}
      {remote}
      {remoteHost}
      {remoteCwd}
      on:close={() => (projOpen = false)}
      on:error={(e) => (attachError = e.detail.text)}
      on:folder
      on:project
      on:remoteFolder
    />
  {/if}

  {#if branchOpen}
    <div class="menu-pop" data-ui-list style={branchStyle} use:popover={{ anchor: branchBtn, close: () => (branchOpen = false) }} transition:fly={{ y: branchStyle.includes("bottom:") ? 6 : -6, duration: DUR, easing: cubicOut }}>
      <button class="opt" class:on={!worktree} on:click={() => pickBranch("")}>
        <Icon name="folder" />
        <span class="name">This folder</span>
        <span class="count">{branch}</span>
      </button>
      <div class="sep" />
      <p class="pop-head">New worktree from</p>
      {#each branchList as b (b)}
        <button class="opt" class:on={worktree === b} on:click={() => pickBranch(b)}>
          <Icon name="branch" />
          <span class="name truncate">{b}</span>
        </button>
      {:else}
        <p class="pop-empty">No branches found.</p>
      {/each}
    </div>
  {/if}

  {#if effortOpen}
    <div class="menu-pop" data-ui-list style={effortStyle} use:popover={{ anchor: effortBtn, close: () => (effortOpen = false) }} transition:fly={{ y: effortStyle.includes("bottom:") ? 6 : -6, duration: DUR, easing: cubicOut }}>
      {#each efforts as level (level)}
        <button
          class="opt"
          class:on={effort === level}
          on:click={() => {
            effort = level;
            effortOpen = false;
          }}
        >
          <span class="name">{effortLabel(level)}</span>
          {#if effort === level}<span class="tick"><Icon name="check" /></span>{/if}
        </button>
      {/each}
    </div>
  {/if}

  {#if permOpen}
    <div class="menu-pop" data-ui-list style={permStyle} use:popover={{ anchor: permBtn, close: () => (permOpen = false) }} transition:fly={{ y: permStyle.includes("bottom:") ? 6 : -6, duration: DUR, easing: cubicOut }}>
      {#each PERMS as p (p.id)}
        {@const off = permissionBlocked(p.id, policy)}
        <button
          class="opt"
          class:on={permission === p.id}
          disabled={!!off}
          title={off || p.title}
          on:click={() => {
            permission = p.id;
            permOpen = false;
          }}
        >
          <span class="name">{p.title}</span>
          {#if permission === p.id}<span class="tick"><Icon name="check" /></span>{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .ob {
    position: relative;
    width: 100%;
    min-width: 0;
    margin: 0 auto;
  }

  /* On Home the line hangs above the box, so the box alone is what centres. */
  .ob.hero .where {
    position: absolute;
    bottom: 100%;
    left: 0;
    right: 0;
  }
  .where {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: var(--space);
    min-width: 0;
    margin: 0 0 calc(var(--space) * 2) calc(var(--space) * 3);
    font-size: var(--fs-sm);
    line-height: 1.4;
    color: var(--muted);
  }
  .where-name,
  .where-branch {
    min-width: 0;
    max-width: 100%;
    padding: 0;
    overflow: hidden;
    background: none;
    border: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    line-height: inherit;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }
  .where-name.quiet {
    color: var(--muted);
  }
  .where-name:hover,
  .where-branch:hover,
  .where-name.quiet:hover {
    color: var(--text);
  }

  .box {
    position: relative;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    padding: calc(var(--space) * 3);
    background: var(--surface-float);
    border: none;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
    box-shadow: none;
  }
  /* Folding: the tool row shrinks away and fades while the box keeps its
     foot, so the message line glides down onto the send button, which never
     moves: it sits in the box's corner, folded or not. */
  .tools {
    height: calc(var(--space) * 6);
    overflow: clip;
    overflow-clip-margin: calc(var(--space) * 2);
    transition:
      height var(--dur-slow) var(--ease-even),
      margin var(--dur-slow) var(--ease-even);
  }
  /* Everything on the tool row but the arrow fades as it goes. */
  .tools > :global(:not(.acts)),
  .acts > :not(.go) {
    transition: opacity var(--dur) ease;
  }
  .box.folded .tools > :global(:not(.acts)),
  .box.folded .acts > :not(.go) {
    opacity: 0;
  }
  .acts {
    padding-right: calc(var(--space) * 8);
  }
  .go {
    position: absolute;
    right: calc(var(--space) * 3);
    /* Centred on the tool row; folded, the message line comes down onto
       that same centre, so the arrow stays where it is. */
    bottom: calc(var(--space) * 3 - 0.5px);
  }
  .box.folded .tools {
    height: 0;
    /* Lifts the one line's text onto the arrow's centre. */
    margin-top: calc(1.45 * var(--fs-base) / 2 - var(--space) * 6);
  }
  .box.folded .tools > :global(:not(.acts)),
  .box.folded .acts > :not(.go) {
    pointer-events: none;
    visibility: hidden;
    transition: opacity var(--dur) ease, visibility 0s var(--dur);
  }
  .box.folded .quoted,
  .box.folded .attachments,
  .box.folded .held {
    display: none;
  }
  /* One line when folded, whatever blank lines were left in it. */
  .box.folded textarea {
    height: calc(var(--space) * 6) !important;
    overflow: hidden;
    padding-right: calc(var(--space) * 8);
  }
  .fold :global(svg) {
    transition: transform var(--dur) ease;
  }
  .fold.on :global(svg) {
    transform: rotate(180deg);
  }
  textarea {
    width: 100%;
    min-width: 0;
    min-height: calc(var(--space) * 6);
    max-height: 40vh;
    padding: 0;
    background: transparent;
    border: none;
    outline: none;
    resize: none;
    color: var(--text);
    font-size: var(--fs-base);
    line-height: 1.45;
    user-select: text;
  }
  textarea:focus {
    border-color: transparent !important;
    box-shadow: none !important;
  }
  textarea::placeholder {
    color: var(--muted);
  }

  /* One pixel over 24, so the arrow's line (pixel 8 of its 16) and the
     stop square sit in the exact middle: an even button can't centre a
     one-pixel line. The icon sits at the inset, not flex-centred, so it
     stays on whole pixels. */
  .go {
    width: calc(var(--space) * 6 + 1px);
    height: calc(var(--space) * 6 + 1px);
    flex: none;
    display: inline-flex;
    align-items: flex-start;
    justify-content: flex-start;
    padding: var(--space);
    background: none;
    border: none;
    color: var(--muted);
    cursor: pointer;
  }
  /* Something to send: the arrow on a control's fill, like the rest of the
     composer's buttons, not a bright disc behind it. */
  .go.ready:not(:disabled),
  .go.stop {
    background: var(--selected);
    border-radius: var(--radius-ctl);
    color: var(--text);
  }
  .go.ready:not(:disabled):hover,
  .go.stop:hover {
    background: var(--fill-hover);
  }
  .go:active:not(:disabled) {
    transform: scale(0.94);
    transition-duration: var(--dur-fast);
  }
  .go:disabled {
    cursor: default;
  }
  /* Running: the same tile, a stop square in its exact middle. */
  .go.stop:hover {
    color: var(--bad-text);
  }
  /* A square that reads as one: a small corner, not the marks' --radius-sm,
     which would round 9px into a dot. */
  .square {
    flex: none;
    margin: var(--space);
    fill: currentColor;
  }

  .tools {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    min-width: 0;
  }
  .tools .text,
  .tools :global(.model) {
    display: inline-flex;
    align-items: center;
    flex: none;
    height: calc(var(--space) * 6);
    max-width: 200px;
    min-width: 0;
    padding: 0;
    background: none;
    border: none;
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    line-height: 1.45;
    cursor: pointer;
  }
  .tools .text:hover:not(:disabled),
  .tools .text.open,
  .tools :global(.model:hover),
  .tools :global(.model.open) {
    color: var(--text);
  }
  .tools .text:disabled {
    cursor: default;
  }
  .tools :global(.model .ver) {
    font-size: inherit;
  }
  .acts {
    display: inline-flex;
    align-items: center;
    flex: none;
    gap: calc(var(--space) * 2);
    margin-left: auto;
  }
  .icon {
    width: calc(var(--space) * 6);
    height: calc(var(--space) * 6);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    color: var(--muted);
    cursor: pointer;
  }
  .icon:hover {
    color: var(--text);
  }
  /* The plan limit: a ring and its figure, so it reads at a glance. */
  .usage {
    width: auto;
    gap: var(--space);
    padding: 0 var(--space);
    cursor: default;
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }
  .usage.hot {
    color: var(--warn-text);
  }
  .ring {
    width: calc(var(--space) * 4);
    height: calc(var(--space) * 4);
  }
  .ring circle {
    fill: none;
    stroke-width: 2.4;
  }
  /* Tints of the text, not the accent or --line: both can sit too close to
     the composer's own fill on some themes. */
  .ring .track {
    stroke: color-mix(in srgb, var(--text) 18%, transparent);
  }
  .ring .fill {
    stroke: var(--text);
  }
  .usage.hot .ring .fill {
    stroke: var(--warn-text);
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .queue {
    display: flex;
    flex-direction: column;
    margin: 0 0 calc(var(--space) * 2);
    padding: var(--space);
    background: var(--fill);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
  }
  .queue-head {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h);
    padding: 0 calc(var(--space) * 2);
    font-size: var(--fs-sm);
  }
  .queue-title {
    font-weight: 600;
  }
  .queue-note {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .queue-resume {
    flex: none;
    height: var(--h-sm);
    padding: 0 calc(var(--space) * 3);
    background: var(--accent);
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--bg);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 600;
    cursor: pointer;
  }
  .queue-rows {
    display: flex;
    flex-direction: column;
    max-height: 200px;
    overflow-y: auto;
  }
  .queue-item {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h);
    padding: 0 var(--space) 0 calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    cursor: grab;
  }
  .queue-item:hover,
  .queue-item:focus-within {
    background: var(--hover);
  }
  .queue-item.dragover {
    box-shadow: inset 0 2px 0 var(--accent);
  }
  .queue-num {
    flex: none;
    min-width: 12px;
    font-size: var(--fs-xs);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .queue-text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: calc(var(--space) * 2);
    padding: 0;
    background: none;
    border: none;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }
  .queue-text > span:first-child {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .queue-detail {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .queue-acts {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    opacity: 0;
    transition: opacity var(--dur) ease;
  }
  .queue-item:hover .queue-acts,
  .queue-item:focus-within .queue-acts {
    opacity: 1;
  }
  .queue-acts button {
    width: var(--h-sm);
    height: var(--h-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    color: var(--muted);
    cursor: pointer;
  }
  .queue-acts button:hover {
    background: var(--fill-hover);
    color: var(--text);
  }
  .held {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: 26px;
    flex: none;
    margin: 0;
    padding: 0 var(--space) 0 calc(var(--space) * 3);
    background: var(--hover);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .held-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .held button {
    width: 18px;
    height: 18px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .held button.held-side {
    width: auto;
    padding: 0 calc(var(--space) * 2);
    font: inherit;
    font-size: var(--fs-sm);
  }
  .held.blind > :global(svg) {
    flex: none;
    color: var(--warn-text);
  }
  .held button:hover {
    color: var(--text);
  }
  .attachments {
    display: flex;
    flex-wrap: wrap;
    gap: calc(var(--space) * 2);
  }
  .quoted {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    max-height: 40vh;
    overflow-y: auto;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h);
    max-width: 220px;
    padding: 0 var(--space) 0 calc(var(--space) * 3);
    background: var(--surface);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .chip img {
    width: 18px;
    height: 18px;
    object-fit: cover;
    border-radius: var(--radius-sm);
  }
  .chip .thumb {
    display: inline-flex;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    cursor: zoom-in;
  }
  .chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .chip button {
    width: 22px;
    height: 22px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: 50%;
    color: var(--muted);
    cursor: pointer;
  }
  .chip button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .error {
    padding: var(--space) calc(var(--space) * 3) 0;
    font-size: var(--fs-xs);
    color: var(--bad-text);
  }
  .suggest {
    position: absolute;
    left: 0;
    right: 0;
    bottom: calc(100% + 6px);
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: var(--space);
    max-height: 240px;
    padding: var(--space);
    overflow-y: auto;
    background: var(--surface-raised);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
  }
  .suggest button {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: calc(var(--space) * 2) calc(var(--space) * 2);
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-md);
    text-align: left;
    cursor: pointer;
  }
  .suggest button.on,
  .suggest button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .mono {
    font-family: var(--mono);
    font-size: var(--fs-sm);
  }
  .hint {
    margin-left: auto;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .menu-pop {
    width: 260px;
    padding: var(--space);
    overflow-y: auto;
  }
  .tick {
    display: inline-flex;
    color: var(--text);
  }
  .pop-empty {
    margin: 0;
    padding: calc(var(--space) * 2) calc(var(--space) * 2) calc(var(--space) * 2);
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .pop-head {
    margin: 0;
    padding: var(--space) calc(var(--space) * 3) var(--space);
    font-size: var(--fs-xs);
    font-weight: 600;
    color: var(--muted);
  }
  .sep {
    height: 1px;
    margin: var(--space) calc(var(--space) * 2);
    background: var(--edge);
  }
  .count {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    width: 100%;
    height: var(--h-field);
    padding: 0 calc(var(--space) * 2);
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .opt:hover:not(.on) {
    background: var(--hover);
  }
  .opt.on {
    background: var(--selected);
  }
  .opt.on :global(svg) {
    color: var(--accent);
  }
  .opt:disabled {
    opacity: var(--disabled);
    cursor: default;
  }
  .name {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-md);
  }
</style>
