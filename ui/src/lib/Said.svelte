<script lang="ts">
  import { mdHtml, richReady, splitSegments } from "./md";
  import Widget from "./widgets/Widget.svelte";
  import ArtifactCard from "./widgets/ArtifactCard.svelte";
  import Viz from "./viz/Viz.svelte";

  /** Words the agent said, with the cards and charts written into them. */
  export let text = "";
</script>

{#each splitSegments(text) as seg}
  {#if seg.kind === "md"}
    <div class="msg">{@html mdHtml(seg.body, $richReady)}</div>
  {:else if seg.kind === "widget"}
    <Widget data={seg.body} />
  {:else if seg.kind === "artifact"}
    <ArtifactCard data={seg.body} inline />
  {:else if seg.kind === "viz"}
    <Viz spec={seg.body} />
  {/if}
{/each}
