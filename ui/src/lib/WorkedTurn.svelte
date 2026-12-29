<script lang="ts">
  import FoldLine from "./FoldLine.svelte";
  import RunBlock from "./RunBlock.svelte";
  import Said from "./Said.svelte";
  import Thinking from "./Thinking.svelte";
  import type { Block } from "./timeline";

  /** A finished turn's work, folded under one line above the reply:
   *  "Worked 14m · 63 steps". Click it to see every step again. */
  export let blocks: Block[] = [];
  export let line = "";
  export let session = "";
  export let folder = "";

  let open = false;
  let drawn = false;
  $: if (open) drawn = true;
</script>

<div class="worked">
  <FoldLine {open} line={line || "Worked"} on:click={() => (open = !open)} />
  <div class="fold" class:open inert={!open}>
    <div class="fold-in">
      {#if drawn}
        <div class="parts">
          {#each blocks as b (b.key)}
            {#if b.kind === "text"}
              <div class="said"><Said text={b.text} {session} {folder} block={b.key} at={b.at} /></div>
            {:else if b.kind === "run"}
              <div class="part"><RunBlock blocks={b.blocks} {session} pictures /></div>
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
  /* The turn as it was, on a rail under the line. */
  .parts {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    margin-left: calc(var(--space) * 2);
    padding: calc(var(--space) * 2) 0 calc(var(--space) * 2) calc(var(--space) * 4);
    border-left: 1px solid var(--edge);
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
