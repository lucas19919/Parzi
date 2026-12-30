<script lang="ts">
  // Settings or Sessions, over the session tab's card (App.svelte's covers). Each fades in and
  // out on its own, out of the flow, so one can fade into the other.
  import { fade } from "svelte/transition";
  import type { SessionMeta } from "./api";
  import ManagerView from "./ManagerView.svelte";
  import Settings from "./Settings.svelte";
  import type { CoverKind } from "./appRules";

  export let kind: CoverKind;
  export let threads: SessionMeta[] = [];
  /** The Settings section shown. */
  export let section = "general";
  export let onReport: () => void = () => {};
  /** How a cover fades in: not at all with reduced motion. It leaves at once. */
  export let motion: { duration: number; easing?: (t: number) => number };
</script>

{#if kind === "settings"}
  <div class="cover" in:fade|global={motion}>
    <Settings bind:section on:close {onReport} />
  </div>
{:else}
  <div class="cover" in:fade|global={motion}>
    <ManagerView {threads} on:openSession on:deleteSession on:pinSession on:newSession />
  </div>
{/if}

<style>
  /* The bar leaves room for the corner actions. */
  .cover :global(.page-bar) {
    --corner-room: calc(var(--space) * 18);
    padding-right: var(--corner-room);
  }
  /* Out of flow: while one cover fades into another, neither takes space from the other. */
  .cover {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .cover :global(.page) {
    flex: 1;
    min-height: 0;
  }
</style>
