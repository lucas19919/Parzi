<script lang="ts">
  import Icon from "./Icon.svelte";

  /** The quiet line that opens what an agent did or thought. */
  export let open = false;
  export let line = "";
  /** Light runs through it: this is happening now. */
  export let live = false;
</script>

<button class="line" aria-expanded={open} on:click>
  <span class="chev" class:open><Icon name="chevDown" size={12} /></span>
  <span class="truncate" class:shine={live}>{line}</span>
  <slot />
</button>

<style>
  .line {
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
  .line:hover {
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
</style>
