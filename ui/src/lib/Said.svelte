<script lang="ts">
  import { replyHtml, richReady, splitSegments } from "./md";
  import Widget from "./widgets/Widget.svelte";
  import ArtifactCard from "./widgets/ArtifactCard.svelte";
  import Viz from "./viz/Viz.svelte";
  import { replyPictures } from "./replyPictures";

  /** Words the agent said, with the cards and charts written into them. */
  export let text = "";
  /** Whose words they are, to find the pictures in them. */
  export let session = "";
  export let folder = "";
  export let block = "";
  export let at: number | undefined = undefined;
</script>

{#each splitSegments(text) as seg}
  {#if seg.kind === "md"}
    {@const html = replyHtml(seg.body, $richReady)}
    <div class="msg" use:replyPictures={{ session, folder, block, at: at ?? 0, html }}>{@html html}</div>
  {:else if seg.kind === "widget"}
    <Widget data={seg.body} />
  {:else if seg.kind === "artifact"}
    <ArtifactCard data={seg.body} inline />
  {:else if seg.kind === "viz"}
    <Viz spec={seg.body} />
  {/if}
{/each}
