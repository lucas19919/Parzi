<script lang="ts">
  import { createEventDispatcher, tick } from "svelte";
  import { tooltip } from "./tooltip";

  /** A quiet column of dots on a reading surface's left edge: one per place to jump to (a
   *  document's headings, your messages in a thread). */
  export let items: { label: string; sub?: boolean; tone?: "" | "wait" | "bad" }[] = [];
  export let active = -1;
  export let label = "Jump to";

  const dispatch = createEventDispatcher<{ jump: { index: number } }>();

  let column: HTMLElement;
  // More dots than fit: the lit one stays in view.
  $: if (column && active >= 0) void tick().then(center);
  function center() {
    const dot = column?.children[active] as HTMLElement | undefined;
    if (dot) column.scrollTo({ top: dot.offsetTop - column.offsetTop - (column.clientHeight - dot.offsetHeight) / 2 });
  }
</script>

<nav class="dot-nav" aria-label={label}>
  <div class="dots" bind:this={column} class:dense={items.length > 14}>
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
  /* As far from its edge as the side pane's notch is from its own, and in its ink. */
  .dot-nav {
    position: absolute;
    left: 0;
    width: calc(var(--space) * 4);
    top: 50%;
    transform: translateY(-50%);
    z-index: 10;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: calc(var(--space) * 2) 0;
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
    cursor: pointer;
  }
  .dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--faint);
    opacity: 0.45;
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
    background: var(--muted);
    opacity: 1;
    transform: scale(1.25);
  }
  .dot-btn.active .dot {
    opacity: 1;
    transform: scale(1.35);
  }
  /* Needs you, or went wrong: the colour stays whether or not it is in view. */
  .dot-btn.wait .dot,
  .dot-btn.wait:hover .dot {
    background: var(--accent);
    opacity: 1;
  }
  .dot-btn.bad .dot,
  .dot-btn.bad:hover .dot {
    background: var(--bad);
    opacity: 1;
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
