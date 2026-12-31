<script lang="ts">
  import { onMount } from "svelte";
  import { slide } from "svelte/transition";
  import { SLIDE, easeOut } from "../motion";
  import Icon from "../Icon.svelte";
  import type { WaitView } from "../api";
  import { elapsed } from "../format";
  import { tooltip } from "../tooltip";
  import { stopWait } from "../waits";

  /** What the agent waits for, over the message box until it has happened. */
  export let waits: WaitView[] = [];

  let now = Date.now();
  $: if (waits.length) now = Date.now();
  onMount(() => {
    const timer = setInterval(() => {
      if (waits.length && !document.hidden) now = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });
</script>

{#if waits.length}
  <div class="over-bar glass" role="status" aria-label="Waiting" transition:slide={{ duration: SLIDE, easing: easeOut }}>
    {#each waits as w (w.id)}
      <div class="over-row" transition:slide={{ duration: SLIDE, easing: easeOut }}>
        <span class="spinner" aria-hidden="true" />
        <span class="what" title={w.label}>Waiting for <b>{w.label}</b></span>
        {#if w.note}<span class="note">{w.note}</span>{/if}
        <span class="time" aria-hidden="true">{elapsed(Math.max(0, now - w.since))}</span>
        <button class="mini-btn" aria-label="Stop waiting for {w.label}" use:tooltip={"Stop waiting"} on:click={() => void stopWait(w)}><Icon name="close" size={12} /></button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .what {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .what b {
    font-weight: 600;
  }
  .note {
    flex: 0 2 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .time {
    flex: none;
    margin-left: auto;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
</style>
