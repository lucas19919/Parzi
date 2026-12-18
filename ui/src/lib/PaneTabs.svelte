<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { faviconUrl } from "./browserData";
  import { leafName, type PaneColumn, type PaneItem } from "./sidePane";
  import { pressDrag } from "./gestures";
  import { dragPaneTab } from "./paneDrag";
  import type { Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  /** The side pane's tabs: its pages, files and New tabs, then + for a New tab. */
  export let items: PaneItem[] = [];
  export let active = "";
  export let pages: Tab[] = [];
  /** The column these tabs belong to; a tab dragged to the other one moves there. */
  export let column: PaneColumn = "main";

  const dispatch = createEventDispatcher<{ pick: { id: string }; close: { id: string }; launcher: void; move: { id: string; to: PaneColumn } }>();
  const drop = (id: string, to: PaneColumn) => dispatch("move", { id, to });

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  function titleOf(item: PaneItem): string {
    if (item.kind === "files") return "Files";
    if (item.kind === "plan") return "Plan";
    if (item.kind === "new") return "New tab";
    if (item.kind === "file") return leafName(item.path ?? "");
    return pageOf(item.id)?.title || "New page";
  }
  function iconOf(item: PaneItem): IconName {
    return item.kind === "files" ? "folder" : item.kind === "file" ? "file" : item.kind === "plan" ? "plan" : item.kind === "new" ? "plus" : "globe";
  }
  let broken = new Set<string>();
</script>

{#each items as item (item.id)}
  {@const t = item.kind === "browser" ? pageOf(item.id) : undefined}
  <div
    class="tab"
    class:active={item.id === active}
    use:pressDrag={dragPaneTab(item.id, column, drop)}
    on:auxclick={(e) => e.button === 1 && dispatch("close", { id: item.id })}
  >
    <button class="pick" role="tab" aria-selected={item.id === active} title={t?.url || item.path || titleOf(item)} on:click={() => dispatch("pick", { id: item.id })}>
      <span class="kind">
        {#if t?.loading}
          <span class="spinner" />
        {:else if t?.url && !broken.has(t.url)}
          <img src={t.favicon || faviconUrl(t.url)} alt="" on:error={() => t?.url && (broken = new Set(broken).add(t.url))} />
        {:else}
          <Icon name={iconOf(item)} />
        {/if}
      </span>
      <span class="title">{titleOf(item)}</span>
    </button>
    <button class="x" tabindex="-1" aria-label="Close {titleOf(item)}" on:click={() => dispatch("close", { id: item.id })}>
      <Icon name="close" size={12} />
    </button>
  </div>
{/each}
<button class="add" aria-label="New" use:tooltip={column === "main" ? "New tab (Ctrl+B)" : "New tab"} on:click={() => dispatch("launcher")}>
  <Icon name="plus" />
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
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 500;
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .tab:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  /* The open tab is glass like the cards, as in the session tabs. */
  .tab.active {
    background: var(--surface);
    border-color: var(--edge);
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
    border-radius: var(--radius-ctl);
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .kind {
    flex: none;
    display: inline-flex;
    color: var(--muted);
  }
  .tab.active .kind {
    color: var(--text);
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
    border-radius: var(--radius-ctl);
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
    border-radius: var(--radius-ctl);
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
