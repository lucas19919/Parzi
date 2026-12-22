<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { fade } from "svelte/transition";
  import { DUR } from "../motion";

  /** The list over the composer while "/" or "@" is typed: commands, or
   *  files to mention. */
  export let slashItems: { name: string; hint: string }[] = [];
  export let slashIndex = 0;
  export let atItems: string[] = [];
  export let atIndex = 0;

  const dispatch = createEventDispatcher<{ run: { name: string }; mention: { item: string } }>();
</script>

{#if slashItems.length || atItems.length}
  <div class="suggest" data-ui-list transition:fade={{ duration: DUR }}>
    {#each slashItems as cmd, i (cmd.name)}
      <button class:on={i === slashIndex} on:click={() => dispatch("run", { name: cmd.name })} on:mousemove={() => (slashIndex = i)}>
        <span class="mono">/{cmd.name}</span><span class="hint">{cmd.hint}</span>
      </button>
    {/each}
    {#each atItems as item, i (item)}
      <button class="mono" class:on={i === atIndex} on:click={() => dispatch("mention", { item })}>{item}</button>
    {/each}
  </div>
{/if}

<style>
  .suggest {
    position: absolute;
    left: 0;
    right: 0;
    bottom: calc(100% + 6px);
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: var(--space);
    max-height: 240px;
    padding: var(--space);
    overflow-y: auto;
    background: var(--surface-raised);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
  }
  .suggest button {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: calc(var(--space) * 2) calc(var(--space) * 2);
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-md);
    text-align: left;
    cursor: pointer;
  }
  .suggest button.on,
  .suggest button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .mono {
    font-family: var(--mono);
    font-size: var(--fs-sm);
  }
  .hint {
    margin-left: auto;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
</style>
