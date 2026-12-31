<script lang="ts">
  import { createEventDispatcher, onDestroy } from "svelte";
  import Icon from "./Icon.svelte";
  import FileTree from "./FileTree.svelte";
  import { api } from "./api";
  import { leafName, underFolder } from "./sidePane";

  /** Folder browser and search, shared by the pane's Files tab and a Main Files tab. */
  export let root = "";

  const dispatch = createEventDispatcher<{ open: { path: string } }>();

  let query = "";
  let found: string[] = [];
  let listing = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  $: if (query.trim()) search(root, query);
  function search(r: string, q: string) {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      listing = true;
      const got = await api.listFiles(r, q).catch(() => []);
      if (r === root) found = got;
      listing = false;
    }, 120);
  }
  onDestroy(() => clearTimeout(timer));
</script>

<div class="files">
  <label class="find">
    <Icon name="search" />
    <!-- svelte-ignore a11y-autofocus -->
    <input bind:value={query} placeholder={root ? "Search files" : "No folder for this session"} disabled={!root} autofocus spellcheck="false" />
  </label>
  <div class="list">
    {#if !query.trim()}
      {#if root}
        <FileTree {root} on:open={(e) => dispatch("open", { path: underFolder(root, e.detail.rel) })} />
      {/if}
    {:else}
      {#each found as rel (rel)}
        <button class="opt sm" title={rel} on:click={() => dispatch("open", { path: underFolder(root, rel) })}>
          <Icon name="file" />
          <span class="name">{leafName(rel)}</span>
          <span class="dir">{rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : ""}</span>
        </button>
      {:else}
        {#if root && !listing}<p class="none">No files match</p>{/if}
      {/each}
    {/if}
  </div>
</div>

<style>
  .files {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .find {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    margin: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    height: var(--h);
    border-radius: var(--radius-ctl);
    background: var(--top);
    color: var(--muted);
  }
  .find:focus-within {
    background: var(--top);
  }
  .find input {
    flex: 1;
    min-width: 0;
    background: none;
    outline: none;
    box-shadow: none !important;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 calc(var(--space) * 2) calc(var(--space) * 2);
  }
  .files .opt :global(svg) {
    color: var(--muted);
  }
  .name {
    flex: none;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .none {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
</style>
