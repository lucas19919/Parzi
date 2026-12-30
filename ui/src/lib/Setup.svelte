<script lang="ts">
  // Settings, Setup, and the first page someone sees: a grid of agents to connect, what other
  // tools can bring along, a server.
  import { createEventDispatcher, onDestroy, onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import { onboard, type ProviderStatus, type Scan } from "./api";
  import { board, checking, nextStep, refreshBoard, setupWaits } from "./providerStore";
  import { PROVIDER_ORDER, isUsable, nameOf, stateLabel } from "./providerRows";
  import { onboarded } from "./browserData";
  import { mergeProgress, onRemoteProgress, remote, remoteInfo as linked, stepName, type RemoteInfo, type RemoteProgress } from "./remote";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";

  /** Opens with the server form showing. */
  export let server = false;

  const dispatch = createEventDispatcher<{ close: void }>();
  /** Start leads into the app the first time; later the page is just settings. */
  const first = !$onboarded;
  const RECENT = 12;

  let scan: Scan | null = null;
  let busy = false;
  let picked = new Set<string>();
  let open = new Set<string>();
  let toolResult = "";
  let skipped: string[] = [];
  let serverOpen = server;
  let gone = false;

  // The agent the line under the grid speaks of: the one pointed at, else the
  // one being set up.
  let looked = "";
  $: told = agents.find((a) => a.provider === (looked || [...$setupWaits.keys()][0]));
  function lineOf(a: ProviderStatus, note?: string, todo?: string): string {
    if (note) return note;
    if (a.state === "disabled") return "Off. Turn it on in Settings, Providers.";
    const state = stateLabel(a);
    return todo ? `${state}. Click to ${todo.toLowerCase()}.` : state;
  }

  type Group = { id: string; name: string; unit: [string, string]; items: { key: string; title: string; hint: string }[] };

  $: agents = PROVIDER_ORDER.map((id) => $board.find((b) => b.provider === id)).filter((b) => !!b);
  $: groups = groupsOf(scan);

  function groupsOf(s: Scan | null): Group[] {
    if (!s) return [];
    const tools: Group[] = s.tools
      .filter((t) => t.found && t.notes.length)
      .map((t) => ({ id: t.id, name: t.name, unit: ["note", "notes"], items: t.notes.map((n) => ({ key: n.source, title: n.title, hint: n.source })) }));
    const folders = s.folders.filter((f) => f.exists).slice(0, RECENT);
    if (!folders.length) return tools;
    return [...tools, { id: "projects", name: "Projects", unit: ["project", "projects"], items: folders.map((f) => ({ key: f.path, title: f.name, hint: f.path })) }];
  }

  onMount(() => {
    void refreshBoard().catch(() => {});
    void loadRemote();
    // Nothing to bring over is no error to show: the card just stays away.
    onboard
      .scan()
      .then((s) => {
        scan = s;
        picked = new Set(groupsOf(s).flatMap((g) => g.items.map((i) => i.key)));
      })
      .catch(() => {});
  });
  // Leaving the page, however, is being done with it.
  onDestroy(() => {
    gone = true;
    onboarded.set(true);
  });

  const pickedIn = (g: Group, set: Set<string>) => g.items.filter((i) => set.has(i.key)).length;

  function count(g: Group, set: Set<string>) {
    const n = g.items.length;
    const k = pickedIn(g, set);
    const unit = g.unit[n === 1 ? 0 : 1];
    return k && k < n ? `${k} of ${n} ${unit}` : `${n} ${unit}`;
  }

  function pickGroup(g: Group) {
    const all = pickedIn(g, picked) === g.items.length;
    const next = new Set(picked);
    for (const i of g.items) {
      if (all) next.delete(i.key);
      else next.add(i.key);
    }
    picked = next;
  }

  function toggle(set: Set<string>, key: string) {
    const next = new Set(set);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    return next;
  }

  function mixed(node: HTMLInputElement, on: boolean) {
    node.indeterminate = on;
    return { update: (v: boolean) => (node.indeterminate = v) };
  }

  async function importFromTools() {
    const keys = (projects: boolean) =>
      groups.filter((g) => (g.id === "projects") === projects).flatMap((g) => g.items.map((i) => i.key).filter((k) => picked.has(k)));
    busy = true;
    try {
      const r = await onboard.importTools(keys(false), keys(true));
      toolResult = `Added ${r.notes} ${r.notes === 1 ? "note" : "notes"} and ${r.projects} ${r.projects === 1 ? "project" : "projects"} to your brain.`;
      skipped = r.skipped;
    } catch (e) {
      toastError(e);
    } finally {
      busy = false;
    }
  }

  let remoteInfo: RemoteInfo | null = null;
  let remoteUser = "";
  let remoteHost = "";
  let remotePass = "";
  let setupRows: RemoteProgress[] = [];
  let setupState: "idle" | "running" | "done" | "error" = "idle";
  let setupMsg = "";
  try {
    remoteUser = localStorage.getItem("parzi.remote.user") ?? "";
    remoteHost = localStorage.getItem("parzi.remote.host") ?? "";
  } catch {}
  $: try {
    localStorage.setItem("parzi.remote.user", remoteUser);
    localStorage.setItem("parzi.remote.host", remoteHost);
  } catch {}

  $: locked = setupState === "running";

  async function loadRemote() {
    try {
      remoteInfo = await remote.info();
      if (remoteInfo) serverOpen = true;
    } catch (e) {
      toastError(e);
    }
  }

  async function setupRemote() {
    const user = remoteUser.trim();
    const host = remoteHost.trim();
    if (!user || !host || setupState === "running") return;
    setupState = "running";
    setupRows = [];
    setupMsg = "";
    const password = remotePass;
    remotePass = "";
    const off = await onRemoteProgress((p) => (setupRows = mergeProgress(setupRows, p)));
    try {
      remoteInfo = await remote.setup(user, host, password, false);
      linked.set(remoteInfo);
      setupState = "done";
      setupMsg = `Linked to ${remoteInfo.label}.`;
      if (gone) toast(setupMsg);
    } catch (e) {
      setupState = "error";
      setupMsg = setupRows.some((r) => r.state === "fail") ? "" : String(e);
      if (gone) toastError(e);
    } finally {
      off();
    }
  }
</script>

  <section aria-label="Agents">
    <div class="agents">
      {#each agents as a (a.provider)}
        {@const wait = $setupWaits.get(a.provider)}
        {@const busyNow = !!wait || $checking.has(a.provider) || $checking.has("*")}
        {@const todo = wait ? null : nextStep(a)}
        <button
          class="agent"
          class:off={!busyNow && !todo && !isUsable(a)}
          aria-label={`${nameOf(a.provider)}: ${lineOf(a, wait?.note, todo?.label)}`}
          aria-disabled={busyNow || !todo}
          on:mouseenter={() => (looked = a.provider)}
          on:mouseleave={() => (looked = "")}
          on:focus={() => (looked = a.provider)}
          on:blur={() => (looked = "")}
          on:click={() => !busyNow && todo?.run(a.provider)}
        >
          {#if hasMark(a.provider)}<ProviderLogo provider={a.provider} size={32} />{:else}{a.provider.slice(0, 1).toUpperCase()}{/if}
          <span class="badge">
            {#if busyNow}<span class="spinner" />{:else if isUsable(a)}<Icon name="check" size={12} />{:else if todo}<Icon name="plus" size={12} />{/if}
          </span>
          {#if wait}
            {#key wait.note}
              <span class="progress" class:sweep={!wait.eta} style:--eta="{wait.eta}ms"><span></span></span>
            {/key}
          {/if}
        </button>
      {/each}
    </div>
    <div class="under">
      <p class="says truncate" aria-live="polite">
        {#if told}<b>{nameOf(told.provider)}</b> {lineOf(told, $setupWaits.get(told.provider)?.note, nextStep(told)?.label)}{:else}Click an agent to connect it.{/if}
      </p>
      <button class="icon-btn" aria-label="Check again" use:tooltip={"Check again"} disabled={$checking.size > 0} on:click={() => refreshBoard().catch(() => {})}>
        <Icon name="reload" />
      </button>
    </div>
  </section>

  {#if toolResult || groups.length}
    <section class="rows">
      <div class="row row-title">
        <span>From your other tools</span>
        {#if !toolResult}<button class="btn" disabled={busy || !picked.size} on:click={importFromTools}>{busy ? "Importing…" : "Import"}</button>{/if}
      </div>
      {#if toolResult}
        <div class="inset">
          <p class="lead">{toolResult}</p>
          {#each skipped.slice(0, 5) as s}<p class="lead">Skipped {s}</p>{/each}
          {#if skipped.length > 5}<p class="lead">Skipped {skipped.length - 5} more</p>{/if}
        </div>
      {:else}
        <div class="list">
          {#each groups as g (g.id)}
            {@const k = pickedIn(g, picked)}
            <div class="item">
              <label class="pick">
                <input type="checkbox" checked={k === g.items.length} use:mixed={k > 0 && k < g.items.length} on:change={() => pickGroup(g)} />
                <span class="title">{g.name}</span>
              </label>
              <button class="more" aria-expanded={open.has(g.id)} on:click={() => (open = toggle(open, g.id))}>
                {count(g, picked)}
                <Icon name={open.has(g.id) ? "chevDown" : "chevRight"} size={12} />
              </button>
            </div>
            {#if open.has(g.id)}
              <div class="list picks">
                {#each g.items as it (it.key)}
                  <label class="item compact" title={it.hint}>
                    <input type="checkbox" checked={picked.has(it.key)} on:change={() => (picked = toggle(picked, it.key))} />
                    <span class="title">{it.title}</span>
                  </label>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <section class="rows">
    <button class="row" aria-expanded={serverOpen} on:click={() => (serverOpen = !serverOpen)}>
      <span class="row-label">A Linux server</span>
      <span class="quiet">{remoteInfo ? remoteInfo.label : "Optional"}</span>
      <Icon name={serverOpen ? "chevDown" : "chevRight"} size={12} />
    </button>
    {#if serverOpen}
      <div class="inset server">
        <p class="lead">Parzi installs itself there over SSH and keeps your projects, settings and sessions. This computer stays in step with it.</p>
          {#if remoteInfo && setupState !== "running"}
            <div class="item">
              <span class="grow">
                <span class="title">{remoteInfo.label}</span>
                <span class="sub ok">Linked{remoteInfo.version ? ` · Parzi ${remoteInfo.version}` : ""}. Turn on Remote in the composer to run a session there.</span>
              </span>
            </div>
          {/if}
          <div class="remote-form">
            <label>
              <span>User</span>
              <input placeholder="you" spellcheck="false" autocomplete="username" disabled={locked} bind:value={remoteUser} />
            </label>
            <label>
              <span>Host</span>
              <input placeholder="gpu-box or 203.0.113.7" title="host, or host:port" spellcheck="false" disabled={locked} bind:value={remoteHost} />
            </label>
            <label>
              <span>Password <em>(optional)</em></span>
              <input type="password" placeholder="Only if there is no key login" autocomplete="current-password" disabled={locked} bind:value={remotePass} />
            </label>
          </div>
          <div class="action">
            <button class="btn" disabled={!remoteUser.trim() || !remoteHost.trim() || locked} on:click={setupRemote}>
              <Icon name="wrench" size={12} /><span>{locked ? "Setting up…" : remoteInfo ? "Set up again" : "Set up"}</span>
            </button>
            {#if setupMsg}<span class="result" class:bad={setupState === "error"}>{setupMsg}</span>{/if}
          </div>
          {#if setupRows.length}
            <ul class="setup-log">
              {#each setupRows as r (r.step)}
                <li>
                  <span class="mark {r.state}">
                    {#if r.state === "ok"}<Icon name="check" />{:else if r.state === "fail"}<Icon name="close" />{:else if r.state === "run"}<span class="spinner" />{/if}
                  </span>
                  <span class="name">{stepName(r.step)}</span>
                  <span class="detail">{r.detail}</span>
                </li>
              {/each}
            </ul>
          {/if}
          <p class="fine">With a password, Parzi adds its own SSH key to that account so it can reconnect without one. The password itself is never stored.</p>
      </div>
    {/if}
  </section>

  {#if first}<div class="end"><button class="btn primary" on:click={() => dispatch("close")}>Start</button></div>{/if}

<style>
  .inset {
    padding: 0 var(--inset) var(--inset);
  }
  .under {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    margin-top: calc(var(--space) * 2);
    padding-left: var(--inset);
  }
  .says {
    flex: 1;
    min-width: 0;
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .says b,
  .quiet {
    font-weight: 500;
  }
  .says b {
    color: var(--text);
  }
  .quiet {
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .end {
    display: flex;
    justify-content: flex-end;
  }
  /* One tile per agent, only its logo: a check when it is connected, a plus when a click
     would connect it. */
  .agents {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(calc(var(--space) * 24), 1fr));
    gap: calc(var(--space) * 2);
  }
  .agent {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    height: 88px;
    padding: 0;
    overflow: hidden;
    background: var(--well);
    border-radius: var(--radius);
    color: var(--text);
    font-size: var(--fs-xl);
    font-weight: 600;
    cursor: pointer;
  }
  .agent.off {
    opacity: var(--disabled);
  }
  .agent[aria-disabled="true"] {
    cursor: default;
  }
  .agent[aria-disabled="false"]:hover {
    background: var(--top);
  }
  .agent[aria-disabled="false"]:active {
    transform: scale(0.97);
  }
  .badge {
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 2);
    display: inline-flex;
    color: var(--muted);
  }
  .lead {
    margin: 0;
    font-size: var(--fs-md);
    line-height: var(--lh);
    color: var(--muted);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .list.picks {
    max-height: 220px;
    margin-left: calc(var(--space) * 6);
    overflow-y: auto;
  }
  .item {
    position: relative;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    padding: var(--pad) var(--inset);
    border-radius: var(--radius-ctl);
    cursor: default;
    transition: background var(--dur) ease;
  }
  label.item {
    cursor: pointer;
  }
  .item:hover {
    background: var(--hover);
  }
  .item.compact {
    padding: var(--space) var(--inset);
  }
  .grow {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-md);
    color: var(--text);
  }
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .sub.ok {
    color: var(--ok);
  }
  .pick {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    cursor: pointer;
  }
  .more {
    margin-right: var(--hang);
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h-sm);
    padding: var(--space) calc(var(--space) * 2);
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .more:hover {
    background: var(--hover);
    color: var(--text);
  }
  .server {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
  }
  .remote-form {
    display: flex;
    gap: calc(var(--space) * 2);
    margin: var(--space) 0 calc(var(--space) * 2);
  }
  .remote-form label {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space);
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .remote-form input {
    padding: var(--pad);
    background: var(--top);
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-md);
    outline: none;
  }
  .remote-form input:focus {
    background: var(--top);
  }
  .result.bad {
    color: var(--bad);
  }
  .setup-log {
    list-style: none;
    margin: calc(var(--space) * 3) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .setup-log li {
    display: grid;
    grid-template-columns: 18px 130px 1fr;
    align-items: baseline;
    gap: calc(var(--space) * 2);
    font-size: var(--fs-md);
  }
  .setup-log .name {
    color: var(--text);
  }
  .setup-log .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .mark {
    display: inline-flex;
    align-self: center;
  }
  .mark.ok {
    color: var(--muted);
  }
  .mark.fail {
    color: var(--bad);
  }
  .fine {
    margin: calc(var(--space) * 3) 0 0;
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .progress {
    position: absolute;
    left: calc(var(--space) * 3);
    right: calc(var(--space) * 3);
    bottom: calc(var(--space) * 2);
    height: 2px;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--edge);
  }
  .progress span {
    position: absolute;
    inset: 0 8% 0 0;
    border-radius: inherit;
    background: var(--accent);
    transform-origin: left;
    animation: fill var(--eta) var(--ease-out) forwards;
  }
  .progress.sweep span {
    inset: 0 auto 0 0;
    width: 30%;
    animation: sweep 1.4s ease-in-out infinite;
  }
  .action {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    margin-top: calc(var(--space) * 4);
  }
  .action .btn {
    flex: none;
    white-space: nowrap;
  }
  .result {
    font-size: var(--fs-sm);
    color: var(--ok);
  }
</style>
