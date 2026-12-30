<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { DUR } from "./motion";

  /** Over the composer while there is more of the thread below. A reply never moves the view, so
   *  this is the way down to it, and it says so when the agent waits for an answer there. */
  export let show = false;
  export let waits = false;
</script>

{#if show}
  <div class="fade" transition:fade={{ duration: DUR }}></div>
  <button class="nub to-end" class:waits aria-label={waits ? undefined : "To the end"} on:click transition:fade={{ duration: DUR }}>
    <Icon name="chevDown" size={12} />
    {#if waits}Waiting for you{/if}
  </button>
{/if}

<style>
  /* Its parent sets --foot, the room the composer takes under a thread. */
  /* Text fades out into the composer, which sits just under --foot. On glass there is no one
     colour to fade to. */
  .fade {
    position: absolute;
    inset: auto 0 calc(var(--foot) - 20px);
    height: calc(var(--space) * 8);
    background: linear-gradient(transparent, var(--card));
    pointer-events: none;
  }
  :global(html[data-wallpaper]) .fade {
    display: none;
  }
  .to-end {
    position: absolute;
    left: 50%;
    bottom: calc(var(--foot) - var(--space) * 2);
    z-index: 1;
    transform: translateX(-50%);
    min-width: var(--h);
    height: var(--h);
    padding: 0 calc(var(--space) * 2);
  }
  .waits {
    color: var(--text);
  }
</style>
