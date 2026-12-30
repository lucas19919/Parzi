<script lang="ts">
  // Settings, Setup, and the first page someone sees. Everything is a tile you click once: an
  // agent to connect, a tool to bring notes from, a server.
  import { createEventDispatcher, onDestroy, onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import { onboard, type ProviderStatus, type Scan } from "./api";
  import { board, checking, nextStep, refreshBoard, setupWaits } from "./providerStore";
  import { PROVIDER_ORDER, isUsable, nameOf, stateLabel } from "./providerRows";
  import { onboarded } from "./browserData";
  import { mergeProgress, onRemoteProgress, remote, wantsPassword, remoteInfo as linked, stepName, type RemoteInfo, type RemoteProgress } from "./remote";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";

  /** Opens ready to link a server, even with one linked. */
  export let server = false;

  const dispatch = createEventDispatcher<{ close: void }>();
  /** Start leads into the app the first time; later the page is just settings. */
  const first = !$onboarded;
  const RECENT = 12;

  let scan: Scan | null = null;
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
  let address = "";
  let password = "";
  let running = false;
  /** The server turned the key down: it wants a password, asked for only then. */
  let asks = false;
  let steps: RemoteProgress[] = [];
  let failed = "";
  let field: HTMLInputElement;
  let editing = server;
  try {
    const [user, host] = ["user", "host"].map((k) => localStorage.getItem(`parzi.remote.${k}`) ?? "");
    if (user && host) address = `${user}@${host}`;
  } catch {}
  $: parts = /^([^@\s]+)@(\S+)$/.exec(address.trim());
  $: step = steps[steps.length - 1];
  $: if (server) void tick().then(() => field?.focus());

  async function loadRemote() {
    try {
      remoteInfo = await remote.info();
    } catch (e) {
      toastError(e);
    }
  }

  function edit() {
    editing = true;
    void tick().then(() => field?.focus());
  }

  async function setupRemote() {
    if (!parts || running) return;
    const [, user, host] = parts;
    const secret = password;
    running = true;
    password = "";
    failed = "";
    steps = [];
    const off = await onRemoteProgress((p) => (steps = mergeProgress(steps, p)));
    try {
      localStorage.setItem("parzi.remote.user", user);
      localStorage.setItem("parzi.remote.host", host);
      remoteInfo = await remote.setup(user, host, secret, false);
      linked.set(remoteInfo);
      asks = editing = false;
      if (gone) toast(`Linked to ${remoteInfo.label}.`);
    } catch (e) {
      const why = steps.find((r) => r.state === "fail")?.detail || String(e);
      asks = wantsPassword(why);
      failed = asks && !secret ? "" : why;
      if (gone) toastError(e);
    } finally {
      running = false;
      off();
    }
    if (asks) void tick().then(() => field?.focus());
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

  <section aria-label="Linux server">
    <header>
      <h2>Linux server</h2>
      <p class="says truncate" aria-live="polite">
        {#if running}{#if step}<b>{stepName(step.step)}</b> {step.detail}{:else}Connecting…{/if}{:else if asks}It wants a password.{:else if remoteInfo}Linked{remoteInfo.version ? `, Parzi ${remoteInfo.version}` : ""}{:else}Runs your sessions over SSH.{/if}
      </p>
    </header>
    {#if remoteInfo && !editing}
      <button class="tile line" aria-disabled="false" use:tooltip={"Link again or another one"} on:click={edit}>
        <Icon name="server" size={16} />
        <span class="row-label">{remoteInfo.label}</span>
        <span class="icon-btn"><Icon name="check" /></span>
      </button>
    {:else}
      <form class="tile line" on:submit|preventDefault={setupRemote}>
        <Icon name="server" size={16} />
        {#if asks && !running}
          <input bind:this={field} type="password" aria-label={`Password for ${address}`} placeholder={`Password for ${address}, used once and never stored`} autocomplete="current-password" bind:value={password} />
        {:else}
          <input bind:this={field} aria-label="User and server" placeholder="you@your-server" spellcheck="false" autocomplete="off" disabled={running} bind:value={address} />
        {/if}
        <button class="icon-btn" aria-label="Link" disabled={running || !parts || (asks && !password)}>
          {#if running}<span class="spinner" />{:else}<Icon name="arrowUp" />{/if}
        </button>
        {#if running}<span class="progress sweep"><span></span></span>{/if}
      </form>
      {#if failed || (asks && !running)}
        <div class="below">
          <span class="bad">{failed}</span>
          {#if asks}<button on:click={() => ((asks = false), (failed = ""), edit())}>Another server</button>{/if}
        </div>
      {/if}
    {/if}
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
  .says:last-child {
    padding-right: var(--inset);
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
  /* The server is one line to type in, like the message box. */
  .line {
    width: 100%;
    gap: calc(var(--space) * 3);
    height: var(--h-row-lg);
    padding: 0 var(--pad) 0 var(--inset);
    text-align: left;
  }
  form.line {
    cursor: text;
  }
  .line > :global(svg) {
    flex: none;
  }
  .line input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    background: none;
    color: var(--text);
    font-size: var(--fs-md);
    outline: none;
  }
  .below {
    display: flex;
    gap: calc(var(--space) * 3);
    margin-top: calc(var(--space) * 2);
    padding: 0 var(--inset);
    font-size: var(--fs-sm);
    line-height: var(--lh);
  }
  .bad {
    flex: 1;
    min-width: 0;
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .below button {
    flex: none;
    align-self: flex-start;
    padding: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .below button:hover {
    color: var(--text);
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
