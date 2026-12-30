<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { dragWidth } from "./dragWidth";

  /** Drag handle on the left edge of a right-hand column. The parent must be position: relative. */
  export let label: string;
  export let width: number;
  export let min: number;
  export let max: number;

  const dispatch = createEventDispatcher<{ resize: { width: number } }>();
  const resize = (to: number) => dispatch("resize", { width: to });
</script>

<div class="grip" role="separator" aria-orientation="vertical" aria-label={label} title="Drag to resize" use:dragWidth={{ width, min, max, on: true, resize }} />

<style>
  .grip {
    position: absolute;
    left: calc(-1 * var(--gap));
    top: 0;
    bottom: 0;
    width: var(--gap);
    z-index: 2;
    cursor: ew-resize;
  }
  .grip::after {
    content: "";
    position: absolute;
    left: 3px;
    top: 12px;
    bottom: 12px;
    width: 2px;
    border-radius: var(--radius-sm);
    background: transparent;
    transition: background var(--dur) ease;
  }
  .grip:hover::after {
    background: var(--faint);
  }
</style>
