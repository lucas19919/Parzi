<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { slide } from "svelte/transition";
  import { SLIDE, easeOut } from "../motion";
  import { folderName } from "../tabs";
  import { tooltip } from "../tooltip";

  /** "Let's build in <project> on <branch>": the line over a new session's
   *  composer, whose names open the project and branch menus. */
  export let started = false;
  export let remote = false;
  export let remoteHost = "";
  export let remoteCwd = "";
  export let project: { slug: string; title: string; tokens: number } | null = null;
  export let folder = "";
  export let folderLocked = false;
  export let branch = "";
  export let worktree = "";
  export let projOpen = false;
  export let branchOpen = false;
  /** The buttons the menus hang from. */
  export let projBtn: HTMLButtonElement | null = null;
  export let branchBtn: HTMLButtonElement | null = null;

  const dispatch = createEventDispatcher<{ projectMenu: void; branchMenu: void }>();

  $: remoteProject = remote && remoteCwd ? folderName(remoteCwd) : "";
</script>

{#if !started}
    {#if remote}
    <div class="where" transition:slide={{ duration: SLIDE, easing: easeOut }}>
      <span>Let's build {remoteProject ? "in" : "on"}</span>
      <button
        bind:this={projBtn}
        class="where-name"
        class:quiet={!remoteProject && !remoteHost}
        aria-haspopup={folderLocked ? undefined : "menu"}
        aria-expanded={folderLocked ? undefined : projOpen}
        on:click|stopPropagation={() => dispatch("projectMenu")}
        use:tooltip={remoteCwd ? `Runs on ${remoteHost} in ${remoteCwd}` : `Runs on ${remoteHost}, in its own scratch folder`}
      >{remoteProject || remoteHost || "a project"}</button>
      {#if remoteProject && remoteHost}<span>on {remoteHost}</span>{/if}
    </div>
  {:else}
    <div class="where" transition:slide={{ duration: SLIDE, easing: easeOut }}>
      <span>Let's build in</span>
      <button
        bind:this={projBtn}
        class="where-name"
        class:quiet={!project && !folder}
        aria-haspopup={folderLocked ? undefined : "menu"}
        aria-expanded={folderLocked ? undefined : projOpen}
        on:click|stopPropagation={() => dispatch("projectMenu")}
        use:tooltip={project ? `Project ${project.title}` : folder ? folder : "Pick a folder to work in"}
      >{project ? project.title : folder ? folderName(folder) : "a project"}</button>
      {#if folder && branch}
        <span>on</span>
        <button
          bind:this={branchBtn}
          class="where-branch"
          aria-haspopup={folderLocked ? undefined : "menu"}
          aria-expanded={folderLocked ? undefined : branchOpen}
          on:click|stopPropagation={() => dispatch("branchMenu")}
          use:tooltip={folderLocked ? `On ${branch}` : worktree ? `A worktree of its own, from ${worktree}` : `In the folder, on ${branch}`}
        >{worktree && !folderLocked ? `new from ${worktree}` : branch}</button>
      {/if}
    </div>
  {/if}
{/if}

<style>
  /* On Home the line hangs above the box, so the box alone is what centres. */
  :global(.ob.hero) .where {
    position: absolute;
    bottom: 100%;
    left: 0;
    right: 0;
  }
  .where {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: var(--space);
    min-width: 0;
    margin: 0 0 calc(var(--space) * 2) calc(var(--space) * 3);
    font-size: var(--fs-sm);
    line-height: 1.4;
    color: var(--muted);
  }
  .where-name,
  .where-branch {
    min-width: 0;
    max-width: 100%;
    padding: 0;
    overflow: hidden;
    background: none;
    border: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    line-height: inherit;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }
  .where-name.quiet {
    color: var(--muted);
  }
  .where-name:hover,
  .where-branch:hover,
  .where-name.quiet:hover {
    color: var(--text);
  }
</style>
