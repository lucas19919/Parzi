<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  /** Something that happened between the lines of a chat, in one row with its time: a message
   *  from another session, a question answered. Click it for the rest. */
  export let icon: IconName;
  export let time = "";
  export let open = false;
  /** There is more than the row says. */
  export let more = true;
</script>

<section class="event">
  <div class="head">
    <span class="mark"><Icon name={icon} size={12} /></span>
    <span class="line"><slot name="line" /></span>
    {#if time}<span class="time">{time}</span>{/if}
    {#if more}
      <button class="mini-btn" aria-expanded={open} aria-label={open ? "Show less" : "Show all of it"} on:click={() => (open = !open)}>
        <span class="chev" class:open><Icon name="chevDown" size={12} /></span>
      </button>
    {/if}
  </div>
  {#if more}
    <div class="fold" class:open inert={!open}>
      <div class="fold-in"><div class="rest"><slot /></div></div>
    </div>
  {/if}
</section>

<style>
  .event {
    min-width: 0;
    background: var(--hover);
    border-radius: var(--radius);
    font-size: var(--fs-sm);
  }
  .head {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h-row);
    padding: 0 calc(var(--space) * 2) 0 var(--inset);
  }
  .mark {
    flex: none;
    display: inline-flex;
    color: var(--muted);
  }
  .line {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .time {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .chev {
    display: inline-flex;
    transform: rotate(-90deg);
    transition: transform var(--dur) var(--ease-out);
  }
  .chev.open {
    transform: none;
  }
  .rest {
    padding: 0 var(--inset) calc(var(--space) * 3);
    line-height: var(--lh);
  }
</style>
