<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import RunBlock from "./RunBlock.svelte";
  import Said from "./Said.svelte";
  import Thinking from "./Thinking.svelte";
  import type { Block } from "./timeline";

  /** A finished turn's work, folded under one line above the reply:
   *  "Worked 14m · 63 steps". Click it to see every step again. */
  export let blocks: Block[] = [];
  export let line = "";
  export let session = "";
  /** The turn just ended in view: it starts open and folds shut, so the
   *  work is seen going away rather than vanishing. */
  export let closing = false;

  let open = closing;
  let drawn = closing;
  $: if (open) drawn = true;

  onMount(() => {
    if (!closing) return;
    // Two frames: the first lays the open work out, the second folds it.
    requestAnimationFrame(() => requestAnimationFrame(() => (open = false)));
  });
</script>

<div class="worked">
  <button class="head" aria-expanded={open} on:click={() => (open = !open)}>
    <span class="chev" class:open><Icon name="chevDown" size={12} /></span>
    <span class="verb">{line || "Worked"}</span>
  </button>
  <div class="fold" class:open inert={!open}>
    <div class="fold-in">
      {#if drawn}
        <div class="parts">
          {#each blocks as b (b.key)}
            {#if b.kind === "text"}
              <div class="said"><Said text={b.text} /></div>
            {:else if b.kind === "run"}
              <div class="part"><RunBlock blocks={b.blocks} {session} /></div>
            {:else if b.kind === "thinking"}
              <Thinking text={b.text} />
            {:else if b.kind === "echo"}
              <div class="echo">{b.text}</div>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .worked {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .head {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    max-width: 100%;
    min-height: var(--h);
    padding: 0;
    background: none;
    border: none;
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-md);
    text-align: left;
    cursor: pointer;
  }
  .head:hover {
    color: var(--text);
  }
  .chev {
    display: inline-flex;
    flex: none;
    width: 16px;
    justify-content: center;
    color: var(--faint);
    transform: rotate(-90deg);
    transition: transform var(--dur) var(--ease-out);
  }
  .chev.open {
    transform: none;
  }
  .verb {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The turn as it was, on a rail under the line. */
  .parts {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    margin-left: calc(var(--space) * 2);
    padding: calc(var(--space) * 2) 0 calc(var(--space) * 2) calc(var(--space) * 4);
    border-left: 1px solid var(--line);
  }
  .part,
  .said {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    min-width: 0;
  }
  .said {
    color: var(--text);
  }
  .echo {
    min-height: var(--h);
    display: flex;
    align-items: center;
    font-family: var(--mono);
    font-size: var(--fs-sm);
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
