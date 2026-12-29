<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { fly } from "svelte/transition";
  import { DUR, easeOut } from "../motion";
  import Icon from "../Icon.svelte";
  import { popover } from "../popover";

  /** A composer menu of plain choices with a tick on the one in use
   *  (effort, permission). */
  export let style = "";
  export let anchor: HTMLElement | null = null;
  export let close: () => void;
  export let options: { id: string; label: string; title?: string; disabled?: boolean }[] = [];
  export let value = "";

  const dispatch = createEventDispatcher<{ pick: { id: string } }>();
</script>

<div class="menu-pop" data-ui-list {style} use:popover={{ anchor, close }} transition:fly={{ y: style.includes("bottom:") ? 6 : -6, duration: DUR, easing: easeOut }}>
  {#each options as o (o.id)}
    <button
      class="opt"
      class:on={value === o.id}
      disabled={o.disabled}
      title={o.title}
      on:click={() => dispatch("pick", { id: o.id })}
    >
      <span class="name">{o.label}</span>
      {#if value === o.id}<span class="tick"><Icon name="check" /></span>{/if}
    </button>
  {/each}
</div>

<style>
  .tick {
    display: inline-flex;
    color: var(--text);
  }
</style>
