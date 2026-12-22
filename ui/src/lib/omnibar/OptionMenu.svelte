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
  .menu-pop {
    width: 260px;
    padding: var(--space);
    overflow-y: auto;
  }
  .tick {
    display: inline-flex;
    color: var(--text);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    width: 100%;
    height: var(--h-field);
    padding: 0 calc(var(--space) * 2);
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .opt:hover:not(.on) {
    background: var(--hover);
  }
  .opt.on {
    background: var(--selected);
  }
  .opt.on :global(svg) {
    color: var(--accent);
  }
  .opt:disabled {
    opacity: var(--disabled);
    cursor: default;
  }
  .name {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-md);
  }
</style>
