<svelte:options immutable />

<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Thread from "./Thread.svelte";

  /** A session's thread kept built (App keeps the last few). */
  export let props: ComponentProps<Thread>;

  let inner: Thread;

  export const placeOf: Thread["placeOf"] = (scroller) => inner.placeOf(scroller);
  export const restore: Thread["restore"] = (scroller, place) => inner.restore(scroller, place);
  export const jumpTo: Thread["jumpTo"] = (key) => inner.jumpTo(key);
</script>

<Thread
  bind:this={inner}
  {...props}
  on:voted
  on:answered
  on:proposal
  on:reviseProposal
  on:edited
  on:startDraft
  on:removeDraft
  on:retry
  on:compact
  on:reply
  on:openSession
  on:peekSession
  on:peekSubagent
  on:rewind
  on:pickModel
  on:showTerminal
/>
