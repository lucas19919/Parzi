<script lang="ts">
  import { createEventDispatcher, onDestroy, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import PageView from "./PageView.svelte";
  import FileReader from "./FileReader.svelte";
  import FileTree from "./FileTree.svelte";
  import SideChat from "./SideChat.svelte";
  import SubagentsPane from "./SubagentsPane.svelte";
  import TerminalView from "./TerminalView.svelte";
  import { terminalsById } from "./terminals";
  import { seedOf, type SubagentRow } from "./timeline";
  import { dragWidth } from "./dragWidth";
  import ResizeGrip from "./ResizeGrip.svelte";
  import { api, type SessionMeta } from "./api";
  import { INFO_TAB, leafName, underFolder, type PaneState } from "./sidePane";
  import { toAddress, type ArtifactDoc, type Tab } from "./tabs";
  import { tooltip } from "./tooltip";
  import { fade } from "svelte/transition";
  import { DUR, EASE_OUT, MOVE } from "./motion";
  import { DRAWER_ROOM } from "./paneStore";

  export let pane: PaneState;
  /** The page tabs behind the pane's browser items. */
  export let pages: Tab[] = [];
  /** Docs of the pane's open files, by item id. */
  export let docs: Record<string, ArtifactDoc> = {};
  export let folder = "";
  /** The session's plan, shown in a Plan tab. */
  export let plan: SessionMeta["plan"] = null;
  /** The subagents the session started, shown in a Subagents tab. */
  export let subagents: SubagentRow[] = [];
  /** What a side chat sits beside: the session on screen and the composer's model. Null where there is no session. */
  export let chat: { parent: string; title: string; model: string; effort: string } | null = null;
  /** Whether the pinned Session info tab is available (active session, not bare Home). */
  export let hasInfo = false;
  /** Number of running helper agents, shown as a subtle dot on the pinned icon. */
  export let infoCount = 0;
  export let width = 520;
  export let minWidth = 300;
  export let maxWidth = 960;
  export let open = true;
  export let maximized = false;
  /** A tab on the pane's left edge that collapses it, and brings it back when shut. */
  export let handle = false;
  /** Inside a shared session card: no outer frame or margins, just a quiet left hairline. */
  export let joined = false;
  /** The window is too narrow to dock: the pane floats over the stage, and
   *  a click beside it or Escape puts it away. */
  export let drawer = false;
  /** What the pane belongs to (a tab). Opening or closing it for the same
   *  tab slides it, unless the card comes or goes with it; a change of tab shows it as it is, at once. */
  export let key = "";

  // Opening, the pane takes its width at once (easing the width would lay the thread out again
  // on every frame) and slides in from the stage's edge, handle and all, on the composer's pace.
  let aside: HTMLElement;
  let leaving = false;
  let wasOpen = open;
  let wasKey = key;
  let wasJoined = joined;
  let slide: Animation | null = null;
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  $: moved(open, key, joined);
  function moved(now: boolean, at: string, inCard: boolean) {
    const carried = inCard !== wasJoined;
    wasJoined = inCard;
    if (now === wasOpen && at === wasKey) return;
    const animate = now !== wasOpen && at === wasKey && !carried && !maximized && !quiet();
    wasOpen = now;
    wasKey = at;
    slide?.cancel();
    slide = null;
    clearTimeout(leaveTimer);
    leaving = false;
    if (!animate || !aside) return;
    const away = `translateX(${aside.offsetWidth || width}px)`;
    if (now) {
      slide = aside.animate([{ transform: away }, { transform: "none" }], { duration: MOVE, easing: EASE_OUT });
    } else {
      leaving = true;
      slide = aside.animate([{ transform: "none" }, { transform: away }], { duration: MOVE, easing: EASE_OUT, fill: "forwards" });
      leaveTimer = setTimeout(() => {
        leaving = false;
        slide?.cancel();
        slide = null;
      }, MOVE);
    }
  }
  function quiet(): boolean {
    return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  }
  onDestroy(() => clearTimeout(leaveTimer));
  $: shown = open || leaving;
  /** Its width can be dragged, by the edge or the notch. */
  $: sizes = open && !maximized && !drawer;

  // Picking another tab in the open pane (the launcher giving way to a side chat, say) fades the
  // new content in instead of swapping it in one frame.
  let card: HTMLElement;
  let activeWas = pane.active;
  let activeFor = key;
  $: picked(pane.active, key);
  async function picked(active: string, at: string) {
    const fade = active !== activeWas && at === activeFor && open && !leaving && !quiet();
    activeWas = active;
    activeFor = at;
    if (!fade || (slide && slide.playState === "running")) return;
    await tick();
    (card?.firstElementChild as HTMLElement | null)?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: DUR, easing: EASE_OUT });
  }

  type Launch = "browser" | "files" | "terminal" | "plan" | "chat" | "agents";
  const dispatch = createEventDispatcher<{
    /** from: the New tab the pick fills, if any. */
    add: { kind: Launch; url?: string; from?: string };
    openSubagent: { id: string; title: string };
    settings: { section: string };
    openSession: { id: string };
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
    dismiss: void;
    reveal: void;
    resize: { width: number };
    openFile: { path: string };
    navigate: { id: string; url: string };
    error: { text: string };
    openTab: { url: string };
    recover: { id: string };
    resume: { id: string };
    attach: { id: string };
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: items = pane.items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = hasInfo && pane.active === INFO_TAB;
  $: current = showingInfo ? null : (items.find((i) => i.id === pane.active) ?? null);
  $: page = current?.kind === "browser" ? (pageOf(current.id) ?? null) : null;
  // A terminal in here waits for the person; shown on the handle of a shut pane.
  $: asked = items.some((i) => i.terminal && $terminalsById[i.terminal]?.waiting);
  $: fills = current?.kind === "new" ? current.id : undefined;

  // Quick URL / search input on the empty launcher.
  let launchUrl = "";
  function launchBrowse() {
    const url = toAddress(launchUrl);
    if (!url) return;
    launchUrl = "";
    dispatch("add", { kind: "browser", url, from: fills });
  }

  // The files list: the session folder, narrowed as you type.
  let query = "";
  let found: string[] = [];
  let listing = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  // An empty box shows the folder tree; typing searches the whole project.
  $: if (current?.kind === "files" && query.trim()) search(folder, query);
  function search(root: string, q: string) {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      listing = true;
      found = await api.listFiles(root, q).catch(() => []);
      listing = false;
    }, 120);
  }

  const LAUNCH: { kind: Launch; icon: IconName; label: string; hint: string }[] = [
    { kind: "browser", icon: "globe", label: "Browser", hint: "Open a web page" },
    { kind: "files", icon: "folder", label: "Files", hint: "Browse project files" },
    { kind: "terminal", icon: "terminal", label: "Terminal", hint: "Run commands yourself" },
    { kind: "plan", icon: "plan", label: "Plan", hint: "View session checklist" },
    { kind: "chat", icon: "chat", label: "Side chat", hint: "Ask without leaving the session" },
    { kind: "agents", icon: "bot", label: "Subagents", hint: "View agents working now" },
  ];
  $: steps = plan?.items ?? [];
  $: stepsDone = steps.filter((i) => i.state === "done").length;
  $: planPct = steps.length ? Math.round((stepsDone / steps.length) * 100) : 0;
</script>

{#if drawer && open}
  <button class="scrim" tabindex="-1" aria-label="Close side pane" transition:fade={{ duration: DUR }} on:click={() => dispatch("dismiss")} />
{/if}
<aside
  bind:this={aside}
  class="pane"
  class:shut={!shown}
  class:leaving
  class:max={maximized}
  class:joined
  class:drawer
  aria-label="Side pane"
  style={maximized ? "" : drawer ? `width: ${shown ? `min(${width}px, calc(100% - ${DRAWER_ROOM}px))` : "0px"}` : `width: ${shown ? width : 0}px`}
>
  {#if sizes}<ResizeGrip label="Resize side pane" {width} min={minWidth} max={maxWidth} on:resize />{/if}
  {#if handle && !maximized}
    <button
      class="edge"
      class:sizes
      class:calls={(infoCount > 0 || asked) && !open}
      aria-label={open ? "Collapse side pane" : asked ? "Open side pane, a terminal is waiting for you" : infoCount > 0 ? `Open side pane, ${infoCount} running` : "Open side pane"}
      aria-expanded={open}
      use:dragWidth={{ width, min: minWidth, max: maxWidth, on: sizes, resize: (to) => dispatch("resize", { width: to }) }}
      use:tooltip={open ? (sizes ? "Drag to resize, click to collapse" : "Collapse") : "Side pane (Ctrl+B / Ctrl+J)"}
      on:click={() => dispatch(open ? "dismiss" : "reveal")}
    >
      <i />
    </button>
  {/if}
  <div class="card sheet" bind:this={card} inert={!open} tabindex="-1" data-pane-focus>
    {#if showingInfo}
      <div class="body">
        <slot name="info" />
      </div>
    {:else if page}
      {#key page.id}
        <PageView
          tab={page}
          attach
          flush
          on:attach={() => page && dispatch("attach", { id: page.id })}
          on:navigate={(e) => page && dispatch("navigate", { id: page.id, url: e.detail.url })}
          on:error
          on:openTab
          on:recover={() => page && dispatch("recover", { id: page.id })}
          on:resume={() => page && dispatch("resume", { id: page.id })}
        />
      {/key}
    {:else}
      <div class="body">
        {#if current?.kind === "files"}
          <div class="files">
            <label class="find">
              <Icon name="search" />
              <!-- svelte-ignore a11y-autofocus -->
              <input bind:value={query} placeholder={folder ? "Search files" : "No folder for this session"} disabled={!folder} autofocus spellcheck="false" />
            </label>
            <div class="list">
              {#if !query.trim()}
                {#if folder}
                  <FileTree root={folder} on:open={(e) => dispatch("openFile", { path: underFolder(folder, e.detail.rel) })} />
                {/if}
              {:else}
              {#each found as rel (rel)}
                <button class="opt sm" title={rel} on:click={() => dispatch("openFile", { path: underFolder(folder, rel) })}>
                  <Icon name="file" />
                  <span class="name">{leafName(rel)}</span>
                  <span class="dir">{rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : ""}</span>
                </button>
              {:else}
                {#if folder && !listing}<p class="none">No files match</p>{/if}
              {/each}
              {/if}
            </div>
          </div>
        {:else if current?.kind === "file" && docs[current.id]}
          {#key `${current.id}:${docs[current.id].version}`}
            <FileReader doc={docs[current.id]} {folder} full />
          {/key}
        {:else if current?.kind === "chat" || current?.kind === "agent"}
          {@const item = current}
          {@const asked = item.kind === "agent" ? subagents.find((x) => x.id === item.agent) : undefined}
          {#key item.id}
            <SideChat
              {item}
              seed={asked ? seedOf(asked) : []}
              seedRunning={!!asked?.running}
              parent={chat?.parent ?? ""}
              parentTitle={(item.kind === "agent" ? item.title : chat?.title) ?? ""}
              model={chat?.model ?? ""}
              effort={chat?.effort ?? ""}
              {folder}
              on:open={(e) => dispatch("openSession", { id: e.detail.session })}
              on:settings
            />
          {/key}
        {:else if current?.kind === "terminal"}
          {@const info = $terminalsById[current.terminal ?? ""]}
          {#key current.id}
            {#if info}<TerminalView {info} />{/if}
          {/key}
        {:else if current?.kind === "agents"}
          <SubagentsPane {subagents} on:openSubagent />
        {:else if current?.kind === "plan"}
          <div class="plan">
            <div class="plan-head">
              <div class="plan-meta">
                <span class="t-section">Plan</span>
                {#if steps.length}<span class="plan-count">{stepsDone} of {steps.length}</span>{/if}
              </div>
              {#if plan?.doc?.trim()}
                <button class="btn sm" on:click={() => plan?.doc && dispatch("openFile", { path: plan.doc.trim() })}>Open doc</button>
              {/if}
            </div>
            {#if steps.length}
              <div class="plan-bar" aria-hidden="true"><i style="width: {planPct}%" /></div>
            {/if}
            {#if plan?.summary}<p class="plan-sub">{plan.summary}</p>{/if}
            {#if steps.length}
              <ul>
                {#each steps as step, i (i)}
                  <li class={step.state}>
                    <span class="mark {step.state}" aria-hidden="true">
                      {#if step.state === "done"}<Icon name="check" size={12} />{:else}<i />{/if}
                    </span>
                    <span>{step.title}</span>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="none">This session has no plan yet.</p>
            {/if}
          </div>
        {:else if !current || current.kind === "new"}
          <div class="launch">
            <form class="launch-bar" on:submit|preventDefault={launchBrowse}>
              <Icon name="globe" />
              <input
                bind:value={launchUrl}
                placeholder="Search or enter an address"
                aria-label="Open a web page"
                spellcheck="false"
                autocomplete="off"
              />
            </form>
            <div class="launch-list">
              {#each LAUNCH.filter((l) => (l.kind === "chat" || l.kind === "plan" || l.kind === "agents" ? !!chat : true)) as l (l.kind)}
                {@const off = (l.kind === "plan" && !steps.length) || (l.kind === "agents" && !subagents.length)}
                <button class="go" disabled={off} use:tooltip={off ? (l.kind === "plan" ? "This session has no plan yet" : "This session started no subagents yet") : ""} on:click={() => dispatch("add", { kind: l.kind, from: fills })}>
                  <Icon name={l.icon} />
                  <span class="go-label">{l.label}</span>
                  <span class="go-hint">{l.hint}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</aside>

<style>
  /* The column must not clip: the resize grip sits just left of it. */
  .pane {
    position: relative;
    flex: none;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: 0 var(--gap) 0 0;
  }
  /* Sliding out: out of the flow, so the thread takes the room at once and
     glides back while the pane leaves past the stage's right edge. */
  .pane.leaving {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 2;
    pointer-events: none;
  }
  .pane.shut {
    margin-right: 0;
  }
  .pane.shut .card {
    border-width: 0;
  }
  .pane.max {
    flex: 1;
    margin-left: var(--gap);
    transition: none;
  }
  .pane.joined {
    margin: 0;
  }
  .pane.joined.max {
    margin-left: 0;
  }
  .pane.joined > :global(.grip) {
    left: calc(var(--gap) / -2);
  }
  .pane.joined .card {
    background: none;
    border: none;
    border-left: 1px solid var(--edge);
    border-radius: 0;
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
  }
  .pane.joined.shut .card,
  .pane.joined.max .card {
    border-left-width: 0;
  }
  .card {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
  }
  .card:focus {
    outline: none;
  }
  /* A narrow window: the pane floats over the stage's right side, the rest
     dimmed behind a scrim that puts it away. */
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 29;
    padding: 0;
    background: var(--scrim);
    cursor: default;
  }
  .pane.drawer {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 30;
    margin: 0;
  }
  .pane.drawer:not(.joined) {
    right: var(--gap);
  }
  /* The same card as everywhere: solid without a wallpaper, glass with one. It floats over the
     session, so its glass is frosted: the thread under it blurs away instead of reading through. */
  .pane.drawer .card,
  .pane.drawer.joined .card {
    background: var(--surface);
    border: 1px solid var(--rim);
    border-width: 1px 0 0 1px;
    border-radius: var(--radius) 0 0 0;
    box-shadow: var(--shadow-float);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
  }
  .pane.drawer:not(.joined) .card {
    border-radius: var(--radius) var(--radius) 0 0;
  }
  .pane.drawer.shut .card {
    box-shadow: none;
  }
  /* The pane's handle: a bar in the ink of the dots across the thread, and as they do it takes a
     stronger ink under the pointer. */
  .edge {
    position: absolute;
    top: 50%;
    left: calc(var(--space) * -4);
    z-index: 3;
    width: calc(var(--space) * 4);
    height: 64px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    transform: translateY(-50%);
    cursor: pointer;
  }
  .edge.sizes {
    cursor: ew-resize;
  }
  .edge i {
    width: 4px;
    height: 36px;
    border-radius: var(--radius-sm);
    background: var(--faint);
    transition: background-color var(--dur) ease;
  }
  .edge.calls i {
    background: var(--accent);
  }
  .edge:is(:hover, :focus-visible) i {
    background: var(--muted);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .body :global(.page),
  .body :global(.reader) {
    flex: 1;
    min-height: 0;
  }

  /* Nothing open: one quiet bar to browse, plus the three things the pane holds. */
  .launch {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 4);
    padding: calc(var(--space) * 6);
  }
  .launch-bar {
    width: 100%;
    max-width: 320px;
    height: var(--h-row);
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    background: var(--top);
    border-radius: var(--radius-ctl);
    color: var(--muted);
  }
  .launch-bar:focus-within {
    background: var(--top);
  }
  .launch-bar input {
    flex: 1;
    min-width: 0;
    background: none;
    outline: none;
    box-shadow: none !important;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-md);
  }
  .launch-list {
    width: 100%;
    max-width: 320px;
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .go {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    height: var(--h-row);
    padding: 0 calc(var(--space) * 3);
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
  }
  .go :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .go-label {
    flex: none;
  }
  .go-hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: right;
    color: var(--muted);
    font-weight: 400;
  }
  .go:hover:not(:disabled) {
    background: var(--hover);
  }
  .go:disabled {
    opacity: var(--disabled);
    cursor: default;
  }

  .plan {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: calc(var(--space) * 4);
    font-size: var(--fs-sm);
  }
  .plan-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .plan-meta {
    display: flex;
    align-items: baseline;
    gap: calc(var(--space) * 2);
  }
  .plan-count {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .plan-bar {
    height: 4px;
    margin-top: calc(var(--space) * 3);
    border-radius: var(--radius-sm);
    background: var(--edge);
    overflow: hidden;
  }
  .plan-bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: var(--radius-sm);
    transition: width var(--dur) var(--ease-out);
  }
  .plan-sub {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    line-height: var(--lh);
  }
  .plan ul {
    margin: calc(var(--space) * 4) 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
  }
  .plan li {
    display: flex;
    align-items: flex-start;
    gap: calc(var(--space) * 3);
    padding: var(--space) calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    line-height: var(--lh);
  }
  .plan li.active {
    background: var(--hover);
    font-weight: 500;
  }
  .plan li.done {
    color: var(--muted);
  }
  .mark {
    width: 16px;
    height: 16px;
    flex: none;
    margin-top: var(--space);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  .mark i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid var(--muted);
  }
  .mark.active i {
    border-color: var(--accent);
    background: var(--accent);
  }
  .files {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .find {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    margin: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    height: var(--h);
    border-radius: var(--radius-ctl);
    background: var(--top);
    color: var(--muted);
  }
  .find:focus-within {
    background: var(--top);
  }
  .find input {
    flex: 1;
    min-width: 0;
    background: none;
    outline: none;
    box-shadow: none !important;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 calc(var(--space) * 2) calc(var(--space) * 2);
  }
  .files .opt :global(svg) {
    color: var(--muted);
  }
  .name {
    flex: none;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .none {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
</style>
