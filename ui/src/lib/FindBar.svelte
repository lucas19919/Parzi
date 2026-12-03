<script lang="ts">
  import { createEventDispatcher, onDestroy, tick } from "svelte";
  import { fade } from "svelte/transition";
  import { DUR } from "./motion";
  import Icon from "./Icon.svelte";
  import { applyHighlights, clearHighlights, collectRanges, scrollRangeIntoView } from "./findInPage";

  export let open = false;
  export let target: HTMLElement | null = null;
  export let rev: unknown = 0;

  const dispatch = createEventDispatcher<{ close: void }>();

  let query = "";
  let inputEl: HTMLInputElement | null = null;
  let ranges: Range[] = [];
  let index = 0;

  export async function focus() {
    await tick();
    const el = inputEl;
    if (!el) return;
    el.focus();
    el.select();
  }

  function refresh(jump = true) {
    if (!open || !target || !query) {
      ranges = [];
      index = 0;
      clearHighlights();
      return;
    }
    ranges = collectRanges(target, query);
    if (!ranges.length) {
      index = 0;
      clearHighlights();
      return;
    }
    if (index >= ranges.length) index = 0;
    applyHighlights(ranges, index);
    if (jump) scrollRangeIntoView(ranges[index], target);
  }

  export function step(dir: 1 | -1) {
    if (!ranges.length) return;
    index = (index + dir + ranges.length) % ranges.length;
    applyHighlights(ranges, index);
    scrollRangeIntoView(ranges[index], target);
  }

  function close() {
    clearHighlights();
    dispatch("close");
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Enter") {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1);
    }
  }

  $: if (!open) {
    ranges = [];
    index = 0;
    clearHighlights();
  } else {
    void rev;
    void tick().then(() => refresh(true));
  }

  $: if (open && target !== undefined && query !== undefined) {
    index = 0;
    refresh(true);
  }

  onDestroy(() => {
    clearHighlights();
  });
</script>

{#if open}
  <div class="find-bar" role="search" aria-label="Find in page" transition:fade={{ duration: DUR }}>
    <span class="ico"><Icon name="search" size={12} /></span>
    <input
      bind:this={inputEl}
      bind:value={query}
      type="text"
      placeholder="Find in page"
      aria-label="Find in page"
      spellcheck="false"
      on:keydown={onKeydown}
    />
    {#if query}
      <span class="count" class:miss={!ranges.length}>
        {ranges.length ? `${index + 1}/${ranges.length}` : "0/0"}
      </span>
    {/if}
    <button class="btn up" aria-label="Previous match" disabled={!ranges.length} on:click={() => step(-1)}>
      <Icon name="chevDown" size={12} />
    </button>
    <button class="btn" aria-label="Next match" disabled={!ranges.length} on:click={() => step(1)}>
      <Icon name="chevDown" size={12} />
    </button>
    <button class="btn" aria-label="Close find" on:click={close}>
      <Icon name="close" size={12} />
    </button>
  </div>
{/if}

<style>
  .find-bar {
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 4);
    z-index: 40;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    padding: var(--space) var(--space) var(--space) calc(var(--space) * 2.5);
    background: var(--surface-raised);
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
  }
  .ico {
    display: inline-flex;
    color: var(--muted);
    flex: none;
  }
  input {
    width: 180px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
  }
  input::placeholder {
    color: var(--faint);
  }
  .count {
    font-size: var(--fs-xs);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    padding: 0 var(--space);
    white-space: nowrap;
  }
  .count.miss {
    color: var(--bad-text);
  }
  .btn {
    width: var(--h-sm);
    height: var(--h-sm);
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-radius: var(--radius-in);
    color: var(--muted);
    cursor: pointer;
  }
  .btn:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  .btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .btn.up :global(svg) {
    transform: rotate(180deg);
  }
</style>
