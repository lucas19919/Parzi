<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import InfoCard from "./InfoCard.svelte";
  import { tooltip } from "./tooltip";
  import type { SubagentRow } from "./timeline";

  /** The subagents the agent started in this session, oldest first: what
   *  each was asked to do, a spinner while it runs, a check or a cross once
   *  done. Click one to open it in its own pane tab, as a side chat. */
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
        <span class="mark">
          {#if s.running}
            <svg class="spin" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="4.5" /></svg>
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
  .spin {
    width: 12px;
    height: 12px;
    animation: spin 0.8s linear infinite;
  }
  .spin circle {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-dasharray: 18 10;
    stroke-linecap: round;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation: none;
    }
  }
</style>
