<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import { duration } from "./format";
  import type { SubagentRow } from "./timeline";

  /** The Subagents tab of the side pane: every subagent the session
   *  started. One opens in its own tab, drawn as a side chat. */
  export let subagents: SubagentRow[] = [];

  const dispatch = createEventDispatcher<{ openSubagent: { id: string; title: string } }>();
</script>

<div class="agents">
  {#each subagents as s (s.id)}
    <button class="info-line row" class:quiet={!s.running} on:click={() => dispatch("openSubagent", { id: s.id, title: s.title })}>
      <span class="mark">
        {#if s.running}
          <svg class="spin" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="4.5" /></svg>
        {:else}
          <Icon name={s.ok ? "check" : "close"} size={12} />
        {/if}
      </span>
      <span class="info-v">{s.title}</span>
      <span class="info-time">{s.running || !s.ms ? "" : duration(s.ms)}</span>
    </button>
  {:else}
    <p class="none">This session started no subagents yet.</p>
  {/each}
</div>

<style>
  .agents {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    padding: calc(var(--space) * 2);
  }
  .none {
    margin: calc(var(--space) * 2);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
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
