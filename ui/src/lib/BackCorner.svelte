<script lang="ts">
  // The Back button in the session card's top-right corner: off a cover, or
  // from a session to the one that started it.
  import { createEventDispatcher } from "svelte";
  import { fly } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { tooltip } from "./tooltip";

  export let label: string;
  /** The button's slide: none with reduced motion. */
  export let motion: { duration: number; easing?: (t: number) => number };

  const dispatch = createEventDispatcher<{ back: void }>();
</script>

<div class="stage-corner">
  <button
    class="icon-btn corner-btn"
    aria-label={label}
    use:tooltip={label}
    transition:fly|global={{ x: 28, ...motion }}
    on:click={() => dispatch("back")}
  >
    <Icon name="arrowLeft" />
  </button>
</div>

<style>
  /* The other corner of the page bar: a pill's height, 12px from the top
     and the side like the first tab, so both corners read the same. */
  .stage-corner {
    position: absolute;
    top: calc(var(--space) * 3);
    right: calc(var(--space) * 3);
    z-index: 6;
    display: flex;
    align-items: center;
    gap: var(--space);
  }
  .corner-btn {
    width: var(--h);
    height: var(--h);
    border-radius: 50%;
  }
</style>
