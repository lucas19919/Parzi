<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import { pressDrag } from "./gestures";
  import { dragPaneTab, paneDrag } from "./paneDrag";
  import { INFO_TAB, type PaneColumn, type PaneItem } from "./sidePane";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** One column of the side pane's tabs, shown in the top bar above it:
   *  Session, pinned first when it is in this column, then its pages, files
   *  and New tabs, + for a New tab, and the column's own actions. Clicking a
   *  tab only switches to it; a tab dragged onto the other column's strip
   *  (or out onto the stage, for a split) moves there. */
  export let items: PaneItem[] = [];
  export let active = "";
  export let pages: Tab[] = [];
  /** Session info is in this column. */
  export let hasInfo = true;
  /** A page tab's pane: Session info only, no tabs of its own. */
  export let infoOnly = false;
  export let infoCount = 0;
  export let maximized = false;
  export let column: PaneColumn = "main";
  /** The tab in front can move to a split beside this column. */
  export let canSplit = false;

  const dispatch = createEventDispatcher<{
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
    move: { id: string; to: PaneColumn };
    split: void;
    merge: void;
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: shown = items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = hasInfo && active === INFO_TAB;
  // Where a dragged tab would land: this strip, from the other column.
  $: target = !!$paneDrag && $paneDrag.from !== column && $paneDrag.over === column;
  const drop = (id: string, to: PaneColumn) => dispatch("move", { id, to });
</script>

<div class="strip" class:target role="tablist" aria-label={column === "split" ? "Side pane, split" : "Side pane"} data-pane-column={infoOnly ? undefined : column}>
  {#if hasInfo}
    <button
      class="info-tab"
      class:active={showingInfo}
      role="tab"
      aria-selected={showingInfo}
      aria-label={infoCount > 0 ? `Session, ${infoCount} running` : "Session"}
      use:tooltip={"Session (Ctrl+J)"}
      use:pressDrag={dragPaneTab(INFO_TAB, column, drop)}
      on:click={() => dispatch("pick", { id: INFO_TAB })}
    >
      <span class="flip"><Icon name="panel" /></span>
      <span>Session</span>
      {#if infoCount > 0 && !showingInfo}<span class="live-dot" aria-hidden="true" />{/if}
    </button>
  {/if}
  {#if !infoOnly}
    <PaneTabs
      items={shown}
      {active}
      {pages}
      {column}
      on:pick={(e) => dispatch("pick", e.detail)}
      on:close={(e) => dispatch("close", e.detail)}
      on:launcher={() => dispatch("launcher")}
      on:move={(e) => dispatch("move", e.detail)}
    />
  {/if}
</div>
{#if !infoOnly}
  {#if column === "split"}
    <button class="act" aria-label="Back into one column" use:tooltip={"Back into one column"} on:click={() => dispatch("merge")}>
      <Icon name="split" />
    </button>
  {:else}
    {#if canSplit}
      <button class="act" aria-label="Split to the side" use:tooltip={"Split to the side"} on:click={() => dispatch("split")}>
        <Icon name="split" />
      </button>
    {/if}
    {#if !showingInfo}
      <button
        class="act"
        aria-label={maximized ? "Restore pane" : "Maximize pane"}
        use:tooltip={maximized ? "Restore" : "Maximize"}
        on:click={() => dispatch("maximize")}
      >
        <Icon name={maximized ? "minimize" : "maximize"} />
      </button>
    {/if}
  {/if}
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
    border-radius: var(--radius-ctl);
    transition: background var(--dur) ease;
  }
  /* A tab dragged from the other column would land here. */
  .strip.target {
    background: var(--hover);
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
