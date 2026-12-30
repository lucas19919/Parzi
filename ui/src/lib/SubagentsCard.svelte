<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import InfoCard from "./InfoCard.svelte";
  import { tooltip } from "./tooltip";
  import type { SubagentRow } from "./timeline";

  /** The subagents the agent started in this session, oldest first: what each was asked to do, a
   *  spinner while it runs, a check or a cross once done. */
  export let subagents: SubagentRow[] = [];

  const dispatch = createEventDispatcher<{ openSubagent: { id: string; title: string } }>();
  $: busy = subagents.filter((s) => s.running).length;
</script>

{#if subagents.length}
  <InfoCard id="subagents" title="Subagents">
    <svelte:fragment slot="aside">{busy ? `${busy} running` : subagents.length}</svelte:fragment>
    {#each subagents as s (s.id)}
      <button
        class="info-line row"
        class:quiet={!s.running}
        use:tooltip={s.ok || s.running ? s.title : `${s.title} (didn't finish)`}
        on:click={() => dispatch("openSubagent", { id: s.id, title: s.title })}
      >
        <span class="mark" class:bad={!s.running && !s.ok}>
          {#if s.running}
            <span class="spinner" aria-hidden="true" />
          {:else}
            <Icon name={s.ok ? "check" : "close"} size={12} />
          {/if}
        </span>
        <span class="info-v">{s.title}</span>
      </button>
    {/each}
  </InfoCard>
{/if}

<style>
  .mark {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 12px;
    height: 12px;
  }
  .mark.bad :global(svg) {
    color: var(--bad);
  }
</style>
