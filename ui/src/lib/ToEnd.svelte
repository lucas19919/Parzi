<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { DUR } from "./motion";

  /** Over the composer while there is more of the thread below. A reply
   *  never moves the view, so this is the way down to it, and it says so
   *  when the agent waits for an answer there. */
  export let show = false;
  export let waits = false;
</script>

{#if show}
  <button class="to-end" class:waits aria-label={waits ? undefined : "To the end"} on:click transition:fade={{ duration: DUR }}>
    <Icon name="chevDown" size={16} />
    {#if waits}Waiting for you{/if}
  </button>
{/if}

<style>
  /* Its parent sets --foot, the room the composer takes under a thread. */
  .to-end {
    position: absolute;
    left: 50%;
    bottom: calc(var(--foot) - var(--space) * 2);
    z-index: 1;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 2);
    min-width: var(--h);
    height: var(--h);
    padding: 0 calc(var(--space) * 2);
    background: var(--raised);
    border: 1px solid var(--edge);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .to-end:hover,
  .waits {
    color: var(--text);
  }
</style>
