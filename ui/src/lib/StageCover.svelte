<script lang="ts">
  // Settings or Sessions, over the session tab's card (App.svelte's covers).
  // Each fades in and out on its own, out of the flow, so one can fade into
  // the other. ManagerView's and Settings' events come out as they are.
  import { fade } from "svelte/transition";
  import type { SessionMeta } from "./api";
  import ManagerView from "./ManagerView.svelte";
  import Settings from "./Settings.svelte";

  export let kind: "settings" | "sessions";
  export let threads: SessionMeta[] = [];
  /** The Settings section shown. */
  export let section = "general";
  export let onSetup: () => void = () => {};
  export let onReport: () => void = () => {};
  /** The covers' fade: none with reduced motion. */
  export let motion: { duration: number; easing?: (t: number) => number };
</script>

{#if kind === "settings"}
  <div class="cover" transition:fade|global={motion}>
    <Settings bind:section on:setupRemote {onSetup} {onReport} />
  </div>
{:else if kind === "sessions"}
  <div class="cover" transition:fade|global={motion}>
    <ManagerView {threads} on:openSession on:deleteSession on:pinSession on:newSession />
  </div>
{/if}

<style>
  .cover :global(nav),
  .cover :global(header),
  .cover :global(.bar),
  .cover :global(.toolbar),
  .cover :global(.page-bar) {
    anchor-name: --cover-bar;
  }
  /* Room for the corner actions. A bar on the page's tracks already stays clear of them. */
  .cover :global(nav:not(.tracks)),
  .cover :global(header),
  .cover :global(.bar),
  .cover :global(.toolbar) {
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
