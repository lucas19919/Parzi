<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { scale, slide } from "svelte/transition";
  import { DUR, SLIDE, easeOut } from "../motion";
  import Icon from "../Icon.svelte";
  import { api } from "../api";
  import { shortAttachment as shortName } from "../paths";
  import { tooltip } from "../tooltip";
  import { viewImage } from "../imageViewer";
  import { IMAGE } from "./logic";

  /** The files going with the message: the one open beside the chat
   *  (`context`), then the attachments, pictures with a thumbnail. */
  export let attachments: string[] = [];
  export let context = "";
  export let folder = "";

  const dispatch = createEventDispatcher<{ remove: { path: string }; dropContext: void }>();

  let thumbs: Record<string, string | null> = {};
  let thumbsKey = "";

  $: {
    const files = Array.isArray(attachments) ? attachments : [];
    const key = `${folder}\n${files.join("\n")}`;
    if (key !== thumbsKey) {
      thumbsKey = key;
      void loadThumbs(files, folder);
    }
  }

  async function loadThumbs(list: string[], root: string) {
    const keep: Record<string, string | null> = {};
    for (const a of list) {
      if (!IMAGE.test(a)) continue;
      keep[a] = a in thumbs ? thumbs[a] : await api.readImageDataUrl(a, root).catch(() => null);
    }
    thumbs = keep;
  }
</script>

{#if (attachments?.length ?? 0) || context}
  <div class="attachments" transition:slide={{ duration: SLIDE, easing: easeOut }}>
    {#if context}
      <span class="chip context" transition:scale={{ duration: DUR, start: 0.9 }} use:tooltip={"Open beside the chat: it goes with your message"}>
        <Icon name="file" size={12} />
        <span class="chip-name" title={context}>{shortName(context)}</span>
        <button use:tooltip={"Leave it out"} aria-label="Leave {shortName(context)} out" on:click={() => dispatch("dropContext")}>
          <Icon name="close" size={12} />
        </button>
      </span>
    {/if}
    {#each attachments ?? [] as a (a)}
      <span class="chip" transition:scale={{ duration: DUR, start: 0.9 }}>
        {#if thumbs[a]}
          <button class="thumb" aria-label="View {shortName(a)}" use:tooltip={"View"} on:click={() => viewImage(thumbs[a] ?? "", shortName(a))}>
            <img src={thumbs[a]} alt="" draggable="false" />
          </button>
        {:else}<Icon name="file" size={12} />{/if}
        <span class="chip-name" title={a}>{shortName(a)}</span>
        <button use:tooltip={`Remove ${a}`} on:click={() => dispatch("remove", { path: a })}>
          <Icon name="close" size={12} />
        </button>
      </span>
    {/each}
  </div>
{/if}

<style>
  .attachments {
    display: flex;
    flex-wrap: wrap;
    gap: calc(var(--space) * 2);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h);
    max-width: 220px;
    padding: 0 var(--space) 0 calc(var(--space) * 3);
    background: var(--surface);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .chip img {
    width: 18px;
    height: 18px;
    object-fit: cover;
    border-radius: var(--radius-sm);
  }
  .chip .thumb {
    display: inline-flex;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    cursor: zoom-in;
  }
  .chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .chip button {
    width: 22px;
    height: 22px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: 50%;
    color: var(--muted);
    cursor: pointer;
  }
  .chip button:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
