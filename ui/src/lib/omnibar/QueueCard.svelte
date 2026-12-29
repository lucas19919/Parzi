<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { slide } from "svelte/transition";
  import { SLIDE, easeOut } from "../motion";
  import Icon from "../Icon.svelte";
  import { PRESS_SLOP, pressDrag, type PressDrag } from "../gestures";
  import { tooltip } from "../tooltip";

  /** The composer's held messages (Omnibar's `queue`). */
  export let queue: { id: string; text: string; detail?: string }[] = [];
  export let paused = false;
  /** A message can go to a side session instead: not from a side chat itself. */
  export let canSide = false;

  const dispatch = createEventDispatcher<{
    unhold: { id: string };
    sideHeld: { id: string };
    sendHeldNow: { id: string };
    dropHeld: { id: string };
    moveHeld: { id: string; to: number };
    resumeQueue: void;
  }>();

  // Rows are dragged with the pointer: the page's own dragging does not work
  // in a window that takes files.
  let rows: HTMLElement;
  let dragId = "";
  let dragOver = -1;
  const rowAt = (y: number): number => {
    const boxes = [...rows.children].map((r) => r.getBoundingClientRect());
    const i = boxes.findIndex((b) => y < b.bottom);
    return i < 0 ? boxes.length - 1 : i;
  };
  const drag: PressDrag<{ id: string; from: number; y: number }> = {
    press(e) {
      const row = (e.target as HTMLElement).closest<HTMLElement>("[data-row]");
      const from = row ? Number(row.dataset.row) : -1;
      return from < 0 || e.button !== 0 || (e.target as HTMLElement).closest(".queue-acts") ? null : { id: queue[from]?.id ?? "", from, y: e.clientY };
    },
    starts: (p, e) => Math.abs(e.clientY - p.y) >= PRESS_SLOP,
    start: (p) => (dragId = p.id),
    drag: (_, e) => (dragOver = rowAt(e.clientY)),
    release(p, e, dragged) {
      const to = dragged ? rowAt(e.clientY) : p.from;
      settle();
      if (to !== p.from) dispatch("moveHeld", { id: p.id, to });
    },
    cancel: () => settle(),
  };
  function settle() {
    dragId = "";
    dragOver = -1;
  }
</script>

{#if queue.length}

  <!-- One card for the queue: what waits and that it sends itself. Click a
       message to edit it, drag a row to reorder; the actions show on hover. -->
  <div class="queue" transition:slide={{ duration: SLIDE, easing: easeOut }}>
    <div class="queue-head">
      <span class="queue-title">{paused ? "Paused" : "Queued"} · {queue.length}</span>
      <span class="queue-note">{paused ? "nothing sends until you resume" : "sends when the agent is done"}</span>
      {#if paused}<button class="queue-resume" on:click={() => dispatch("resumeQueue")}>Resume</button>{/if}
    </div>
    <div class="queue-rows" role="list" aria-label="Queued messages" bind:this={rows} use:pressDrag={drag}>
      {#each queue as item, i (item.id)}
        <div
          class="queue-item"
          class:dragged={dragId === item.id}
          class:dragover={dragOver === i && dragId !== item.id}
          role="listitem"
          data-row={i}
          transition:slide={{ duration: SLIDE, easing: easeOut }}
        >
          <span class="queue-num">{i + 1}</span>
          <button
            class="queue-text"
            title={item.text}
            aria-label="Edit: {item.text}"
            on:click={() => dispatch("unhold", { id: item.id })}
            on:keydown={(e) => {
              if (e.altKey && e.key === "ArrowUp" && i > 0) dispatch("moveHeld", { id: item.id, to: i - 1 });
              if (e.altKey && e.key === "ArrowDown" && i < queue.length - 1) dispatch("moveHeld", { id: item.id, to: i + 1 });
            }}
          >
            <span>{item.text}</span>
            {#if item.detail}<span class="queue-detail">{item.detail}</span>{/if}
          </button>
          <span class="queue-acts">
            <button aria-label="Send now: {item.text}" use:tooltip={"Send now: stop the agent and send this"} on:click={() => dispatch("sendHeldNow", { id: item.id })}><Icon name="arrowUp" size={12} /></button>
            {#if canSide}<button aria-label="Side session: {item.text}" use:tooltip={"Run it now in a side session"} on:click={() => dispatch("sideHeld", { id: item.id })}><Icon name="fork" size={12} /></button>{/if}
            <button aria-label="Drop: {item.text}" use:tooltip={"Drop"} on:click={() => dispatch("dropHeld", { id: item.id })}><Icon name="close" size={12} /></button>
          </span>
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .queue {
    display: flex;
    flex-direction: column;
    margin: 0 0 calc(var(--space) * 2);
    padding: var(--space);
    background: var(--fill);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
  }
  .queue-head {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h);
    padding: 0 calc(var(--space) * 2);
    font-size: var(--fs-sm);
  }
  .queue-title {
    font-weight: 600;
  }
  .queue-note {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .queue-resume {
    flex: none;
    height: var(--h-sm);
    padding: 0 calc(var(--space) * 3);
    background: var(--accent);
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--bg);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 600;
    cursor: pointer;
  }
  .queue-rows {
    display: flex;
    flex-direction: column;
    max-height: 200px;
    overflow-y: auto;
  }
  .queue-item {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h);
    padding: 0 var(--space) 0 calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    cursor: grab;
  }
  .queue-item:hover,
  .queue-item:focus-within {
    background: var(--hover);
  }
  .queue-item.dragged {
    opacity: 0.5;
  }
  .queue-item.dragover {
    box-shadow: inset 0 2px 0 var(--accent);
  }
  .queue-num {
    flex: none;
    min-width: 12px;
    font-size: var(--fs-xs);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .queue-text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: calc(var(--space) * 2);
    padding: 0;
    background: none;
    border: none;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }
  .queue-text > span:first-child {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .queue-detail {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .queue-acts {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    opacity: 0;
    transition: opacity var(--dur) ease;
  }
  .queue-item:hover .queue-acts,
  .queue-item:focus-within .queue-acts {
    opacity: 1;
  }
  .queue-acts button {
    width: var(--h-sm);
    height: var(--h-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    color: var(--muted);
    cursor: pointer;
  }
  .queue-acts button:hover {
    background: var(--fill-hover);
    color: var(--text);
  }
</style>
