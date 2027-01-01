<script lang="ts">
  // The Back button in the session card's top-right corner: off a cover, or
  // from a session to the one that started it.
  import { createEventDispatcher } from "svelte";
  import { fly } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { tooltip } from "./tooltip";

  export let label: string;
  export let icon: IconName = "arrowLeft";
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
    <Icon name={icon} />
  </button>
</div>

<style>
  /* The other corner of the page bar, as far in as the first tab. */
  .stage-corner {
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 2);
    z-index: 6;
    display: flex;
    align-items: center;
    gap: var(--space);
  }
  .corner-btn {
    width: var(--h);
    height: var(--h);
    border-radius: var(--radius-ctl);
  }
</style>
