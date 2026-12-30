<script lang="ts" context="module">
  import { writable } from "svelte/store";
  import { readStrings, writeJSON } from "./storage";

  const KEY = "parzi.info.folded";
  const folded = writable<Set<string>>(new Set(readStrings(KEY)));
  folded.subscribe((s) => writeJSON(KEY, [...s]));

  /** Opening something in the sidebar always expands its card. */
  export function unfold(id: string) {
    folded.update((s) => {
      if (!s.has(id)) return s;
      const next = new Set(s);
      next.delete(id);
      return next;
    });
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  export let id: string;
  export let title: string;

  $: open = !$folded.has(id);
  function toggle() {
    folded.update((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }
</script>

<section class="card" class:open>
  <div class="bar">
    <button class="head" aria-expanded={open} on:click={toggle}>
      <span class="title" title={title}>{title}</span>
      <span class="chev"><Icon name="chevDown" size={12} /></span>
      <span class="aside"><slot name="aside" /></span>
    </button>
    {#if open && $$slots.actions}<span class="actions"><slot name="actions" /></span>{/if}
  </div>
  {#if open}
    <div class="body"><slot /></div>
  {/if}
</section>

<style>
  .card {
    flex: none;
    padding: var(--space) 0 calc(var(--space) * 3);
    border-bottom: 1px solid var(--edge);
  }
  /* The line is between two sections, so the last one has none. */
  .card:last-child {
    border-bottom: none;
  }
  /* Folded, it is one line of the list. */
  .card:not(.open) {
    padding-bottom: var(--space);
  }
  .bar {
    display: flex;
    align-items: center;
  }
  .actions {
    flex: none;
    display: inline-flex;
    gap: var(--space);
    padding-right: var(--space);
  }
  /* A button in the header nests in the card's corner. */
  .actions :global(.icon-btn) {
    border-radius: var(--radius-ctl);
  }
  .head {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space);
    height: var(--h-row);
    padding: 0 calc(var(--space) * 4);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  /* A long title (an old plan's) ends in an ellipsis instead of pushing
     the count and the chevron out of the card. */
  .title {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aside {
    flex: 1;
    min-width: 0;
    display: flex;
    justify-content: flex-end;
    overflow: hidden;
    white-space: nowrap;
    font-size: var(--fs-sm);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .chev {
    display: inline-flex;
    flex: none;
    color: var(--muted);
    transform: rotate(-90deg);
    transition: transform var(--dur) var(--ease-out), opacity var(--dur) ease;
  }
  .open .chev {
    transform: none;
    opacity: 0;
  }
  .head:is(:hover, :focus-visible) .chev {
    opacity: 1;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    padding: 0 calc(var(--space) * 4);
  }
</style>
