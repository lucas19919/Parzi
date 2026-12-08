<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import PageView from "./PageView.svelte";
  import PaneTabs from "./PaneTabs.svelte";
  import FileReader from "./FileReader.svelte";
  import ResizeGrip from "./ResizeGrip.svelte";
  import { api, type SessionMeta } from "./api";
  import { INFO_TAB, leafName, underFolder, type PaneState } from "./sidePane";
  import { toAddress, type ArtifactDoc, type Tab } from "./tabs";
  import { tooltip } from "./tooltip";

  export let pane: PaneState;
  /** The page tabs behind the pane's browser items. */
  export let pages: Tab[] = [];
  /** Docs of the pane's open files, by item id. */
  export let docs: Record<string, ArtifactDoc> = {};
  export let folder = "";
  /** The session's plan, shown in a Plan tab. */
  export let plan: SessionMeta["plan"] = null;
  /** Whether the pinned Session info tab is available (active session, not bare Home). */
  export let hasInfo = false;
  /** Number of running helper agents, shown as a subtle dot on the pinned icon. */
  export let infoCount = 0;
  export let width = 520;
  export let minWidth = 300;
  export let maxWidth = 960;
  export let open = true;
  export let maximized = false;
  /** Inside a shared session card: no outer frame or margins, just a quiet left hairline. */
  export let joined = false;

  const dispatch = createEventDispatcher<{
    add: { kind: "browser" | "files" | "plan"; url?: string };
    pick: { id: string };
    close: { id: string };
    launcher: void;
    maximize: void;
    dismiss: void;
    resize: { width: number };
    openFile: { path: string };
    navigate: { id: string; url: string };
    error: { text: string };
    openTab: { url: string };
    recover: { id: string };
    resume: { id: string };
    attach: { id: string };
  }>();

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: items = pane.items.filter((i) => i.kind !== "browser" || pageOf(i.id));
  $: showingInfo = hasInfo && pane.active === INFO_TAB;
  $: current = showingInfo ? null : (items.find((i) => i.id === pane.active) ?? null);
  $: page = current?.kind === "browser" ? (pageOf(current.id) ?? null) : null;

  // Quick URL / search input on the empty launcher.
  let launchUrl = "";
  function launchBrowse() {
    const url = toAddress(launchUrl);
    if (!url) return;
    launchUrl = "";
    dispatch("add", { kind: "browser", url });
  }

  // The files list: the session folder, narrowed as you type.
  let query = "";
  let found: string[] = [];
  let listing = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  $: if (current?.kind === "files") search(folder, query);
  function search(root: string, q: string) {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      listing = true;
      found = await api.listFiles(root, q).catch(() => []);
      listing = false;
    }, 120);
  }

  const LAUNCH: { kind: "browser" | "files" | "plan"; icon: IconName; label: string; hint: string }[] = [
    { kind: "browser", icon: "globe", label: "Browser", hint: "Open a web page" },
    { kind: "files", icon: "folder", label: "Files", hint: "Browse project files" },
    { kind: "plan", icon: "plan", label: "Plan", hint: "View session checklist" },
  ];
  $: steps = plan?.items ?? [];
  $: stepsDone = steps.filter((i) => i.state === "done").length;
  $: planPct = steps.length ? Math.round((stepsDone / steps.length) * 100) : 0;
</script>

<aside class="pane" class:shut={!open} class:max={maximized} class:joined aria-label="Side pane" style={maximized ? "" : `width: ${open ? width : 0}px`} inert={!open}>
  {#if !maximized}<ResizeGrip label="Resize side pane" min={minWidth} max={maxWidth} on:resize />{/if}
  <div class="card">
    <div class="pane-head">
      {#if hasInfo}
        <div class="tabs-wrap" role="tablist">
          <button
            class="info-tab"
            class:active={showingInfo}
            class:compact={items.length > 0}
            role="tab"
            aria-selected={showingInfo}
            aria-label={showingInfo ? "Collapse side pane" : infoCount > 0 ? `Session info, ${infoCount} running` : "Session info"}
            use:tooltip={showingInfo ? "Collapse side pane (Ctrl+J)" : "Session info (Ctrl+J)"}
            on:click={() => (showingInfo ? dispatch("dismiss") : dispatch("pick", { id: INFO_TAB }))}
          >
            <span class="flip"><Icon name="panel" size={14} /></span>
            {#if !items.length}<span>Session</span>{/if}
            {#if infoCount > 0 && !showingInfo}<span class="live-dot" aria-hidden="true" />{/if}
          </button>
          {#if items.length}
            <span class="head-sep" aria-hidden="true" />
            <PaneTabs
              {items}
              active={pane.active}
              {pages}
              on:pick={(e) => dispatch("pick", e.detail)}
              on:close={(e) => dispatch("close", e.detail)}
              on:launcher={() => dispatch("launcher")}
            />
          {:else}
            <button
              class="pane-act"
              class:active={!showingInfo && !current}
              aria-label="New"
              use:tooltip={"Open browser, files or plan (Ctrl+B)"}
              on:click={() => dispatch("launcher")}
            >
              <Icon name="plus" size={14} />
            </button>
          {/if}
        </div>
      {:else if items.length}
        <div class="tabs-wrap" role="tablist">
          <PaneTabs
            {items}
            active={pane.active}
            {pages}
            on:pick={(e) => dispatch("pick", e.detail)}
            on:close={(e) => dispatch("close", e.detail)}
            on:launcher={() => dispatch("launcher")}
          />
        </div>
      {:else}
        <span class="pane-title">Workspace</span>
      {/if}
      <div class="pane-actions">
        {#if !showingInfo}
          <button
            class="pane-act"
            aria-label={maximized ? "Restore pane" : "Maximize pane"}
            use:tooltip={maximized ? "Restore" : "Maximize"}
            on:click={() => dispatch("maximize")}
          >
            <Icon name={maximized ? "minimize" : "maximize"} size={14} />
          </button>
        {/if}
        <button
          class="pane-act"
          aria-label="Close side pane"
          use:tooltip={"Close"}
          on:click={() => dispatch("dismiss")}
        >
          <Icon name="close" size={14} />
        </button>
      </div>
    </div>

    {#if showingInfo}
      <div class="body">
        <slot name="info" />
      </div>
    {:else if page}
      {#key page.id}
        <PageView
          tab={page}
          attach
          flush
          on:attach={() => page && dispatch("attach", { id: page.id })}
          on:navigate={(e) => page && dispatch("navigate", { id: page.id, url: e.detail.url })}
          on:error
          on:openTab
          on:recover={() => page && dispatch("recover", { id: page.id })}
          on:resume={() => page && dispatch("resume", { id: page.id })}
        />
      {/key}
    {:else}
      <div class="body">
        {#if current?.kind === "files"}
          <div class="files">
            <label class="find">
              <Icon name="search" size={14} />
              <!-- svelte-ignore a11y-autofocus -->
              <input bind:value={query} placeholder={folder ? "Search files" : "No folder for this session"} disabled={!folder} autofocus spellcheck="false" />
            </label>
            <div class="list">
              {#each found as rel (rel)}
                <button class="row" title={rel} on:click={() => dispatch("openFile", { path: underFolder(folder, rel) })}>
                  <Icon name="file" size={14} />
                  <span class="name">{leafName(rel)}</span>
                  <span class="dir">{rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : ""}</span>
                </button>
              {:else}
                {#if folder && !listing}<p class="none">{query ? "No files match" : "No files"}</p>{/if}
              {/each}
            </div>
          </div>
        {:else if current?.kind === "file" && docs[current.id]}
          {#key `${current.id}:${docs[current.id].version}`}
            <FileReader doc={docs[current.id]} {folder} full />
          {/key}
        {:else if current?.kind === "plan"}
          <div class="plan">
            <div class="plan-head">
              <div class="plan-meta">
                <span class="t-section">Plan</span>
                {#if steps.length}<span class="plan-count">{stepsDone} of {steps.length}</span>{/if}
              </div>
              {#if plan?.doc?.trim()}
                <button class="btn sm" on:click={() => plan?.doc && dispatch("openFile", { path: plan.doc.trim() })}>Open doc</button>
              {/if}
            </div>
            {#if steps.length}
              <div class="plan-bar" aria-hidden="true"><i style="width: {planPct}%" /></div>
            {/if}
            {#if plan?.summary}<p class="plan-sub">{plan.summary}</p>{/if}
            {#if steps.length}
              <ul>
                {#each steps as step, i (i)}
                  <li class={step.state}>
                    <span class="mark {step.state}" aria-hidden="true">
                      {#if step.state === "done"}<Icon name="check" size={12} />{:else}<i />{/if}
                    </span>
                    <span>{step.title}</span>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="none">This session has no plan yet.</p>
            {/if}
          </div>
        {:else if !current}
          <div class="launch">
            <form class="launch-bar" on:submit|preventDefault={launchBrowse}>
              <Icon name="globe" size={14} />
              <input
                bind:value={launchUrl}
                placeholder="Search or enter an address"
                aria-label="Open a web page"
                spellcheck="false"
                autocomplete="off"
              />
            </form>
            <div class="launch-list">
              {#each LAUNCH as l (l.kind)}
                {@const off = l.kind === "plan" && !steps.length}
                <button class="go" disabled={off} use:tooltip={off ? "This session has no plan yet" : ""} on:click={() => dispatch("add", { kind: l.kind })}>
                  <Icon name={l.icon} />
                  <span class="go-label">{l.label}</span>
                  <span class="go-hint">{l.hint}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</aside>

<style>
  /* The column must not clip: the resize grip sits just left of it. */
  .pane {
    position: relative;
    flex: none;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: 0 var(--gap) 0 0;
    transition: width 300ms var(--ease-out), margin-right 300ms var(--ease-out);
  }
  .pane.shut {
    margin-right: 0;
  }
  .pane.shut .card {
    border-width: 0;
  }
  .pane.max {
    flex: 1;
    margin-left: var(--gap);
    transition: none;
  }
  .pane.joined {
    margin: 0;
  }
  .pane.joined.max {
    margin-left: 0;
  }
  .pane.joined > :global(.grip) {
    left: calc(var(--gap) / -2);
  }
  .pane.joined .card {
    background: none;
    border: none;
    border-left: 1px solid var(--line);
    border-radius: 0;
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
  }
  .pane.joined.shut .card,
  .pane.joined.max .card {
    border-left-width: 0;
  }
  .card {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--edge);
    border-bottom: none;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius) var(--radius) 0 0;
  }
  .pane-head {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space);
    padding: var(--space);
    border-bottom: 1px solid var(--line);
    min-height: var(--h-row);
  }
  .tabs-wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .pane-title {
    padding: 0 calc(var(--space) * 2);
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--muted);
    user-select: none;
  }
  .pane-actions {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
  }
  .pane-act {
    width: var(--h);
    height: var(--h);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: transparent;
    border: none;
    border-radius: var(--radius-in);
    color: var(--muted);
    cursor: pointer;
  }
  .pane-act:hover,
  .pane-act.active {
    background: var(--hover);
    color: var(--text);
  }
  .pane-act.active {
    background: var(--selected);
  }
  .info-tab {
    position: relative;
    flex: none;
    height: var(--h);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 2.5);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-in);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .info-tab.compact {
    width: var(--h);
    padding: 0;
  }
  .info-tab:hover {
    background: var(--hover);
    color: var(--text);
  }
  .info-tab.active {
    background: var(--selected);
    color: var(--text);
  }
  .flip {
    display: inline-flex;
  }
  .flip :global(svg) {
    transform: scaleX(-1);
  }
  .live-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }
  .head-sep {
    flex: none;
    width: 1px;
    height: 14px;
    margin: 0 calc(var(--space) * 0.5);
    background: var(--line);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .body :global(.page),
  .body :global(.reader) {
    flex: 1;
    min-height: 0;
  }

  /* Nothing open: one quiet bar to browse, plus the three things the pane holds. */
  .launch {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 4);
    padding: calc(var(--space) * 6);
  }
  .launch-bar {
    width: 100%;
    max-width: 320px;
    height: var(--h-row);
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    background: var(--fill);
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    color: var(--muted);
  }
  .launch-bar:focus-within {
    border-color: var(--accent);
    background: var(--selected);
  }
  .launch-bar input {
    flex: 1;
    min-width: 0;
    background: none;
    border: none;
    outline: none;
    box-shadow: none !important;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-md);
  }
  .launch-list {
    width: 100%;
    max-width: 320px;
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .go {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    height: var(--h-row);
    padding: 0 calc(var(--space) * 3);
    background: none;
    border: none;
    border-radius: var(--radius);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
  }
  .go :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .go-label {
    flex: none;
  }
  .go-hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: right;
    color: var(--faint);
    font-weight: 400;
  }
  .go:hover:not(:disabled) {
    background: var(--hover);
  }
  .go:disabled {
    opacity: var(--disabled);
    cursor: default;
  }

  .plan {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: calc(var(--space) * 4);
    font-size: var(--fs-sm);
  }
  .plan-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .plan-meta {
    display: flex;
    align-items: baseline;
    gap: calc(var(--space) * 2);
  }
  .plan-count {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .plan-bar {
    height: 4px;
    margin-top: calc(var(--space) * 3);
    border-radius: var(--radius-sm);
    background: var(--line);
    overflow: hidden;
  }
  .plan-bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: var(--radius-sm);
    transition: width var(--dur) var(--ease-out);
  }
  .plan-sub {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    line-height: 1.5;
  }
  .plan ul {
    margin: calc(var(--space) * 4) 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
  }
  .plan li {
    display: flex;
    align-items: flex-start;
    gap: calc(var(--space) * 2.5);
    padding: var(--space) calc(var(--space) * 2);
    border-radius: var(--radius);
    line-height: 1.45;
  }
  .plan li.active {
    background: var(--hover);
    font-weight: 500;
  }
  .plan li.done {
    color: var(--muted);
  }
  .mark {
    width: 16px;
    height: 16px;
    flex: none;
    margin-top: calc(var(--space) * 0.5);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  .mark i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid var(--faint);
  }
  .mark.active i {
    border-color: var(--accent);
    background: var(--accent);
  }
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
    padding: 0 calc(var(--space) * 2.5);
    height: var(--h);
    border-radius: var(--radius);
    background: var(--fill);
    color: var(--muted);
  }
  .find:focus-within {
    background: var(--selected);
  }
  .find input {
    flex: 1;
    min-width: 0;
    background: none;
    border: none;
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
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h);
    padding: 0 calc(var(--space) * 2.5);
    background: none;
    border: none;
    border-radius: var(--radius);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }
  .row :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .row:hover {
    background: var(--hover);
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
    color: var(--faint);
  }
  .none {
    margin: calc(var(--space) * 3) 0 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
</style>
