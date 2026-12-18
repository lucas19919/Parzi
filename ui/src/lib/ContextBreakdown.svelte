<script lang="ts" context="module">
  type Parts = { instructions: number; notes: number; tools: number };
  const cache = new Map<string, Promise<Parts | null>>();
  function partsFor(folder: string) {
    const key = folder;
    let p = cache.get(key);
    if (!p) {
      p = api.contextParts(folder).catch(() => {
        cache.delete(key);
        return null;
      });
      cache.set(key, p);
    }
    return p;
  }
</script>

<script lang="ts">
  import { tokenCount } from "./format";
  import { createEventDispatcher } from "svelte";
  import { api } from "./api";

  export let used = 0;
  export let limit = 0;
  export let folder = "";
  export let compacting = false;
  export let streaming = false;

  const dispatch = createEventDispatcher<{ compact: void }>();
  let expanded = false;

  let parts: Parts | null = null;
  let partsKey: string | null = null;
  $: if (folder !== partsKey) {
    partsKey = folder;
    const key = partsKey;
    parts = null;
    void partsFor(folder).then((p) => {
      if (key === partsKey) parts = p;
    });
  }

  $: pct = limit > 0 ? Math.min(100, Math.round((used / limit) * 100)) : 0;
  $: rawOurs = parts ? parts.instructions + parts.tools + parts.notes : 0;
  $: scale = used > 0 && rawOurs > used ? used / rawOurs : 1;
  $: scaledParts = parts
    ? {
        instructions: Math.round(parts.instructions * scale),
        tools: Math.round(parts.tools * scale),
        notes: Math.round(parts.notes * scale),
      }
    : null;
  $: ours = scaledParts ? scaledParts.instructions + scaledParts.tools + scaledParts.notes : 0;
  $: rows = [
    { id: "conv", label: "Conversation", n: Math.max(0, used - ours) },
    ...(scaledParts
      ? [
          { id: "inst", label: "Parzi instructions", n: scaledParts.instructions },
          { id: "tools", label: "Parzi tools", n: scaledParts.tools },
          { id: "notes", label: "Project notes", n: scaledParts.notes },
        ]
      : []),
  ].filter((r) => r.n > 0);
  $: filled = rows.reduce((s, r) => s + r.n, 0);
  $: free = Math.max(0, limit - Math.max(used, filled));

  function share(n: number) {
    if (limit <= 0) return "0%";
    const p = (n / limit) * 100;
    return p > 0 && p < 1 ? "<1%" : `${Math.round(p)}%`;
  }
</script>

<div class="ctx">
  <button
    class="summary"
    aria-expanded={expanded}
    title={expanded ? "Hide breakdown" : "Show context breakdown"}
    on:click={() => (expanded = !expanded)}
  >
    <div class="top">
      <span class="pct" class:warn={pct >= 70} class:bad={pct >= 90}>{pct}% used</span>
      <span class="of">{tokenCount(used)} / {tokenCount(limit)}</span>
    </div>
    <div class="bar" aria-hidden="true">
      {#each rows as r (r.id)}
        <i class="s-{r.id}" style:flex-grow={r.n} />
      {/each}
      {#if free > 0}<i class="s-free" style:flex-grow={free} />{/if}
    </div>
  </button>
  <div class="fold" class:open={expanded}>
    <div class="fold-in">
      <div class="rows">
        {#each rows as r (r.id)}
          <div class="row">
            <i class="dot s-{r.id}" />
            <span class="label">{r.label}</span>
            <span class="n">{tokenCount(r.n)}</span>
            <span class="p">{share(r.n)}</span>
          </div>
        {/each}
        <div class="row">
          <i class="dot s-free" />
          <span class="label">Free</span>
          <span class="n">{tokenCount(free)}</span>
          <span class="p">{share(free)}</span>
        </div>
      </div>
    </div>
  </div>
  <div class="foot">
    <button class="details-btn" aria-expanded={expanded} on:click={() => (expanded = !expanded)}>
      {expanded ? "Less" : "Details"}
    </button>
    <button class="btn sm" disabled={compacting || streaming} on:click={() => dispatch("compact")}>
      {compacting ? "Compacting…" : "Compact"}
    </button>
  </div>
</div>

<style>
  .ctx {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
  }
  .summary {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    width: calc(100% + var(--space) * 4);
    margin: 0 calc(var(--space) * -2);
    padding: var(--space) calc(var(--space) * 2);
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .summary:hover {
    background: var(--hover);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .pct {
    font-size: var(--fs-md);
    font-weight: 600;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .pct.warn {
    color: var(--warn-text);
  }
  .pct.bad {
    color: var(--bad-text);
  }
  .of,
  .n,
  .p {
    font-variant-numeric: tabular-nums;
    color: var(--muted);
    white-space: nowrap;
  }
  .of {
    font-size: var(--fs-xs);
  }
  /* Steps of the text colour, apart by a hair, on a track that shows on any
     surface: the accent and --line could both sit too close to the card. */
  .bar {
    display: flex;
    align-items: stretch;
    gap: calc(var(--space) / 2);
    height: 6px;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--text) 12%, transparent);
    line-height: 0;
  }
  .bar i {
    display: block;
    flex: 1 1 0;
    height: 6px;
    min-width: 0;
    min-height: 0;
  }
  .s-conv {
    background: color-mix(in srgb, var(--text) 85%, transparent);
  }
  .s-inst {
    background: color-mix(in srgb, var(--text) 58%, transparent);
  }
  .s-tools {
    background: color-mix(in srgb, var(--text) 40%, transparent);
  }
  .s-notes {
    background: color-mix(in srgb, var(--text) 26%, transparent);
  }
  .s-free {
    background: transparent;
  }
  .dot.s-free {
    background: color-mix(in srgb, var(--text) 12%, transparent);
  }
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    margin: 0;
    padding: var(--space) 0;
    background: none;
    border: none;
    overflow: visible;
  }
  .row {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h-sm);
    margin: 0;
    padding: 0;
    border: none;
    background: none;
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
  .dot {
    display: block;
    width: 8px;
    height: 8px;
    flex: none;
    margin-right: var(--space);
    border-radius: 50%;
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .n {
    min-width: 5ch;
    text-align: right;
  }
  .p {
    width: calc(var(--space) * 8);
    text-align: right;
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .details-btn {
    padding: var(--space) calc(var(--space) * 2);
    margin-left: calc(var(--space) * -2);
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .details-btn:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
