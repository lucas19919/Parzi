<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import type { SessionMeta } from "./api";

  export let plan: SessionMeta["plan"] = null;

  const dispatch = createEventDispatcher<{ openFile: { path: string } }>();

  $: steps = plan?.items ?? [];
  $: done = steps.filter((s) => s.state === "done").length;
  $: pct = steps.length ? Math.round((done / steps.length) * 100) : 0;
</script>

<div class="plan">
  <div class="plan-head">
    <span class="t-section">Plan</span>
    <div class="plan-side">
      {#if steps.length}<span class="plan-count">{done} / {steps.length}</span>{/if}
      {#if plan?.doc?.trim()}
        <button class="btn sm" on:click={() => plan?.doc && dispatch("openFile", { path: plan.doc.trim() })}>Open doc</button>
      {/if}
    </div>
  </div>
  {#if steps.length}
    <div class="bar" aria-hidden="true"><i style="width: {pct}%" /></div>
  {/if}
  {#if plan?.summary}
    <p class="summary">{plan.summary}</p>
  {/if}
  {#if steps.length}
    <ol class="steps">
      {#each steps as step, i (i)}
        <li class={step.state}>
          <span class="mark" aria-hidden="true">
            {#if step.state === "done"}
              <Icon name="check" size={12} />
            {:else if step.state === "active"}
              <span class="halo"><i /></span>
            {:else}
              <i class="ring" />
            {/if}
          </span>
          <div class="text">
            <span class="step-title">{step.title}</span>
            {#if step.state === "active" && step.detail}
              <p class="detail">{step.detail}</p>
            {/if}
          </div>
        </li>
      {/each}
    </ol>
  {:else}
    <p class="empty">This session has no plan yet.</p>
  {/if}
</div>

<style>
  .plan {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: calc(var(--space) * 4);
    font-size: var(--fs-sm);
    line-height: var(--lh);
  }
  .plan-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .plan-side {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
  }
  .plan-count {
    color: var(--muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
  .bar {
    height: 2px;
    margin-top: calc(var(--space) * 3);
    background: var(--edge);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: var(--radius-sm);
    transition: width var(--dur) var(--ease-out);
  }
  .summary {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .steps {
    position: relative;
    margin: calc(var(--space) * 4) 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
  }
  .steps::before {
    content: "";
    position: absolute;
    left: calc(var(--space) * 2 - 0.5px);
    top: calc(var(--space) * 2);
    bottom: calc(var(--space) * 2);
    width: 1px;
    background: var(--edge);
  }
  .steps li {
    display: flex;
    align-items: flex-start;
    gap: calc(var(--space) * 3);
  }
  .mark {
    position: relative;
    z-index: 1;
    width: 16px;
    height: 1lh;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  li.done .mark::before {
    content: "";
    position: absolute;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--surface);
    z-index: -1;
  }
  .halo {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--mark);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .halo i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .ring {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--surface);
    box-shadow: inset 0 0 0 1.5px var(--faint);
  }
  .text {
    min-width: 0;
    flex: 1;
  }
  .step-title {
    display: block;
    font-size: var(--fs-sm);
    line-height: var(--lh);
  }
  li.done .step-title {
    color: var(--muted);
  }
  li.active .step-title {
    color: var(--text);
    font-weight: 500;
  }
  li.pending .step-title {
    color: var(--text);
    font-weight: 400;
  }
  .detail {
    margin: var(--space) 0 0;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .empty {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
</style>
