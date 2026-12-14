<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import { INFO_TAB, type PaneState } from "./sidePane";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** The side pane's tabs, shown in the top bar above the pane: Session,
   *  then its pages and files, + for the launcher, and maximize. */
  export let pane: PaneState;
  export let pages: Tab[] = [];
  export let infoCount = 0;
  export let maximized = false;

  const dispatch = createEventDispatcher<{
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
    dismiss: void;
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: items = pane.items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = pane.active === INFO_TAB;
  $: current = showingInfo ? null : (items.find((i) => i.id === pane.active) ?? null);
</script>

<div class="strip" role="tablist" aria-label="Side pane">
  <button
    class="info-tab"
    class:active={showingInfo}
    class:compact={items.length > 0}
    role="tab"
    aria-selected={showingInfo}
    aria-label={showingInfo ? "Collapse side pane" : infoCount > 0 ? `Session info, ${infoCount} running` : "Session info"}
    use:tooltip={showingInfo ? "Collapse side pane (Ctrl+J)" : "Session info (Ctrl+J)"}
    on:click={() => (showingInfo ? dispatch("dismiss") : dispatch("pick", { id: INFO_TAB }))}
  >
    <span class="flip"><Icon name="panel" size={14} /></span>
    {#if !items.length}<span>Session</span>{/if}
    {#if infoCount > 0 && !showingInfo}<span class="live-dot" aria-hidden="true" />{/if}
  </button>
  {#if items.length}
    <span class="sep" aria-hidden="true" />
    <PaneTabs
      {items}
      active={pane.active}
      {pages}
      on:pick={(e) => dispatch("pick", e.detail)}
      on:close={(e) => dispatch("close", e.detail)}
      on:launcher={() => dispatch("launcher")}
    />
  {:else}
    <button
      class="act"
      class:active={!showingInfo && !current}
      aria-label="New"
      use:tooltip={"Open browser, files or plan (Ctrl+B)"}
      on:click={() => dispatch("launcher")}
    >
      <Icon name="plus" size={14} />
    </button>
  {/if}
</div>
{#if !showingInfo}
  <button
    class="act"
    aria-label={maximized ? "Restore pane" : "Maximize pane"}
    use:tooltip={maximized ? "Restore" : "Maximize"}
    on:click={() => dispatch("maximize")}
  >
    <Icon name={maximized ? "minimize" : "maximize"} size={14} />
  </button>
{/if}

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
  .act {
    width: var(--h);
    height: var(--h);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    color: var(--muted);
    cursor: pointer;
    opacity: 0.62;
    transition: opacity var(--dur) ease, background var(--dur) ease, color var(--dur) ease;
  }
  :global(.topbar:hover) .act,
  .act.active {
    opacity: 1;
  }
  .act:hover {
    background: var(--hover);
    color: var(--text);
  }
  .act.active {
    background: var(--surface);
    border-color: var(--edge);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    color: var(--text);
  }
  .info-tab {
    position: relative;
    flex: none;
    height: var(--h);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .info-tab.compact {
    width: var(--h);
    padding: 0;
  }
  .info-tab:hover {
    background: var(--hover);
    color: var(--text);
  }
  .info-tab.active {
    background: var(--surface);
    border-color: var(--edge);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    color: var(--text);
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
  .sep {
    flex: none;
    width: 1px;
    height: 14px;
    margin: 0 calc(var(--space) * 0.5);
    background: var(--line);
  }
</style>
