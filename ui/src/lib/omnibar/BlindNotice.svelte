<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { slide } from "svelte/transition";
  import { SLIDE, easeOut } from "../motion";
  import Icon from "../Icon.svelte";

  /** Shown when pictures are attached and the model picked can't see them. */
  export let show = false;
  /** The model's name, as the picker shows it. */
  export let name = "";

  const dispatch = createEventDispatcher<{ change: void }>();
</script>

{#if show}
  <div class="held blind" transition:slide={{ duration: SLIDE, easing: easeOut }}>
    <Icon name="image" size={12} />
    <span class="held-text">{name} can't see images</span>
    <button class="held-side" on:click={() => dispatch("change")}>Change model</button>
  </div>
{/if}

<style>
  .held {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: 26px;
    flex: none;
    margin: 0;
    padding: 0 var(--space) 0 calc(var(--space) * 3);
    background: var(--hover);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .held-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .held button {
    width: 18px;
    height: 18px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .held button.held-side {
    width: auto;
    padding: 0 calc(var(--space) * 2);
    font: inherit;
    font-size: var(--fs-sm);
  }
  .held.blind > :global(svg) {
    flex: none;
    color: var(--warn-text);
  }
  .held button:hover {
    color: var(--text);
  }
</style>
