<script lang="ts">
  import { ICONS, ICONS_SMALL, type IconName } from "./icons";

  export let name: IconName;
  /** 16 for most, 12 for small marks in dense rows. Each size has its own
   *  drawing, so every straight line falls on a whole pixel at that size. */
  export let size: 12 | 16 = 16;

  // One pixel at either size, the same weight as the window controls.
  $: weight = 24 / size;
  $: shapes = (size === 12 ? ICONS_SMALL : ICONS)[name];
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={weight}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {@html shapes}
</svg>

<style>
  svg {
    flex: none;
  }
</style>
