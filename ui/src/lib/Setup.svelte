<script lang="ts">
  // Settings, Setup, and the first page someone sees. Everything is a tile you click once: an
  // agent to connect, a tool to bring notes from, a server.
  import { createEventDispatcher, onDestroy, onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import { onboard, type ProviderStatus, type Scan } from "./api";
  import { board, checking, nextStep, refreshBoard, setupWaits } from "./providerStore";
  import { PROVIDER_ORDER, isUsable, nameOf, stateLabel } from "./providerRows";
  import { slide } from "svelte/transition";
  import { SLIDE, easeOut } from "./motion";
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

  type Group = { id: string; name: string; unit: [string, string]; keys: string[] };

  $: agents = PROVIDER_ORDER.map((id) => $board.find((b) => b.provider === id)).filter((b) => !!b);
  $: groups = groupsOf(scan);

  function groupsOf(s: Scan | null): Group[] {
    if (!s) return [];
    const tools: Group[] = s.tools
      .filter((t) => t.found && t.notes.length)
      .map((t) => ({ id: t.id, name: t.name, unit: ["note", "notes"], keys: t.notes.map((n) => n.source) }));
    const folders = s.folders.filter((f) => f.exists).slice(0, RECENT);
    if (!folders.length) return tools;
    return [...tools, { id: "projects", name: "Projects", unit: ["project", "projects"], keys: folders.map((f) => f.path) }];
  }

  onMount(() => {
    void refreshBoard().catch(() => {});
    void loadRemote();
    // Nothing to bring over is no error to show: the card just stays away.
    onboard
      .scan()
      .then((s) => (scan = s))
      .catch(() => {});
  });
  // Leaving the page, however, is being done with it.
  onDestroy(() => {
    gone = true;
    onboarded.set(true);
  });

  /** What was brought over before, so a tile only offers what is new. */
  const BROUGHT = "parzi.brought.v1";
  let brought = new Set<string>();
  try {
    brought = new Set(JSON.parse(localStorage.getItem(BROUGHT) ?? "[]"));
  } catch {}
  let bringing = "";
  let results: Record<string, string> = {};
  const amount = (n: number, unit: [string, string]) => `${n} ${unit[n === 1 ? 0 : 1]}`;
  const fresh = (g: Group, had: Set<string>) => g.keys.filter((k) => !had.has(k));
  function offer(g: Group, had: Set<string>, said: Record<string, string>): string {
    const n = fresh(g, had).length;
    if (!n) return said[g.id] ?? `${amount(g.keys.length, g.unit)} added`;
    return n < g.keys.length ? `${n} new` : amount(n, g.unit);
  }

  async function bring(g: Group) {
    const keys = fresh(g, brought);
    if (bringing || !keys.length) return;
    bringing = g.id;
    try {
      const r = g.id === "projects" ? await onboard.importTools([], keys) : await onboard.importTools(keys, []);
      const added = `${amount(r.notes + r.projects, g.unit)} added`;
      results = { ...results, [g.id]: r.skipped.length ? `${added}, ${r.skipped.length} skipped` : added };
      if (r.skipped.length) toast(`Skipped ${r.skipped.slice(0, 3).join("; ")}${r.skipped.length > 3 ? ` and ${r.skipped.length - 3} more` : ""}`);
      brought = new Set([...brought, ...keys]);
      localStorage.setItem(BROUGHT, JSON.stringify([...brought]));
    } catch (e) {
      toastError(e);
    } finally {
      bringing = "";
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
    <header>
      <h2>Agents</h2>
      <p class="says truncate" aria-live="polite">
        {#if told}<b>{nameOf(told.provider)}</b> {lineOf(told, $setupWaits.get(told.provider)?.note, nextStep(told)?.label)}{:else}Click one to connect it.{/if}
      </p>
      <button class="icon-btn" aria-label="Check again" use:tooltip={"Check again"} disabled={$checking.size > 0} on:click={() => refreshBoard().catch(() => {})}>
        <Icon name="reload" />
      </button>
    </header>
    <div class="agents">
      {#each agents as a (a.provider)}
        {@const wait = $setupWaits.get(a.provider)}
        {@const busyNow = !!wait || $checking.has(a.provider) || $checking.has("*")}
        {@const todo = wait ? null : nextStep(a)}
        <button
          class="tile agent"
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
  </section>

  {#if groups.length}
    <section aria-label="From your other tools">
      <header><h2>From your other tools</h2></header>
      <div class="sources">
        {#each groups as g (g.id)}
          {@const done = !fresh(g, brought).length}
          <button class="tile source" aria-disabled={done || !!bringing} on:click={() => bring(g)}>
            {#if hasMark(g.id)}<ProviderLogo provider={g.id} size={16} />{:else}<Icon name={g.id === "projects" ? "folder" : "file"} size={16} />{/if}
            <span class="row-label">{g.name}<small>{offer(g, brought, results)}</small></span>
            <span class="badge">
              {#if bringing === g.id}<span class="spinner" />{:else}<Icon name={done ? "check" : "plus"} size={12} />{/if}
            </span>
          </button>
        {/each}
      </div>
    </section>
  {/if}

  <section aria-label="Server">
    <header><h2>Server</h2></header>
    <div class="server" class:open={serverOpen}>
      <button class="tile source" aria-expanded={serverOpen} aria-disabled="false" on:click={() => (serverOpen = !serverOpen)}>
        <Icon name="server" size={16} />
        <span class="row-label">{remoteInfo ? remoteInfo.label : "Linux server"}<small>{remoteInfo ? `Linked${remoteInfo.version ? `, Parzi ${remoteInfo.version}` : ""}` : "Run sessions there over SSH"}</small></span>
        <span class="badge"><Icon name={serverOpen ? "chevDown" : remoteInfo ? "check" : "plus"} size={12} /></span>
      </button>
      {#if serverOpen}
        <div class="form" transition:slide={{ duration: SLIDE, easing: easeOut }}>
          <p>
            {#if remoteInfo}Turn on Remote in the message box to run a session there.{:else}Parzi installs itself there and keeps your projects, settings and sessions in step with this computer.{/if}
            A password is used once, to add Parzi's own key, and never stored.
          </p>
          <div class="fields">
            <input class="tin" aria-label="User" placeholder="User" spellcheck="false" autocomplete="username" disabled={locked} bind:value={remoteUser} />
            <input class="tin" aria-label="Host" placeholder="Host or address" title="host, or host:port" spellcheck="false" disabled={locked} bind:value={remoteHost} />
            <input class="tin" aria-label="Password, optional" type="password" placeholder="Password, if it needs one" autocomplete="current-password" disabled={locked} bind:value={remotePass} />
            <button class="btn" disabled={!remoteUser.trim() || !remoteHost.trim() || locked} on:click={setupRemote}>
              {locked ? "Setting up…" : remoteInfo ? "Set up again" : "Set up"}
            </button>
          </div>
          {#if setupRows.length}
            <ul>
              {#each setupRows as r (r.step)}
                <li>
                  <span class="mark {r.state}">
                    {#if r.state === "ok"}<Icon name="check" />{:else if r.state === "fail"}<Icon name="close" />{:else if r.state === "run"}<span class="spinner" />{/if}
                  </span>
                  <span>{stepName(r.step)}</span>
                  <span class="detail">{r.detail}</span>
                </li>
              {/each}
            </ul>
          {/if}
          {#if setupMsg}<p class:bad={setupState === "error"} class:ok={setupState === "done"}>{setupMsg}</p>{/if}
        </div>
      {/if}
    </div>
  </section>

  {#if first}<div class="end"><button class="btn primary" on:click={() => dispatch("close")}>Start</button></div>{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    min-height: var(--h);
    margin-bottom: calc(var(--space) * 2);
    padding-left: var(--inset);
  }
  h2 {
    flex: none;
    margin: 0;
    font-size: var(--fs-base);
    font-weight: 600;
  }
  .says {
    flex: 1;
    min-width: 0;
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    text-align: right;
  }
  .says b {
    color: var(--text);
    font-weight: 500;
  }
  .end {
    display: flex;
    justify-content: flex-end;
  }
  /* A tile: a check when it is done, a plus when a click would do it. */
  .tile {
    position: relative;
    display: flex;
    align-items: center;
    overflow: hidden;
    background: var(--well);
    border-radius: var(--radius);
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .tile[aria-disabled="true"] {
    cursor: default;
  }
  .tile[aria-disabled="false"]:hover {
    background: var(--top);
  }
  .badge {
    position: absolute;
    top: calc(var(--space) * 2);
    right: calc(var(--space) * 2);
    display: inline-flex;
    color: var(--muted);
  }
  .agents,
  .sources {
    display: grid;
    gap: calc(var(--space) * 2);
  }
  .agents {
    grid-template-columns: repeat(auto-fit, minmax(calc(var(--space) * 24), 1fr));
  }
  .sources {
    grid-template-columns: repeat(auto-fit, minmax(calc(var(--space) * 44), 1fr));
  }
  .agent {
    justify-content: center;
    height: 88px;
    padding: 0;
    font-size: var(--fs-xl);
    font-weight: 600;
  }
  .agent.off {
    opacity: var(--disabled);
  }
  .agent[aria-disabled="false"]:active {
    transform: scale(0.97);
  }
  /* Logo, name and what it brings. */
  .source {
    gap: calc(var(--space) * 3);
    width: 100%;
    height: 64px;
    padding: 0 calc(var(--space) * 8) 0 var(--inset);
    text-align: left;
  }
  .source > :global(svg) {
    flex: none;
  }
  /* The server's tile opens in place: one surface, the form under its name. */
  .server {
    background: var(--well);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .server > .tile {
    background: none;
  }
  .server > .tile:hover {
    background: var(--hover);
  }
  .form {
    padding: 0 var(--pad) var(--pad);
  }
  .form p {
    margin: 0;
    padding: var(--space) var(--pad) calc(var(--space) * 3);
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: var(--lh);
  }
  .form p.ok {
    color: var(--ok);
  }
  .form p.bad {
    color: var(--bad);
  }
  .fields {
    display: flex;
    flex-wrap: wrap;
    gap: calc(var(--space) * 2);
  }
  .fields .tin {
    flex: 1 1 calc(var(--space) * 36);
    min-width: 0;
  }
  .fields > * {
    height: var(--h-field);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    margin: 0;
    padding: calc(var(--space) * 3) var(--pad);
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: calc(var(--space) * 4) calc(var(--space) * 32) 1fr;
    align-items: baseline;
    gap: calc(var(--space) * 2);
    font-size: var(--fs-sm);
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .mark {
    display: inline-flex;
    align-self: center;
    color: var(--muted);
  }
  .mark.fail {
    color: var(--bad);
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
</style>
