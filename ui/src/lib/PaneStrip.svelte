<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import { INFO_TAB, type PaneState } from "./sidePane";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** The side pane's tabs, shown in the top bar above the pane: Session, pinned first, then its
   *  pages, files and New tabs, and + for a New tab. */
  export let pane: PaneState;
  export let pages: Tab[] = [];
  /** A session's pane has the pinned Session tab; Home's and a file's don't. */
  export let hasInfo = true;
  export let infoCount = 0;
  export let canSwap = false;

  const dispatch = createEventDispatcher<{
    pick: { id: string };
    close: { id: string };
    launcher: void;
    reorder: { id: string; to: number };
    moveToMain: { id: string };
    swap: { id: string };
    closeOthers: { id: string };
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: items = pane.items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = hasInfo && pane.active === INFO_TAB;
</script>

<div class="strip" role="tablist" aria-label="Side pane">
  {#if hasInfo}
  <button
    class="top-tab info"
    class:active={showingInfo}
    role="tab"
    aria-selected={showingInfo}
    aria-label={infoCount > 0 ? `Session, ${infoCount} running` : "Session"}
    use:tooltip={"Session (Ctrl+J)"}
    on:click={() => dispatch("pick", { id: INFO_TAB })}
  >
    <span class="flip"><Icon name="panel" /></span>
    <span>Session</span>
    {#if infoCount > 0 && !showingInfo}<span class="live-dot" aria-hidden="true" />{/if}
  </button>
  {/if}
  <PaneTabs
    {items}
    active={pane.active}
    {pages}
    {canSwap}
    on:pick={(e) => dispatch("pick", e.detail)}
    on:close={(e) => dispatch("close", e.detail)}
    on:launcher={() => dispatch("launcher")}
    on:reorder={(e) => dispatch("reorder", e.detail)}
    on:moveToMain={(e) => dispatch("moveToMain", e.detail)}
    on:swap={(e) => dispatch("swap", e.detail)}
    on:closeOthers={(e) => dispatch("closeOthers", e.detail)}
  />
</div>

<style>
  .strip {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: var(--space);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .info {
    position: relative;
    flex: none;
    justify-content: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    cursor: pointer;
  }
  .flip {
    display: inline-flex;
  }
  .flip :global(svg) {
    transform: scaleX(-1);
  }
  .live-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }
</style>
