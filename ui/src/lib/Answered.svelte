<script lang="ts">
  import EventCard from "./EventCard.svelte";
  import { questionParts } from "./questionText";

  /** A question you answered: what you chose, and when. Opens to the question as it was asked. */
  export let question = "";
  export let options: string[] = [];
  export let answer = "";
  export let time = "";

  $: parts = questionParts(question);
  $: chosen = new Set([answer, ...answer.split(", ")]);
</script>

<EventCard icon="question" {time}>
  <svelte:fragment slot="line"><b>{answer || "No answer"}</b> <span class="asked">{parts.head}</span></svelte:fragment>
  <p>{question}</p>
  {#if options.length}
    <ul>
      {#each options as o, i (i)}<li class:chosen={chosen.has(o)}>{o}</li>{/each}
    </ul>
  {/if}
</EventCard>

<style>
  b {
    font-weight: 600;
  }
  .asked {
    margin-left: var(--space);
    color: var(--muted);
  }
  p {
    margin: 0;
    white-space: pre-line;
  }
  ul {
    margin: calc(var(--space) * 2) 0 0;
    padding-left: calc(var(--space) * 4);
    color: var(--muted);
  }
  .chosen {
    color: var(--text);
    font-weight: 600;
  }
</style>
