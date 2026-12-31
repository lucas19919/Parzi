<script lang="ts">
  import { tokenCount } from "./format";
  import { createEventDispatcher, onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import InfoCard from "./InfoCard.svelte";
  import ContextBreakdown from "./ContextBreakdown.svelte";
  import RunningCard from "./RunningCard.svelte";
  import SubagentsCard from "./SubagentsCard.svelte";
  import type { SubagentRow } from "./timeline";
  import { reloadBoard } from "./providerStore";
  import { api, onRunEvent, type Question, type SessionMeta } from "./api";
  import type { Approval } from "./live";
  import { folderName } from "./tabs";
  import ProjectMenu from "./ProjectMenu.svelte";
  import BranchMenu from "./BranchMenu.svelte";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";

  export let session = "";
  export let project = "";
  export let projectTitle = "";
  export let folder = "";
  export let branch = "";
  export let remoteHost = "";
  export let remoteAvailable = "";
  export let contextUsed = 0;
  export let contextLimit = 0;
  export let compacting = false;
  export let streaming = false;
  export let threads: SessionMeta[] = [];
  export let running: Set<string> = new Set();
  export let approvals: Approval[] = [];
  export let questions: Question[] = [];
  export let subagents: SubagentRow[] = [];

  const dispatch = createEventDispatcher<{
    openSession: { id: string };
    peekSession: { id: string; title: string };
    compact: void;
    moved: { meta: SessionMeta };
    branchChanged: { branch: string };
    toggleRemote: { on: boolean };
    openSubagent: { id: string; title: string };
  }>();

  // Where the session runs can change while it is stopped: another project,
  // another branch, or a worktree.
  $: local = !remoteHost && !/^[a-z]:/.test(session);
  $: stuck = !session ? "" : !local ? "Moving works on this computer's sessions for now" : streaming ? "Stop the run to switch environment" : "";
  $: movable = !!session && !stuck;
  $: canSwitchBranch = !!folder && local && !streaming;
  $: canToggleHost = !session && !!remoteAvailable && !streaming;
  $: sessionTitle = threads.find((t) => t.id === session)?.title ?? "";
  let projBtn: HTMLButtonElement | null = null;
  let branchBtn: HTMLButtonElement | null = null;
  let projOpen = false;
  let branchOpen = false;
  let moving = false;

  async function move(cwd: string, slug?: string) {
    if (!cwd || moving || !movable) return;
    moving = true;
    try {
      const meta = await api.setSessionEnvironment(session, cwd, slug ?? project);
      dispatch("moved", { meta });
      toast(`Moved to ${folderName(meta.cwd || cwd)}`);
    } catch (e) {
      toastError(e);
    } finally {
      moving = false;
    }
  }

  async function switchBranch(target: string) {
    if (!folder || moving || !canSwitchBranch) return;
    moving = true;
    try {
      const next = await api.gitSwitchBranch(folder, target);
      dispatch("branchChanged", { branch: next || target });
      toast(`Switched to ${next || target}`);
    } catch (e) {
      toastError(e);
    } finally {
      moving = false;
    }
  }

  async function pickFolder() {
    if (!movable || moving) return;
    try {
      const picked = await api.pickFolder(folder);
      if (picked) await move(picked);
    } catch (e) {
      toastError(e);
    }
  }

  $: pct = contextLimit > 0 ? Math.min(100, Math.round((contextUsed / contextLimit) * 100)) : 0;

  $: waiting = new Set([...approvals.map((a) => a.session), ...questions.map((q) => q.session)]);
  $: helpers = (() => {
    const out: SessionMeta[] = [];
    const seen = new Set([session]);
    let frontier = [session];
    for (let depth = 0; frontier.length && depth < 6; depth++) {
      const next = threads.filter((t) => t.parent_id && frontier.includes(t.parent_id) && !seen.has(t.id));
      for (const t of next) seen.add(t.id);
      out.push(...next);
      frontier = next.map((t) => t.id);
    }
    return out.sort((a, b) => (Date.parse(b.updated) || 0) - (Date.parse(a.updated) || 0)).slice(0, 8);
  })();

  onMount(() => {
    const un = onRunEvent((e) => {
      if (e.kind === "done" || e.kind === "error" || e.kind === "paused") void reloadBoard();
    });
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  });
</script>

<!-- Session info lives in a tab's side pane (SidePane's info slot): sections on the pane itself, ruled off from the split line, so nothing floats in it. -->
<aside class="info" aria-label="Session">
  <div class="col">
  <InfoCard id="env" title="Environment">
    {#if canToggleHost}
      <button
        class="info-line row"
        use:tooltip={remoteHost ? `Switch to this computer (currently ${remoteHost})` : `Switch to remote host ${remoteAvailable}`}
        on:click={() => dispatch("toggleRemote", { on: !remoteHost })}
      >
        <span class="key">Runs on</span>
        <span class="info-v value">{remoteHost || "This computer"}</span>
        <span class="row-chev" aria-hidden="true"><Icon name="chevDown" size={12} /></span>
      </button>
    {:else}
      <div class="info-line" use:tooltip={remoteAvailable && session ? "Host is fixed once a session starts" : ""}>
        <span class="key">Runs on</span>
        <span class="info-v value">{remoteHost || "This computer"}</span>
      </div>
    {/if}
    {#if session}
      <button
        bind:this={projBtn}
        class="info-line row"
        aria-disabled={!movable || moving}
        aria-haspopup="menu"
        aria-expanded={projOpen}
        use:tooltip={stuck || `In ${folder}. Click to switch project.`}
        on:click={() => {
          if (!movable || moving) return;
          branchOpen = false;
          projOpen = !projOpen;
        }}
      >
        <span class="key">{project ? "Project" : "Folder"}</span>
        <span class="info-v value">{projectTitle || (folder ? folderName(folder) : "No folder")}</span>
        {#if movable}<span class="row-chev" aria-hidden="true"><Icon name="chevDown" size={12} /></span>{/if}
      </button>
      <!-- Only a git folder has a branch to show. -->
      {#if folder && branch}
        <button
          bind:this={branchBtn}
          class="info-line row"
          aria-disabled={!canSwitchBranch || moving}
          aria-haspopup="menu"
          aria-expanded={branchOpen}
          use:tooltip={stuck || "Switch branch, worktree, or folder"}
          on:click={() => {
            if (!canSwitchBranch || moving) return;
            projOpen = false;
            branchOpen = !branchOpen;
          }}
        >
          <span class="key">Branch</span>
          <span class="info-v value">{branch || "No branch"}</span>
          {#if canSwitchBranch}<span class="row-chev" aria-hidden="true"><Icon name="chevDown" size={12} /></span>{/if}
        </button>
      {/if}
    {:else}
      <div class="info-line" use:tooltip={folder}>
        <span class="key">{project ? "Project" : "Folder"}</span>
        <span class="info-v value">{projectTitle || (folder ? folderName(folder) : "No folder")}</span>
      </div>
      <!-- Only a git folder has a branch to show. -->
      {#if folder && branch}
        <button
          bind:this={branchBtn}
          class="info-line row"
          aria-disabled={!canSwitchBranch || moving}
          aria-haspopup="menu"
          aria-expanded={branchOpen}
          use:tooltip={streaming ? "Stop the run to switch branch" : "Switch git branch"}
          on:click={() => {
            if (!canSwitchBranch || moving) return;
            branchOpen = !branchOpen;
          }}
        >
          <span class="key">Branch</span>
          <span class="info-v value">{branch || "No branch"}</span>
          {#if canSwitchBranch}<span class="row-chev" aria-hidden="true"><Icon name="chevDown" size={12} /></span>{/if}
        </button>
      {/if}
    {/if}
  </InfoCard>
  {#if projOpen}
    <ProjectMenu
      anchor={projBtn}
      {folder}
      project={project ? { slug: project, title: projectTitle || project } : null}
      {branch}
      none={false}
      on:close={() => (projOpen = false)}
      on:error={(e) => toast(e.detail.text, true)}
      on:project={(e) => e.detail.path && void move(e.detail.path, e.detail.slug)}
    />
  {/if}
  {#if branchOpen && folder}
    <BranchMenu
      anchor={branchBtn}
      {folder}
      {branch}
      {sessionTitle}
      on:close={() => (branchOpen = false)}
      on:error={(e) => toast(e.detail.text, true)}
      on:switchBranch={(e) => void switchBranch(e.detail.branch)}
      on:moveFolder={(e) => void move(e.detail.path)}
      on:pickFolder={() => void pickFolder()}
    />
  {/if}

  <!-- A card with nothing to say yet stays away: Context once the session
       has used some, Running once something runs. -->
  {#if contextUsed > 0}
    <InfoCard id="context" title="Context">
      <svelte:fragment slot="aside"><span class:warn={pct >= 70} class:bad={pct >= 90}>{contextLimit > 0 ? `${pct}%` : ""}</span></svelte:fragment>
      {#if contextLimit > 0}
        <ContextBreakdown
          used={contextUsed}
          limit={contextLimit}
          {folder}
          {compacting}
          {streaming}
          on:compact={() => dispatch("compact")}
        />
      {:else}
        <div class="info-line">
          <span class="info-v">Used</span>
          <span class="pct">{tokenCount(contextUsed)}</span>
        </div>
      {/if}
    </InfoCard>
  {/if}

  <SubagentsCard {subagents} on:openSubagent />
  <RunningCard {session} {helpers} {running} {waiting} on:peekSession />
  </div>
</aside>

<style>
  .info {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .col {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow-x: hidden;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .key {
    flex: none;
    color: var(--muted);
  }
  .value {
    text-align: right;
  }
  .warn {
    color: var(--accent);
  }
  .bad {
    color: var(--bad);
  }
  /* Stopped only: while it runs the line still says where, and why it can't move. */
  button.info-line[aria-disabled="true"] {
    cursor: default;
  }
  button.info-line.row[aria-disabled="true"]:hover {
    background: none;
  }
  .pct {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  /* Takes no room until the row is pointed at, so the values share one edge. */
  .row-chev {
    display: none;
    flex: none;
    margin-right: calc(var(--icon-inset) * -1);
    color: var(--muted);
  }
  button.info-line.row:is(:hover, :focus-visible, [aria-expanded="true"]) .row-chev {
    display: inline-flex;
  }
</style>
