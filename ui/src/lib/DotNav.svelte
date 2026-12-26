<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { tooltip } from "./tooltip";

  /** A quiet column of dots on a reading surface's left edge: one per place
   *  to jump to (a document's headings, your messages in a thread). The one
   *  in view is lit; a tone marks a place that needs you or went wrong. The
   *  parent must be position: relative and container-type: inline-size. */
  export let items: { label: string; sub?: boolean; tone?: "" | "wait" | "bad" }[] = [];
  export let active = -1;
  export let label = "Jump to";

  const dispatch = createEventDispatcher<{ jump: { index: number } }>();
</script>

<nav class="dot-nav" aria-label={label}>
  <div class="dots" class:dense={items.length > 14}>
    {#each items as item, i (i)}
      <button
        class="dot-btn {item.tone ?? ''}"
        class:active={i === active}
        class:sub={item.sub}
        aria-label={item.label}
        aria-current={i === active ? "location" : undefined}
        use:tooltip={item.label}
        on:click={() => dispatch("jump", { index: i })}
      >
        <span class="dot" />
      </button>
    {/each}
  </div>
</nav>

<style>
  .dot-nav {
    position: absolute;
    left: calc(var(--space) * 3);
    top: 50%;
    transform: translateY(-50%);
    z-index: 10;
    display: flex;
    align-items: center;
    padding: calc(var(--space) * 2) var(--space);
  }
  .dots {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--space) * 2);
    max-height: 60vh;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .dots::-webkit-scrollbar {
    display: none;
  }
  .dots.dense {
    gap: var(--space);
  }
  .dot-btn {
    width: 14px;
    height: 14px;
    flex: none;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    cursor: pointer;
  }
  .dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text) 24%, transparent);
    transition:
      background-color var(--dur) ease,
      transform var(--dur-move) var(--ease-out),
      opacity var(--dur) ease;
    will-change: transform;
  }
  .dot-btn.sub .dot {
    width: 4px;
    height: 4px;
  }
  .dot-btn:hover .dot {
    background: color-mix(in srgb, var(--text) 56%, transparent);
    transform: scale(1.25);
  }
  .dot-btn.active .dot {
    background: var(--text);
    transform: scale(1.35);
  }
  /* Needs you, or went wrong: the colour stays whether or not it is in view. */
  .dot-btn.wait .dot,
  .dot-btn.wait:hover .dot {
    background: var(--warn);
  }
  .dot-btn.bad .dot,
  .dot-btn.bad:hover .dot {
    background: var(--bad);
  }
  /* Room beside the reading column, or none at all. Asked of the surface it
     sits on, not the window: a side pane is narrow in a wide window. */
  @container (max-width: 860px) {
    .dot-nav {
      display: none;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot {
      transition: none;
    }
  }
</style>
