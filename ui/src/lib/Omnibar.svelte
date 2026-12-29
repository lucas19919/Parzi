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
  import { SLIDE, easeOut } from "./motion";
  import { createEventDispatcher, onDestroy, onMount, tick } from "svelte";
  import { slide } from "svelte/transition";
  import { open } from "@tauri-apps/plugin-dialog";
  import Icon from "./Icon.svelte";
  import QuoteCard from "./QuoteCard.svelte";
  import type { Quote } from "./quotes";
  import ModelPicker from "./ModelPicker.svelte";
  import ProjectMenu from "./ProjectMenu.svelte";
  import { api, type ProviderStatus } from "./api";
  import { effortLabel, effortsFor, familyOf, fitEffort, seesImages, shownOf } from "./providerRows";
  import { permissionBlocked } from "./permission";
  import { placeAbove } from "./popover";
  import { tooltip } from "./tooltip";
  import { dropBox, taking, type DropBox } from "./dropFiles";
  import { limitsFor, ringWindow } from "./limits";
  import { shortAttachment } from "./paths";
  import { setOverlay } from "./overlay";
  import QueueCard from "./omnibar/QueueCard.svelte";
  import WhereLine from "./omnibar/WhereLine.svelte";
  import SuggestPop from "./omnibar/SuggestPop.svelte";
  import AttachmentChips from "./omnibar/AttachmentChips.svelte";
  import OptionMenu from "./omnibar/OptionMenu.svelte";
  import BranchPick from "./omnibar/BranchPick.svelte";
  import BlindNotice from "./omnibar/BlindNotice.svelte";
  import {
    IMAGE,
    MAX_ATTACH,
    PERMS,
    TOO_MANY,
    mentionQuery,
    mergeAttachments,
    placeholderFor,
    readDataUrl,
    slashMatches,
    slashQueryOf,
    stepIndex,
    usageRow,
    withMention,
  } from "./omnibar/logic";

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
  $: usageRows = usageWindows.map((w) => usageRow(w));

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
  let attachError = "";
  let attachErrorTimer = 0;
  $: if (attachError) {
    clearTimeout(attachErrorTimer);
    attachErrorTimer = window.setTimeout(() => (attachError = ""), 6000);
  }
  let atSeq = 0;
  let atTimer = 0;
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
  $: permOptions = PERMS.map((p) => {
    const off = permissionBlocked(p.id, policy);
    return { id: p.id, label: p.title, title: off || p.title, disabled: !!off };
  });
  $: effortOptions = efforts.map((level) => ({ id: level, label: effortLabel(level) }));
  $: slashQuery = slashQueryOf(input);
  $: slashItems = slashMatches(slashQuery);
  $: if (slashIndex >= slashItems.length) slashIndex = 0;
  $: if (!Array.isArray(attachments)) attachments = [];
  $: if (!Array.isArray(queue)) queue = [];

  export function focus() {
    textarea?.focus();
  }

  export function openModels() {
    picker?.show();
  }

  $: placeholder = placeholderFor({ hint, quotes: quotes.length, streaming, where: !!(folder || remoteCwd) });
  $: blind = !!model && (attachments ?? []).some((a) => IMAGE.test(a)) && !seesImages(model, board);
  $: canSubmit = !!input.trim() || attachments.length > 0;

  function submit() {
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

  function onKeydown(e: KeyboardEvent) {
    if (slashItems.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      slashIndex = stepIndex(slashItems.length, slashIndex, e.key === "ArrowDown" ? 1 : -1);
    } else if (atItems.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      atIndex = stepIndex(atItems.length, atIndex, e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && canSide) {
      e.preventDefault();
      if (canSubmit) dispatch("side");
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
    const query = mentionQuery(input);
    if (query === null || !folder) {
      atItems = [];
      clearTimeout(atTimer);
      return;
    }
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
    input = withMention(input, item);
    addAttachments([item]);
    atItems = [];
    textarea?.focus();
  }

  function addAttachments(paths: string[]) {
    const { next, over } = mergeAttachments(attachments, paths, folder);
    if (over) attachError = TOO_MANY;
    if (next) attachments = next;
  }

  // Files dragged onto the window (lib/windowEvents).
  let boxEl: HTMLElement;
  let mine: DropBox | null = null;
  onMount(() => {
    mine = {
      el: boxEl,
      add(paths) {
        addAttachments(paths);
        textarea?.focus();
      },
    };
    return dropBox(mine);
  });

  // Each file is looked at once, however it came (a draft kept from
  // yesterday too): one that cannot go leaves, and the composer says why.
  let checkedIn = "";
  let checked = new Set<string>();
  $: void checkFiles(attachments, remote ? "" : folder);
  async function checkFiles(list: string[], dir: string) {
    if (dir !== checkedIn) checked = new Set();
    checkedIn = dir;
    const fresh = list.filter((a) => !checked.has(a));
    if (!fresh.length) return;
    for (const a of fresh) checked.add(a);
    const bad = await api.checkAttachments(dir, fresh).catch(() => []);
    if (!Array.isArray(bad) || !bad.length || dir !== checkedIn) return;
    const gone = new Set(bad.map(([path]) => path));
    for (const path of gone) checked.delete(path);
    attachments = attachments.filter((a) => !gone.has(a));
    attachError = bad.map(([path, why]) => `${shortAttachment(path)} was left out: ${why}.`).join(" ");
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

  async function stageImages(files: FileList) {
    attachError = "";
    const images = [...files].filter((f) => f.type.startsWith("image/") || IMAGE.test(f.name));
    const room = Math.max(0, MAX_ATTACH - attachments.length);
    if (images.length > room) attachError = TOO_MANY;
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
  <QueueCard {queue} paused={queuePaused} {canSide} on:unhold on:sideHeld on:sendHeldNow on:dropHeld on:moveHeld on:resumeQueue />

  <WhereLine
    {started}
    {remote}
    {remoteHost}
    {remoteCwd}
    {project}
    {folder}
    {folderLocked}
    {branch}
    {worktree}
    {projOpen}
    {branchOpen}
    bind:projBtn
    bind:branchBtn
    on:projectMenu={toggleProject}
    on:branchMenu={toggleBranch}
  />

  <div class="box" class:folded class:taking={!!mine && $taking === mine} role="group" aria-label="Composer" bind:this={boxEl}>
    <SuggestPop {slashItems} bind:slashIndex {atItems} {atIndex} on:run={(e) => runSlash(e.detail.name)} on:mention={(e) => pickMention(e.detail.item)} />

    <BlindNotice show={blind} name={blind ? shownOf(model, board).name : ""} on:change={() => picker?.show()} />

    {#if quotes.length}
      <div class="quoted" transition:slide={{ duration: SLIDE, easing: easeOut }}>
        {#each quotes as q (q.text)}
          <QuoteCard quote={q} removable on:drop={() => dispatch("dropQuote", { text: q.text })} />
        {/each}
      </div>
    {/if}
    <AttachmentChips {attachments} {context} {folder} on:remove={(e) => (attachments = attachments.filter((x) => x !== e.detail.path))} on:dropContext />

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
        ><span class="truncate">{effortLabel(effort)}</span></button>
      {/if}
      <button
        bind:this={permBtn}
        class="text perm-btn"
        class:open={permOpen}
        aria-haspopup="menu"
        aria-expanded={permOpen}
        on:click|stopPropagation={togglePerm}
      ><span class="truncate">{perm.label}</span></button>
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
    <BranchPick style={branchStyle} anchor={branchBtn} close={() => (branchOpen = false)} {branch} {worktree} branches={branchList} on:pick={(e) => pickBranch(e.detail.base)} />
  {/if}

  {#if effortOpen}
    <OptionMenu
      style={effortStyle}
      anchor={effortBtn}
      close={() => (effortOpen = false)}
      options={effortOptions}
      value={effort}
      on:pick={(e) => {
        effort = e.detail.id;
        effortOpen = false;
      }}
    />
  {/if}

  {#if permOpen}
    <OptionMenu
      style={permStyle}
      anchor={permBtn}
      close={() => (permOpen = false)}
      options={permOptions}
      value={permission}
      on:pick={(e) => {
        permission = e.detail.id;
        permOpen = false;
      }}
    />
  {/if}
</div>

<style>
  .ob {
    position: relative;
    width: 100%;
    min-width: 0;
    margin: 0 auto;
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
  /* What is dragged over the window lands here. */
  .box.taking {
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }
  /* Folding: the tool row shrinks away and fades while the box keeps its
     foot, so the message line glides down onto the send button, which never
     moves: it sits in the box's corner, folded or not. */
  .tools {
    height: calc(var(--space) * 6);
    overflow: clip;
    overflow-clip-margin: calc(var(--space) * 2);
    transition:
      height var(--dur-move) var(--ease-out),
      margin var(--dur-move) var(--ease-out);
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
  .box.folded :global(.attachments),
  .box.folded :global(.held) {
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
  /* The hint stays on its one line, cut short where there is no room. */
  textarea:placeholder-shown {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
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
    container: tools / inline-size;
  }
  /* A long label gives way before the buttons do. */
  .tools .text,
  .tools :global(.model) {
    display: inline-flex;
    align-items: center;
    flex: 0 1 auto;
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
  /* A narrow side pane: the plan limit's figure goes, then its ring, then
     the model's name down to its mark. Every control stays. */
  @container tools (max-width: 380px) {
    .usage-n {
      display: none;
    }
  }
  @container tools (max-width: 320px) {
    .usage {
      display: none;
    }
  }
  @container tools (max-width: 260px) {
    .tools :global(.model:has(> .mark) > span) {
      display: none;
    }
    .acts {
      gap: var(--space);
    }
  }

  .quoted {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    max-height: 40vh;
    overflow-y: auto;
  }
  .error {
    padding: var(--space) calc(var(--space) * 3) 0;
    font-size: var(--fs-xs);
    color: var(--bad-text);
  }
</style>
