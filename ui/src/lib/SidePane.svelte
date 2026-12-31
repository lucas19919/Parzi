<script lang="ts">
  import { createEventDispatcher, onDestroy, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import PageView from "./PageView.svelte";
  import FileReader from "./FileReader.svelte";
  import FilesBrowser from "./FilesBrowser.svelte";
  import PlanView from "./PlanView.svelte";
  import LauncherActions from "./LauncherActions.svelte";
  import SideChat from "./SideChat.svelte";
  import TerminalView from "./TerminalView.svelte";
  import { terminalsById } from "./terminals";
  import { seedOf, type SubagentRow } from "./timeline";
  import { dragWidth } from "./dragWidth";
  import ResizeGrip from "./ResizeGrip.svelte";
  import type { SessionMeta } from "./api";
  import { INFO_TAB, type PaneState } from "./sidePane";
  import type { ArtifactDoc, Tab } from "./tabs";
  import { tooltip } from "./tooltip";
  import { fade } from "svelte/transition";
  import { DUR, EASE_OUT, MOVE } from "./motion";
  import { DRAWER_ROOM, paneDoc } from "./paneStore";
  import { threadList } from "./sessionController";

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
  onDestroy(() => {
    clearTimeout(leaveTimer);
    clearTimeout(clickTimer);
  });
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

  type Launch = "browser" | "files" | "terminal" | "plan" | "chat";
  const dispatch = createEventDispatcher<{
    /** from: the New tab the pick fills, if any. */
    add: { kind: Launch; url?: string; from?: string };
    settings: { section: string };
    openSession: { id: string };
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
    swap: void;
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

  $: steps = plan?.items ?? [];
  $: canMax = !showingInfo && items.length > 0;
  $: swappable =
    open && !!current &&
    (current.kind === "session" || current.kind === "browser" || current.kind === "file" || current.kind === "files" ||
      (current.kind === "terminal" && !!current.terminal) || (current.kind === "chat" && !!current.session));
  let snapZone: "max" | "min" | null = null;
  let clickTimer: ReturnType<typeof setTimeout> | undefined;
  function edgeClick(e: MouseEvent) {
    if (e.detail > 1) return;
    if (!open) {
      dispatch("reveal");
      return;
    }
    if (maximized) {
      dispatch("maximize");
      return;
    }
    if (!canMax) {
      dispatch("dismiss");
      return;
    }
    clearTimeout(clickTimer);
    clickTimer = setTimeout(() => {
      clickTimer = undefined;
      dispatch("dismiss");
    }, 180);
  }
  function edgeDblClick() {
    clearTimeout(clickTimer);
    clickTimer = undefined;
    if (open && !maximized && canMax) dispatch("maximize");
  }
  function edgeSnap(zone: "max" | "min") {
    snapZone = null;
    if (zone === "max" && canMax) dispatch("maximize");
    else if (zone === "min") dispatch("dismiss");
  }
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
  {#if handle}
    <div class="edge-zone">
      {#if open && swappable}
        <button class="swap" aria-label="Swap main and side pane" use:tooltip={"Swap with main tab (Ctrl+Shift+X)"} on:click={() => dispatch("swap")}>
          <Icon name="arrowLeft" size={12} />
        </button>
      {/if}
      <button
        class="edge"
        class:sizes
        class:snapping={snapZone !== null}
        class:calls={(infoCount > 0 || asked) && !open}
        aria-label={maximized ? "Restore side pane" : open ? "Collapse side pane" : asked ? "Open side pane, a terminal is waiting for you" : infoCount > 0 ? `Open side pane, ${infoCount} running` : "Open side pane"}
        aria-expanded={open}
        use:dragWidth={{ width, min: minWidth, max: maxWidth, on: sizes, resize: (to) => dispatch("resize", { width: to }), snap: { canMax, change: (z) => (snapZone = z), commit: edgeSnap } }}
        use:tooltip={maximized ? "Click to restore split" : !open ? "Side pane (Ctrl+B / Ctrl+J)" : canMax ? "Drag to resize or snap, double-click to maximize, click to collapse" : sizes ? "Drag to resize, click to collapse" : "Collapse"}
        on:click={edgeClick}
        on:dblclick={edgeDblClick}
      >
        <i />
      </button>
    </div>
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
          <FilesBrowser root={folder} on:open={(e) => dispatch("openFile", { path: e.detail.path })} />
        {:else if current?.kind === "file" && docs[current.id]}
          {@const item = current}
          {#key `${item.id}:${docs[item.id].version}`}
            <FileReader
              doc={docs[item.id]}
              {folder}
              inPane
              on:update={(e) => {
                const d = docs[item.id];
                if (d) paneDoc(item.id, { ...d, content: e.detail.content, version: d.version + 1 });
              }}
            />
          {/key}
        {:else if current?.kind === "session"}
          {@const item = current}
          {@const sessMeta = $threadList.find((t) => t.id === item.session)}
          {#key item.id}
            <SideChat
              {item}
              parent=""
              parentTitle=""
              model={sessMeta?.model ?? ""}
              effort={sessMeta?.effort ?? ""}
              folder={sessMeta?.cwd || folder}
              on:open={(e) => dispatch("openSession", { id: e.detail.session })}
              on:settings
            />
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
        {:else if current?.kind === "plan"}
          <PlanView {plan} on:openFile={(e) => dispatch("openFile", { path: e.detail.path })} />
        {:else if !current || current.kind === "new"}
          <LauncherActions
            variant="pane"
            hasChat={!!chat}
            planCount={steps.length}
            on:openUrl={(e) => dispatch("add", { kind: "browser", url: e.detail.url, from: fills })}
            on:pick={(e) => dispatch("add", { kind: e.detail.kind, from: fills })}
          />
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
  /* The pane's handle zone: vertical bar + hover-only swap button with zero mouse gap. */
  .edge-zone {
    position: absolute;
    top: 50%;
    left: calc(var(--space) * -4);
    z-index: 4;
    display: flex;
    flex-direction: column;
    align-items: center;
    transform: translateY(-50%);
  }
  .pane.max .edge-zone {
    left: 0;
  }
  .edge {
    width: calc(var(--space) * 4);
    height: 64px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    cursor: pointer;
  }
  .swap {
    position: absolute;
    bottom: 100%;
    width: var(--h-sm);
    height: var(--h-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: var(--surface-raised);
    border-radius: var(--radius-ctl);
    box-shadow: var(--shadow-float);
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur) ease, color var(--dur) ease;
  }
  .edge-zone:hover .swap,
  .edge-zone:focus-within .swap {
    opacity: 1;
    pointer-events: auto;
  }
  .swap:hover,
  .swap:focus-visible {
    color: var(--text);
  }
  .edge.sizes {
    cursor: ew-resize;
  }
  .edge i {
    width: 4px;
    height: 36px;
    border-radius: var(--radius-sm);
    background: var(--faint);
    transition:
      background-color var(--dur) ease,
      height var(--dur) ease;
  }
  .edge.calls i {
    background: var(--accent);
  }
  .edge:is(:hover, :focus-visible) i {
    background: var(--muted);
  }
  .edge.snapping i {
    height: calc(var(--space) * 12);
    background: var(--accent);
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

</style>
