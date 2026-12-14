<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { faviconUrl } from "./browserData";
  import { leafName, type PaneItem } from "./sidePane";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** The browser side bar's tabs: its pages and files, then + for the launcher. */
  export let items: PaneItem[] = [];
  export let active = "";
  export let pages: Tab[] = [];

  const dispatch = createEventDispatcher<{ pick: { id: string }; close: { id: string }; launcher: void }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  function titleOf(item: PaneItem): string {
    if (item.kind === "files") return "Files";
    if (item.kind === "plan") return "Plan";
    if (item.kind === "file") return leafName(item.path ?? "");
    return pageOf(item.id)?.title || "New page";
  }
  function iconOf(item: PaneItem): IconName {
    return item.kind === "files" ? "folder" : item.kind === "file" ? "file" : item.kind === "plan" ? "plan" : "globe";
  }
  let broken = new Set<string>();
</script>

{#each items as item (item.id)}
  {@const t = item.kind === "browser" ? pageOf(item.id) : undefined}
  <div class="tab" class:active={item.id === active} on:auxclick={(e) => e.button === 1 && dispatch("close", { id: item.id })}>
    <button class="pick" role="tab" aria-selected={item.id === active} title={t?.url || item.path || titleOf(item)} on:click={() => dispatch("pick", { id: item.id })}>
      <span class="kind">
        {#if t?.loading}
          <span class="spinner" />
        {:else if t?.url && !broken.has(t.url)}
          <img src={t.favicon || faviconUrl(t.url)} alt="" on:error={() => t?.url && (broken = new Set(broken).add(t.url))} />
        {:else}
          <Icon name={iconOf(item)} size={14} />
        {/if}
      </span>
      <span class="title">{titleOf(item)}</span>
    </button>
    <button class="x" tabindex="-1" aria-label="Close {titleOf(item)}" on:click={() => dispatch("close", { id: item.id })}>
      <Icon name="close" size={12} />
    </button>
  </div>
{/each}
<button class="add" aria-label="New" use:tooltip={"Open browser, files or plan"} on:click={() => dispatch("launcher")}>
  <Icon name="plus" size={14} />
</button>

<style>
  .tab {
    flex: 0 1 auto;
    min-width: 96px;
    max-width: 220px;
    height: var(--h);
    display: inline-flex;
    align-items: center;
    padding-right: var(--space);
    border: 1px solid transparent;
    border-radius: var(--radius);
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 500;
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .tab:hover {
    background: var(--hover);
    color: var(--text);
  }
  /* The open tab is glass like the cards, as in the session tabs. */
  .tab.active {
    background: var(--surface);
    border-color: var(--edge);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    color: var(--text);
  }
  .pick {
    flex: 1;
    min-width: 0;
    align-self: stretch;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 2) 0 calc(var(--space) * 3);
    background: none;
    border: none;
    border-radius: var(--radius);
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .kind {
    flex: none;
    display: inline-flex;
  }
  .kind img {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-sm);
  }
  .spinner {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 1.6px solid color-mix(in srgb, var(--muted) 30%, transparent);
    border-top-color: var(--muted);
    animation: spin 0.8s linear infinite;
  }
  .title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x,
  .add {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-in);
    color: var(--muted);
    cursor: pointer;
  }
  .x {
    width: 18px;
    height: 18px;
    opacity: 0;
  }
  .add {
    width: var(--h);
    height: var(--h);
    border-radius: var(--radius);
    opacity: 0.62;
    transition: opacity var(--dur) ease, background var(--dur) ease, color var(--dur) ease;
  }
  :global(.topbar:hover) .add {
    opacity: 1;
  }
  .tab:hover .x,
  .tab.active .x {
    opacity: 1;
  }
  .x:hover {
    background: var(--selected);
    color: var(--text);
  }
  .add:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
