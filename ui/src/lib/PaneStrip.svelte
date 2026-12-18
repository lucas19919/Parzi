<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import { INFO_TAB, type PaneState } from "./sidePane";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** The side pane's tabs, shown in the top bar above the pane: Session,
   *  pinned first, then its pages, files and New tabs, + for a New tab,
   *  and maximize. Clicking a tab only switches to it; the pane's edge
   *  handle and Ctrl+J fold the pane away. */
  export let pane: PaneState;
  export let pages: Tab[] = [];
  /** A session's pane has the pinned Session tab; Home's and a file's don't. */
  export let hasInfo = true;
  /** A page tab's pane: Session info only, no tabs of its own. */
  export let infoOnly = false;
  export let infoCount = 0;
  export let maximized = false;

  const dispatch = createEventDispatcher<{
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: items = pane.items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = hasInfo && pane.active === INFO_TAB;
</script>

<div class="strip" role="tablist" aria-label="Side pane">
  {#if hasInfo}
  <button
    class="info-tab"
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
  {#if !infoOnly}
    <PaneTabs
      {items}
      active={pane.active}
      {pages}
      on:pick={(e) => dispatch("pick", e.detail)}
      on:close={(e) => dispatch("close", e.detail)}
      on:launcher={() => dispatch("launcher")}
    />
  {/if}
</div>
{#if !showingInfo && !infoOnly}
  <button
    class="act"
    aria-label={maximized ? "Restore pane" : "Maximize pane"}
    use:tooltip={maximized ? "Restore" : "Maximize"}
    on:click={() => dispatch("maximize")}
  >
    <Icon name={maximized ? "minimize" : "maximize"} />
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
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .act:hover {
    background: var(--hover);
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
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .info-tab:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .info-tab.active {
    background: var(--surface);
    border-color: var(--edge);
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
</style>
