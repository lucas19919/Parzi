<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import { mdHtml, richReady } from "./md";
  import { quoteSource, type Quote } from "./quotes";
  import { tooltip } from "./tooltip";

  /** A passage quoted into a side chat: in its composer, with a way to
   *  drop it, and over the message it went with. */
  export let quote: Quote;
  export let removable = false;

  const dispatch = createEventDispatcher<{ drop: void }>();
  let open = false;
  let body: HTMLDivElement | null = null;
  let long = false;

  $: html = mdHtml(quote.text, $richReady);
  $: if (body && html && !open) long = body.scrollHeight > body.clientHeight + 1;
</script>

<figure class="quote-card" class:open class:long aria-label={quoteSource(quote)}>
  {#if quote.from === "file"}
    <div class="q-source" use:tooltip={quoteSource(quote)}>
      <Icon name="file" size={12} />
      <span class="truncate">{quoteSource(quote)}</span>
    </div>
  {/if}
  <div class="body msg" bind:this={body}>{@html html}</div>
  {#if quote.note}
    <div class="q-note">{quote.note}</div>
  {/if}
  {#if long}
    <button class="more" on:click={() => (open = !open)}>{open ? "Less" : "More"}</button>
  {/if}
  {#if removable}
    <button class="drop" aria-label="Remove the quote" use:tooltip={"Remove the quote"} on:click={() => dispatch("drop")}>
      <Icon name="close" size={12} />
    </button>
  {/if}
</figure>

<style>
  .quote-card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space);
    min-width: 0;
    margin: 0;
    padding: calc(var(--space) * 3) calc(var(--space) * 8) calc(var(--space) * 3) var(--inset);
    background: var(--hover);
    border-radius: var(--radius);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .q-source {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-width: 0;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .q-note {
    color: var(--text);
    font-size: var(--fs-xs);
    line-height: var(--lh);
    overflow-wrap: anywhere;
  }
  /* Three lines, then a fade; More shows the rest. */
  .body {
    max-height: calc(var(--fs-sm) * 1.5 * 3);
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-sm);
    line-height: var(--lh);
  }
  .long:not(.open) .body {
    -webkit-mask-image: linear-gradient(to bottom, black 60%, transparent);
    mask-image: linear-gradient(to bottom, black 60%, transparent);
  }
  .open .body {
    max-height: none;
  }
  .body :global(> *) {
    margin: 0;
  }
  .body :global(> * + *) {
    margin-top: var(--space);
  }
  .more {
    align-self: flex-start;
    padding: 0;
    background: none;
    color: var(--muted);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .more:hover {
    color: var(--text);
  }
  .drop {
    position: absolute;
    /* Centred on the first line of the passage. */
    top: calc(var(--space) * 2 + var(--fs-sm) * 0.75);
    transform: translateY(-50%);
    right: var(--space);
    display: inline-flex;
    padding: var(--space);
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .drop:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
