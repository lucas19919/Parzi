<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api, brain, type Project } from "../api";
  import Icon from "../Icon.svelte";
  import ProjectIcon from "../ProjectIcon.svelte";
  import ProjectIconMenu from "./ProjectIconMenu.svelte";
  import { folderName } from "../tabs";
  import { tooltip } from "../tooltip";
  import "./shared.css";

  /** Projects, one card each: its icon and name, then the folders on this
   *  computer that belong to it (the first is where a new session starts),
   *  then Add folder. A session in any of the folders gets its notes. */
  export let notify: (msg: string, err?: boolean) => void = () => {};

  let projects: Project[] = [];
  let loaded = false;
  let renaming = "";
  let title = "";
  /** The project whose icon menu is open, and the button it opens from. */
  let styling = "";
  const iconButtons: Record<string, HTMLButtonElement> = {};
  /** Projects shown open: all fold away until clicked, so the list reads at
   *  a glance; adding one, or a folder to one, opens it. */
  let open = new Set<string>();
  const unfold = (slug: string, on = !open.has(slug)) => {
    const next = new Set(open);
    if (on) next.add(slug);
    else next.delete(slug);
    open = next;
  };

  const foldersOf = (p: Project) => (p.folders?.length ? p.folders : p.folder ? [p.folder] : []);
  /** The project already holding `folder`, if any. */
  const holder = (folder: string) => projects.find((p) => foldersOf(p).some((f) => f.toLowerCase() === folder.toLowerCase()));

  async function load() {
    try {
      projects = (await brain.projects()).sort((a, b) => a.title.localeCompare(b.title));
    } catch (e) {
      notify(`Couldn't read the projects: ${e}`, true);
    }
    loaded = true;
  }

  async function addProject() {
    const folder = await api.pickFolder().catch(() => null);
    if (!folder) return;
    const have = holder(folder);
    if (have) return notify(`${folderName(folder)} is already in ${have.title}`);
    try {
      const p = await brain.upsertProject(folderName(folder), folder);
      await load();
      unfold(p.slug, true);
      // Named after its folder; ready to be renamed.
      void rename(p);
    } catch (e) {
      notify(`Couldn't add the project: ${e}`, true);
    }
  }

  async function setFolders(p: Project, folders: string[], done: string) {
    try {
      await brain.setProjectFolders(p.slug, folders);
      notify(done);
      await load();
    } catch (e) {
      notify(`Couldn't change the folders: ${e}`, true);
    }
  }

  async function addFolder(p: Project) {
    const folder = await api.pickFolder(p.folder).catch(() => null);
    if (!folder) return;
    const have = holder(folder);
    if (have) return notify(have.slug === p.slug ? `${folderName(folder)} is already here` : `${folderName(folder)} is already in ${have.title}`);
    unfold(p.slug, true);
    await setFolders(p, [...foldersOf(p), folder], `Added ${folderName(folder)} to ${p.title}`);
  }

  async function rename(p: Project) {
    renaming = p.slug;
    title = p.title;
    await tick();
    document.querySelector<HTMLInputElement>(`[data-rename="${p.slug}"]`)?.select();
  }

  async function finishRename(p: Project) {
    if (renaming !== p.slug) return;
    const next = title.trim();
    renaming = "";
    if (!next || next === p.title) return;
    try {
      await brain.upsertProject(next, p.folder, p.slug);
      await load();
    } catch (e) {
      notify(`Couldn't rename the project: ${e}`, true);
    }
  }

  async function setLook(p: Project, color: string | null, icon: string | null) {
    try {
      const next = await brain.setProjectLook(p.slug, color, icon);
      projects = projects.map((x) => (x.slug === p.slug ? { ...x, color: next.color, icon: next.icon } : x));
    } catch (e) {
      notify(`Couldn't change the icon: ${e}`, true);
    }
  }

  /** The project whose Remove was clicked once: a second click removes it.
   *  Its folders and files stay; sessions in them stop getting its notes. */
  let deleting = "";

  async function remove(p: Project) {
    if (deleting !== p.slug) {
      deleting = p.slug;
      return;
    }
    deleting = "";
    try {
      await brain.deleteProject(p.slug);
      notify(`Removed ${p.title}`);
      await load();
    } catch (e) {
      notify(`Couldn't remove the project: ${e}`, true);
    }
  }

  onMount(load);
</script>

<div class="pref-section">
  <!-- Title rows only head a card; controls sit in rows, as on every other page. -->
  <div class="rows">
    <div class="row row-title"><span>Projects</span></div>
    <div class="row">
      <span class="row-label">{loaded && !projects.length ? "No projects yet" : "New project"}</span>
      <span class="row-ctl auto"><button class="btn" on:click={() => void addProject()}>Choose folder</button></span>
    </div>
  </div>

  {#each projects as p (p.slug)}
    {@const folders = foldersOf(p)}
    <div class="rows project">
      <!-- The project's row opens and folds it, as a connector's row does. -->
      <div class="row head">
        {#if renaming === p.slug}
          <ProjectIcon title={p.title} color={p.color} icon={p.icon} />
          <input
            class="tin"
            data-rename={p.slug}
            bind:value={title}
            aria-label="Project name"
            spellcheck="false"
            on:keydown={(e) => {
              if (e.key === "Enter") void finishRename(p);
              if (e.key === "Escape") renaming = "";
            }}
            on:blur={() => void finishRename(p)}
          />
        {:else}
          <button class="row-main" aria-expanded={open.has(p.slug)} on:click={() => unfold(p.slug)}>
            <ProjectIcon title={p.title} color={p.color} icon={p.icon} />
            <span class="row-label">{p.title}</span>
            <span class="count">{folders.length} {folders.length === 1 ? "folder" : "folders"}</span>
            <Icon name={open.has(p.slug) ? "chevDown" : "chevRight"} size={12} />
          </button>
        {/if}
      </div>

      {#if open.has(p.slug)}
      {#each folders as f, i (f)}
        <div class="row nested">
          <span class="row-label folder" title={f}>
            <Icon name="folder" />
            <span class="path">{f}</span>
            {#if i === 0 && folders.length > 1}<span class="start" use:tooltip={"New sessions in this project start here"}>Start</span>{/if}
          </span>
          <span class="row-ctl auto">
            <button class="btn" on:click={() => api.openFilePath(f).catch((e) => notify(String(e), true))}>Open</button>
            {#if folders.length > 1}
              <button class="btn" on:click={() => void setFolders(p, folders.filter((x) => x !== f), `Took ${folderName(f)} out of ${p.title}`)}>Take out</button>
            {/if}
          </span>
        </div>
      {/each}
      <button class="row nested branch-end add" on:click={() => void addFolder(p)}>
        <span class="row-label folder"><Icon name="plus" /><span>Add folder</span></span>
      </button>

      <!-- The card's own actions at its foot, as a connector's are; removing asks twice. -->
      <div class="row end">
        <button
          class="btn"
          bind:this={iconButtons[p.slug]}
          aria-expanded={styling === p.slug}
          on:click={() => (styling = styling === p.slug ? "" : p.slug)}>Icon</button
        >
        <button class="btn" on:click={() => void rename(p)}>Rename</button>
        <button class="btn danger" on:click={() => void remove(p)}>{deleting === p.slug ? "Click again to remove" : "Remove project"}</button>
      </div>
      {/if}
    </div>

    {#if styling === p.slug}
      <ProjectIconMenu
        anchor={iconButtons[p.slug] ?? null}
        title={p.title}
        color={p.color ?? null}
        icon={p.icon ?? null}
        on:change={(e) => void setLook(p, e.detail.color, e.detail.icon)}
        on:close={() => (styling = "")}
      />
    {/if}
  {/each}
</div>

<style>
  /* Folders sit under the name: the row's inset, the icon, the row's gap.
     The branch runs down from under the icon (--rail, its centre) through
     the folder rows, with a tick into each, and turns into Add folder on a
     rounded corner. */
  /* The projects stand apart from the New project card above them. */
  .rows:not(.project) + .project {
    margin-top: calc(var(--space) * 2);
  }
  .project {
    --nest: calc(var(--space) * 3 + var(--h-sm) + var(--space) * 3);
    --rail: calc(var(--space) * 3 + var(--h-sm) / 2);
    --tick: calc(var(--nest) - var(--rail) - var(--space) * 2);
    --branch: color-mix(in srgb, var(--text) 22%, transparent);
  }
  .head .row-label {
    font-weight: 600;
  }
  .count {
    flex: none;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .head .tin {
    flex: 1;
    max-width: var(--w-field);
    font-weight: 600;
  }
  .page .rows .row.nested {
    position: relative;
    padding-left: var(--nest);
  }
  .row.nested::before,
  .row.nested::after {
    content: "";
    position: absolute;
    left: var(--rail);
    pointer-events: none;
  }
  /* The line: the whole row, so the rows join. The first starts just under
     the icon, 2px clear, in the project row's padding. */
  .row.nested::before {
    top: 0;
    bottom: 0;
    border-left: 1px solid var(--branch);
  }
  .head + .row.nested::before {
    top: calc(var(--space) * -3 + 2px);
  }
  /* The tick into each row, stopping short of its icon. */
  .row.nested::after {
    top: 50%;
    width: var(--tick);
    border-top: 1px solid var(--branch);
  }
  /* The last one turns: down to the middle, then round into the row. */
  .row.branch-end::before {
    bottom: 50%;
    width: var(--tick);
    border-bottom: 1px solid var(--branch);
    border-bottom-left-radius: var(--radius-ctl);
  }
  .row.branch-end::after {
    content: none;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    color: var(--muted);
  }
  .path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 400;
    font-size: var(--fs-sm);
  }
  .start {
    flex: none;
    padding: 0 calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    background: var(--selected);
    color: var(--muted);
    font-size: var(--fs-xs);
    font-weight: 500;
    line-height: 1.6;
  }
  .add .folder {
    font-size: var(--fs-sm);
    font-weight: 400;
  }
  .row.end {
    justify-content: flex-end;
    gap: calc(var(--space) * 2);
  }
</style>
