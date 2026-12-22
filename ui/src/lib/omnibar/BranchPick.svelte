<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { fly } from "svelte/transition";
  import { DUR, easeOut } from "../motion";
  import Icon from "../Icon.svelte";
  import { popover } from "../popover";

  /** Where a new session works: in the folder as it is, or in a new
   *  worktree from one of its branches ("" for the folder). */
  export let style = "";
  export let anchor: HTMLElement | null = null;
  export let close: () => void;
  export let branch = "";
  export let worktree = "";
  export let branches: string[] = [];

  const dispatch = createEventDispatcher<{ pick: { base: string } }>();
</script>

<div class="menu-pop" data-ui-list {style} use:popover={{ anchor, close }} transition:fly={{ y: style.includes("bottom:") ? 6 : -6, duration: DUR, easing: easeOut }}>
  <button class="opt" class:on={!worktree} on:click={() => dispatch("pick", { base: "" })}>
    <Icon name="folder" />
    <span class="name">This folder</span>
    <span class="count">{branch}</span>
  </button>
  <div class="sep" />
  <p class="pop-head">New worktree from</p>
  {#each branches as b (b)}
    <button class="opt" class:on={worktree === b} on:click={() => dispatch("pick", { base: b })}>
      <Icon name="branch" />
      <span class="name truncate">{b}</span>
    </button>
  {:else}
    <p class="pop-empty">No branches found.</p>
  {/each}
</div>

<style>
  .menu-pop {
    width: 260px;
    padding: var(--space);
    overflow-y: auto;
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
  .name {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-md);
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
</style>
