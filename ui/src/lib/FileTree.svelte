<script context="module" lang="ts">
  /** Open folders per project, kept while the app runs so a tab switch keeps your place. */
  const openByRoot = new Map<string, Set<string>>();
</script>

<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import { api, type DirEntry } from "./api";

  /** The project folder the tree starts at. */
  export let root = "";

  const dispatch = createEventDispatcher<{ open: { rel: string } }>();

  type Kids = DirEntry[] | "loading" | "error";
  let kids: Record<string, Kids> = {};
  let open = new Set<string>();
  let shownRoot = "";

  $: if (root !== shownRoot) start(root);

  function start(r: string) {
    shownRoot = r;
    kids = {};
    open = openByRoot.get(r) ?? new Set();
    openByRoot.set(r, open);
    if (!r) return;
    // Read the root and every folder left open, fresh each time the tree is shown.
    void load("");
    for (const rel of open) void load(rel);
  }

  async function load(rel: string) {
    const r = root;
    kids = { ...kids, [rel]: kids[rel] && kids[rel] !== "error" ? kids[rel] : "loading" };
    const got: Kids = await api.listDir(r, rel).catch(() => "error" as const);
    if (r === root) kids = { ...kids, [rel]: got };
  }

  function toggle(rel: string) {
    if (open.has(rel)) open.delete(rel);
    else {
      open.add(rel);
      if (!Array.isArray(kids[rel])) void load(rel);
    }
    open = open;
  }

  type Row = { rel: string; name: string; dir: boolean; depth: number } | { note: string; depth: number; at: string };
  function walk(rel: string, depth: number, out: Row[]): Row[] {
    const list = kids[rel];
    if (list === "loading") {
      if (depth > 0) out.push({ note: "Loading…", depth, at: rel });
    } else if (list === "error") out.push({ note: "Could not read this folder", depth, at: rel });
    else if (list) {
      if (!list.length && depth > 0) out.push({ note: "Empty", depth, at: rel });
      for (const e of list) {
        const path = rel ? `${rel}/${e.name}` : e.name;
        out.push({ rel: path, name: e.name, dir: e.dir, depth });
        if (e.dir && open.has(path)) walk(path, depth + 1, out);
      }
    }
    return out;
  }
  // Named so the tree is drawn again whenever a folder is read or toggled.
  $: rows = kids && open && walk("", 0, []);
</script>

<div class="tree" role="tree" aria-label="Project files">
  {#each rows as row ("rel" in row ? row.rel : `note:${row.at}`)}
    {#if "rel" in row}
      <button
        class="node"
        role="treeitem"
        aria-selected="false"
        aria-expanded={row.dir ? open.has(row.rel) : undefined}
        style:--depth={row.depth}
        title={row.rel}
        on:click={() => (row.dir ? toggle(row.rel) : dispatch("open", { rel: row.rel }))}
      >
        <span class="chev" class:shut={!open.has(row.rel)}>
          {#if row.dir}<Icon name="chevDown" size={12} />{/if}
        </span>
        <Icon name={row.dir ? "folder" : "file"} />
        <span class="name">{row.name}</span>
      </button>
    {:else}
      <p class="note" style:--depth={row.depth}>{row.note}</p>
    {/if}
  {/each}
</div>

<style>
  .tree {
    display: flex;
    flex-direction: column;
  }
  .node {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h);
    flex: none;
    /* The chevron starts on the search box's icon line; each level steps in by
       the chevron and its gap, so a child's chevron sits under its parent's folder. */
    --indent: calc(var(--space) * 3 + var(--depth) * var(--space) * 5);
    padding: 0 calc(var(--space) * 2) 0 var(--indent);
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }
  .node:hover {
    background: var(--hover);
  }
  .node :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .chev {
    flex: none;
    width: 12px;
    display: inline-flex;
    transition: transform var(--dur) ease;
  }
  .chev.shut {
    transform: rotate(-90deg);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    margin: 0;
    height: var(--h);
    display: flex;
    align-items: center;
    padding-left: calc(var(--space) * 3 + var(--depth) * var(--space) * 5 + var(--space) * 5);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  @media (prefers-reduced-motion: reduce) {
    .chev {
      transition: none;
    }
  }
</style>
