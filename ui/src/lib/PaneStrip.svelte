<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import type { PaneState } from "./sidePane";
  import type { Tab } from "./tabs";

  /** The side pane's tabs in the top bar above the pane, followed by + for a New tab. */
  export let pane: PaneState;
  export let pages: Tab[] = [];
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
</script>

<div class="strip" role="tablist" aria-label="Side pane">
  <PaneTabs
    {items}
    active={pane.active}
    {pages}
    {infoCount}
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
</style>
