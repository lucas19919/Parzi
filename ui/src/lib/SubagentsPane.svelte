<script lang="ts">
  import { createEventDispatcher, onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { elapsed } from "./format";
  import { gist, type SubagentRow } from "./timeline";
  import { tooltip } from "./tooltip";

  /** The Subagents tab of the side pane: every subagent the session
   *  started. The ones at work come first, with what they were asked and
   *  how long they have been at it; then the finished ones, newest first,
   *  with the start of their answer. One opens in its own tab, drawn as a
   *  side chat. */
  export let subagents: SubagentRow[] = [];

  const dispatch = createEventDispatcher<{ openSubagent: { id: string; title: string } }>();

  let now = Date.now();
  $: working = subagents.filter((s) => s.running);
  $: finished = subagents.filter((s) => !s.running).reverse();
  $: groups = [
    { name: "Working now", rows: working },
    { name: "Finished", rows: finished },
  ].filter((g) => g.rows.length);

  function took(s: SubagentRow, at: number): string {
    const ms = s.running ? (s.at ? Math.max(0, at - s.at * 1000) : 0) : s.ms;
    return ms >= 1000 ? elapsed(ms) : "";
  }
  /** What it was asked while it works, then how its answer starts. One in
   *  the background answers the agent alone: what it was asked stays. */
  const says = (s: SubagentRow) => (!s.running && gist(s.answer)) || (s.running || s.ok ? gist(s.prompt) : "Stopped before it answered");

  onMount(() => {
    const timer = setInterval(() => {
      if (working.length && !document.hidden) now = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });
</script>

<div class="agents">
  {#each groups as g (g.name)}
    <section aria-label={g.name}>
      <h3 class="t-group">{g.name}<span class="count">{g.rows.length}</span></h3>
      {#each g.rows as s (s.id)}
        {@const line = says(s)}
        {@const time = took(s, now)}
        <button class="agent" class:working={s.running} class:bad={!s.running && !s.ok} use:tooltip={s.title} on:click={() => dispatch("openSubagent", { id: s.id, title: s.title })}>
          <span class="mark">
            {#if s.running}
              <svg class="spin" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="4.5" /></svg>
            {:else}
              <Icon name={s.ok ? "check" : "close"} size={12} />
            {/if}
          </span>
          <span class="title">{s.title}</span>
          <span class="side">
            {#if s.role}<span class="role">{s.role}{time ? " · " : ""}</span>{/if}{time}
          </span>
          {#if line}<span class="says">{line}</span>{/if}
        </button>
      {/each}
    </section>
  {:else}
    <p class="none">No subagents yet. When the agent starts one, it shows up here.</p>
  {/each}
</div>

<style>
  .agents {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 4);
    padding: calc(var(--space) * 4) calc(var(--space) * 3);
    container: agents / inline-size;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    width: 100%;
    max-width: var(--read);
    margin: 0 auto;
  }
  h3 {
    display: flex;
    gap: calc(var(--space) * 2);
    margin: 0 0 var(--space);
    padding: 0 calc(var(--space) * 3);
  }
  .count {
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .none {
    margin: 0;
    padding: 0 calc(var(--space) * 3);
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  /* The mark, the title and the time on one line; under the title, two
     lines at most of what it says. */
  .agent {
    display: grid;
    grid-template-columns: 12px minmax(0, 1fr) auto;
    align-items: center;
    column-gap: calc(var(--space) * 2);
    row-gap: 2px;
    width: 100%;
    padding: calc(var(--space) * 2) calc(var(--space) * 3);
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    line-height: 1.5;
    text-align: left;
    cursor: pointer;
    transition: background-color var(--dur) ease;
  }
  .agent:hover {
    background: var(--hover);
  }
  /* At work: on a fill of its own, so it stands out from the finished ones. */
  .agent.working {
    padding-block: calc(var(--space) * 3);
    background: var(--fill);
  }
  .agent.working:hover {
    background: var(--fill-hover);
  }
  .mark {
    display: inline-flex;
    color: var(--muted);
  }
  .working .mark {
    color: var(--text);
  }
  .bad .mark {
    color: var(--bad-text);
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .side {
    color: var(--muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
  .role {
    white-space: pre;
  }
  /* A narrow pane keeps the room for the title. */
  @container agents (max-width: 340px) {
    .role {
      display: none;
    }
  }
  .says {
    grid-column: 2 / -1;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
    color: var(--muted);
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
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation: none;
    }
  }
</style>
