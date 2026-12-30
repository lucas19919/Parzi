<script lang="ts">
  // The window's toasts, bottom right; over a page, the latest one sits in
  // the title bar (chrome). A toast about a session opens it (open).
  import { createEventDispatcher } from "svelte";
  import { fade } from "svelte/transition";
  import { DUR } from "./motion";
  import { dismissToast, toasts } from "./toast";

  export let chrome = false;

  const dispatch = createEventDispatcher<{ open: { session: string } }>();
</script>

<div class="toasts" class:chrome aria-live="polite">
  {#each chrome ? $toasts.slice(-1) : $toasts as t (t.id)}
    {#if t.session}
      <button
        class="toast float go"
        transition:fade={{ duration: DUR }}
        on:click={() => {
          dismissToast(t.id);
          dispatch("open", { session: t.session ?? "" });
        }}>{t.text}</button
      >
    {:else}
      <div class="toast float" class:err={t.err} class:acts={!!t.action} transition:fade={{ duration: DUR }}>
        <span class="toast-text">{t.text}</span>
        {#if t.action}
          {@const act = t.action}
          <button
            class="toast-act"
            on:click={() => {
              dismissToast(t.id);
              act.run();
            }}>{act.label}</button
          >
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 1200;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    pointer-events: none;
  }
  .toast {
    max-width: 360px;
    padding: calc(var(--space) * 2) calc(var(--space) * 4);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
  }
  .toast.go {
    cursor: pointer;
    pointer-events: auto;
  }
  .toast.go:hover {
    background: var(--raised);
  }
  .toast.err {
    color: var(--bad);
  }
  .toast.acts {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    pointer-events: auto;
  }
  .toast-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .toast-act {
    flex: none;
    min-height: var(--h-sm);
    padding: var(--space) calc(var(--space) * 3);
    background: var(--hover);
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .toast-act:hover {
    background: var(--top);
  }
  .toasts.chrome {
    top: 5px;
    right: 150px;
    bottom: auto;
  }
  .toasts.chrome .toast {
    display: flex;
    align-items: center;
    max-width: min(440px, 45vw);
    min-height: var(--h);
    padding: var(--space) calc(var(--space) * 2) var(--space) calc(var(--space) * 3);
    white-space: nowrap;
  }
  .toasts.chrome .toast:not(.acts) {
    padding-right: calc(var(--space) * 3);
  }
</style>
