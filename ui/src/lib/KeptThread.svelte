<svelte:options immutable />

<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Thread from "./Thread.svelte";

  /** A session's thread kept built (App keeps the last few). Its props come
   *  as one object, compared by identity: a hidden thread's object stays
   *  the same while the shown one streams, so the hidden one does no work. */
  export let props: ComponentProps<Thread>;
  export let marks: ComponentProps<Thread>["marks"] = [];

  let inner: Thread;

  export const placeOf: Thread["placeOf"] = (scroller) => inner.placeOf(scroller);
  export const restore: Thread["restore"] = (scroller, place) => inner.restore(scroller, place);
  export const jumpTo: Thread["jumpTo"] = (key) => inner.jumpTo(key);
</script>

<Thread
  bind:this={inner}
  bind:marks
  {...props}
  on:voted
  on:answered
  on:proposal
  on:reviseProposal
  on:edited
  on:forked
  on:startDraft
  on:removeDraft
  on:retry
  on:compact
  on:reply
  on:openSession
  on:rewind
  on:pickModel
  on:showTerminal
/>
