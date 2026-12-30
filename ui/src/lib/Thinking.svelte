<script lang="ts">
  import FoldLine from "./FoldLine.svelte";
  import { mdHtml, richReady } from "./md";
  import { headline } from "./timeline";

  /** The agent's thinking: one quiet line, its words inside. */
  export let text = "";
  /** It is thinking right now. */
  export let live = false;

  let open = false;
  let drawn = false;
  $: if (open) drawn = true;
  /** What it is thinking about, in its own first sentence, rather than a bare "Thought". */
  $: line = headline(text) || (live ? "Thinking" : "Thought");
</script>

<div class="thinking">
  <FoldLine {open} {line} {live} on:click={() => (open = !open)} />
  <div class="fold" class:open inert={!open}>
    <div class="fold-in">
      {#if drawn}<div class="words">{@html mdHtml(text, $richReady)}</div>{/if}
    </div>
  </div>
</div>

<style>
  .thinking {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .words {
    max-height: 320px;
    overflow-y: auto;
    margin-left: calc(var(--space) * 2);
    padding: var(--space) 0 var(--space) calc(var(--space) * 4);
    border-left: 1px solid var(--edge);
    color: var(--muted);
    font-size: var(--fs-md);
    line-height: var(--lh-read);
  }
  .words :global(p) {
    margin: 0 0 0.6em;
  }
  .words :global(p:last-child) {
    margin-bottom: 0;
  }
</style>
