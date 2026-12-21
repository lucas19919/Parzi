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

<figure class="quote-card" class:open class:long>
  <figcaption>
    <Icon name="chat" size={12} />
    <span>{quoteSource(quote)}</span>
  </figcaption>
  <div class="body msg" bind:this={body}>{@html html}</div>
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
    padding: calc(var(--space) * 2) calc(var(--space) * 8) calc(var(--space) * 2) calc(var(--space) * 3);
    background: var(--hover);
    border-radius: var(--radius-sm);
    box-shadow: inset 2px 0 0 var(--accent);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  figcaption {
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    font-size: var(--fs-xs);
  }
  /* Three lines, then a fade; More shows the rest. */
  .body {
    max-height: calc(var(--fs-sm) * 1.5 * 3);
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-sm);
    line-height: 1.5;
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
    border: none;
    color: var(--muted);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .more:hover {
    color: var(--text);
  }
  .drop {
    position: absolute;
    top: var(--space);
    right: var(--space);
    display: inline-flex;
    padding: var(--space);
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .drop:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
