<script lang="ts">
  import { createEventDispatcher, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import { displayTitle, hostOf, type Tab } from "./tabs";
  import { faviconUrl } from "./browserData";
  import { pressDrag, tabDragStarted, tabRelease, type PressDrag } from "./gestures";
  import { sessionMarks } from "./activity";
  import { tooltip } from "./tooltip";

  export let tabs: Tab[] = [];
  export let activeTabId = "";
  export let threads: { id: string; model: string }[] = [];
  export let liveModel = "";

  function sessionMark(tab: Tab, activeId: string, live: string, list: { id: string; model: string }[]) {
    if (tab.kind !== "session") return "";
    if (tab.id === activeId && live) return live.split("/")[0];
    const stored = tab.sessionId ? list.find((t) => t.id === tab.sessionId)?.model : undefined;
    return (stored ? stored.split("/")[0] : "") || (tab.composer?.model?.split("/")[0] ?? "");
  }
  $: markById = new Map(tabs.map((tab) => [tab.id, sessionMark(tab, activeTabId, liveModel, threads)]));

  const dispatch = createEventDispatcher<{
    select: { id: string };
    close: { id: string };
    move: { id: string; to: number };
    newTab: void;
  }>();

  let strip: HTMLElement;
  const els: Record<string, HTMLElement> = {};
  let broken = new Set<string>();
  let dragId = "";
  let dragX = 0;
  let order: string[] | null = null;
  let swallow = "";

  $: shown = order ? order.map((id) => tabs.find((t) => t.id === id)).filter((t): t is Tab => !!t) : tabs;
  $: markOf = (sessionId?: string | null) => (sessionId ? $sessionMarks[sessionId] : undefined);
  const MARK_WORDS: Record<string, string> = { waiting: "waiting for you", running: "working", done: "finished", failed: "failed" };
  $: markTitle = (title: string, sessionId?: string | null) => {
    const mark = markOf(sessionId);
    return mark ? `${title} · ${MARK_WORDS[mark]}` : title;
  };
  /** The dot after a session tab's title: it needs you, or its last run
   *  finished or failed and nobody has opened it since. Working shows as
   *  the spinner instead. */
  $: dotOf = (sessionId?: string | null) => {
    const mark = markOf(sessionId);
    return mark && mark !== "running" ? mark : "";
  };

  $: if (strip && activeTabId) void tick().then(() => strip?.querySelector('[aria-selected="true"]')?.closest(".tab")?.scrollIntoView({ block: "nearest", inline: "nearest" }));

  let collapsed = new Set<string>();
  let touched = new Set<string>();

  $: {
    let changed = false;
    for (const [sid, kids] of groups.kids) {
      if (kids.length && !touched.has(sid) && !collapsed.has(sid)) {
        collapsed.add(sid);
        changed = true;
      }
    }
    if (changed) collapsed = new Set(collapsed);
  }

  $: groups = (() => {
    const bySession = new Map<string, Tab>();
    for (const t of shown) if (t.kind === "session" && t.sessionId) bySession.set(t.sessionId, t);
    const kids = new Map<string, Tab[]>();
    const lone: Tab[] = [];
    for (const t of shown) {
      const parent = t.kind === "page" ? t.owner || t.group : t.kind === "session" || t.kind === "artifact" ? t.group : null;
      if (parent && bySession.has(parent)) {
        const arr = kids.get(parent) ?? [];
        arr.push(t);
        kids.set(parent, arr);
      } else {
        lone.push(t);
      }
    }
    return { bySession, kids, lone };
  })();

  function toggleGroup(sessionId: string) {
    touched = new Set(touched).add(sessionId);
    collapsed = new Set(collapsed);
    if (collapsed.has(sessionId)) collapsed.delete(sessionId);
    else collapsed.add(sessionId);
  }

  async function onKey(e: KeyboardEvent, id: string) {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      dispatch("select", { id });
    } else if (e.ctrlKey && e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      const at = tabs.findIndex((t) => t.id === id);
      const back = e.key === "ArrowLeft" || e.key === "ArrowUp";
      dispatch("move", { id, to: Math.max(0, at + (back ? -1 : 1)) });
      await tick();
      els[id]?.querySelector<HTMLElement>('[role="tab"]')?.focus();
    }
  }

  function onAux(e: MouseEvent, id: string) {
    if (e.button === 1) dispatch("close", { id });
  }

  function onPick(id: string) {
    if (swallow === id) {
      swallow = "";
      return;
    }
    dispatch("select", { id });
  }

  type Press = { id: string; x: number; y: number; grab: number };

  const drag = (id: string): PressDrag<Press> => ({
    press(e) {
      swallow = "";
      if ((e.target as HTMLElement).closest(".close")) return null;
      const el = els[id];
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { id, x: e.clientX, y: e.clientY, grab: e.clientX - r.left };
    },
    starts: (p, e) => tabDragStarted(p.x, p.y, e.clientX, e.clientY),
    start(p) {
      dragId = p.id;
      order = tabs.map((t) => t.id);
    },
    drag: (p, e) => void follow(p, e.clientX),
    release(p) {
      const result = tabRelease({ pressId: p.id, dragId, order, ids: tabs.map((t) => t.id) });
      reset();
      if (result.kind === "move") {
        swallow = result.id;
        dispatch("move", { id: result.id, to: result.to });
        dispatch("select", { id: result.id });
      } else if (result.kind === "select") {
        swallow = result.id;
        dispatch("select", { id: result.id });
      }
    },
    cancel() {
      reset();
      swallow = "";
    },
  });

  async function follow(press: Press, client: number) {
    const el = els[dragId];
    if (!el || !order) return;
    const box = strip.getBoundingClientRect();
    const size = (id: string) => (els[id] ? els[id].offsetWidth : 0);
    const start = (id: string) => (els[id] ? els[id].offsetLeft : 0);
    const end = Math.max(...order.map((id) => (els[id] ? start(id) + size(id) : 0)));
    const scroll = strip.scrollLeft;
    const origin = box.left;
    const pos = Math.max(0, Math.min(client - origin + scroll - press.grab, end - size(dragId)));
    const far = pos + size(dragId);
    const mine = order.indexOf(dragId);
    const before = order.filter((id, i) => {
      if (id === dragId || !els[id]) return false;
      const center = start(id) + size(id) / 2;
      return i < mine ? pos >= center : far > center;
    });
    const next = [...before, dragId, ...order.filter((id) => id !== dragId && !before.includes(id))];
    if (next.join() !== order.join()) {
      order = next;
      await tick();
    }
    if (!dragId) return;
    dragX = pos - start(dragId);
  }

  function reset() {
    dragId = "";
    dragX = 0;
    order = null;
  }
</script>

<div class="tabs" class:none={!shown.length} role="tablist" bind:this={strip}>
  {#each groups.lone as tab (tab.id)}
    {@const attached = tab.kind === "session" && tab.sessionId ? (groups.kids.get(tab.sessionId) ?? []) : []}
    {@const shut = tab.sessionId ? collapsed.has(tab.sessionId) && !attached.some((a) => a.id === activeTabId) : false}
    {@const linked = `${attached.length} page${attached.length === 1 ? "" : "s"} from this session`}
    {@const provider = markById.get(tab.id) ?? ""}
    {#if attached.length && !shut}
      <div class="group">
        <div
          bind:this={els[tab.id]}
          class="tab"
          class:active={tab.id === activeTabId}
          class:dragging={tab.id === dragId}
          style={tab.id === dragId ? `transform: translateX(${dragX}px)` : ""}
          use:pressDrag={drag(tab.id)}
          on:auxclick={(e) => onAux(e, tab.id)}
        >
          <div
            class="pick"
            role="tab"
            tabindex="0"
            aria-selected={tab.id === activeTabId}
            title={markTitle(displayTitle(tab.title), tab.sessionId)}
            on:click={() => onPick(tab.id)}
            on:keydown={(e) => onKey(e, tab.id)}
          >
            <span class="kind">
              {#if tab.loading || markOf(tab.sessionId) === "running"}
                <span class="spinner" />
              {:else if hasMark(provider)}
                <ProviderLogo {provider} size={14} mono />
              {:else}
                <Icon name="bot" />
              {/if}
            </span>
            <span class="title">{displayTitle(tab.title)}</span>
            {#if dotOf(tab.sessionId)}<span class="dot {dotOf(tab.sessionId)}" />{/if}
          </div>
          <button
            class="close count on"
            tabindex="-1"
            aria-hidden="true"
            use:tooltip={`Hide ${linked}`}
            on:click|stopPropagation={() => tab.sessionId && toggleGroup(tab.sessionId)}
          >
            {attached.length}
          </button>
          <button
            class="close"
            tabindex="-1"
            aria-hidden="true"
            use:tooltip={"Close tab"}
            on:click|stopPropagation={() => dispatch("close", { id: tab.id })}
          >
            <Icon name="close" size={12} />
          </button>
        </div>
        {#each attached as sub (sub.id)}
          {@const subProvider = markById.get(sub.id) ?? ""}
          <div class="tab sub" class:active={sub.id === activeTabId} on:auxclick={(e) => onAux(e, sub.id)}>
            <div
              class="pick"
              role="tab"
              tabindex="0"
              aria-selected={sub.id === activeTabId}
              title={`${tab.title || "Session"} › ${sub.title || sub.url || "New page"}`}
              on:click={() => onPick(sub.id)}
              on:keydown={(e) => onKey(e, sub.id)}
            >
            <span class="kind">
              {#if sub.loading || markOf(sub.sessionId) === "running"}
                <span class="spinner" />
              {:else if hasMark(subProvider)}
                <ProviderLogo provider={subProvider} size={14} mono />
              {:else if sub.kind === "session"}
                <Icon name="bot" />
              {:else if sub.kind === "artifact"}
                  <Icon name="file" />
                {:else if sub.url && !broken.has(sub.url)}
                  <img src={sub.favicon || faviconUrl(sub.url)} alt="" on:error={() => sub.url && (broken = new Set(broken).add(sub.url))} />
                {:else}
                  <Icon name="globe" />
                {/if}
              </span>
              <span class="title">{displayTitle(sub.title, sub.kind === "session" ? "Side session" : "New page")}</span>
              {#if dotOf(sub.sessionId)}<span class="dot {dotOf(sub.sessionId)}" />{/if}
            </div>
            <button
              class="close"
              tabindex="-1"
              aria-hidden="true"
              use:tooltip={"Close tab"}
              on:click|stopPropagation={() => dispatch("close", { id: sub.id })}
            >
              <Icon name="close" size={12} />
            </button>
          </div>
        {/each}
      </div>
    {:else}
    <div
      bind:this={els[tab.id]}
      class="tab"
      class:active={tab.id === activeTabId}
      class:dragging={tab.id === dragId}
      style={tab.id === dragId ? `transform: translateX(${dragX}px)` : ""}
      use:pressDrag={drag(tab.id)}
      on:auxclick={(e) => onAux(e, tab.id)}
    >
      <div
        class="pick"
        role="tab"
        tabindex="0"
        aria-selected={tab.id === activeTabId}
        title={tab.kind === "page" ? tab.url || tab.title : markTitle(tab.title, tab.sessionId)}
        on:click={() => onPick(tab.id)}
        on:keydown={(e) => onKey(e, tab.id)}
      >
            <span class="kind">
              {#if tab.loading || markOf(tab.sessionId) === "running"}
                <span class="spinner" />
              {:else if tab.kind === "page" && tab.url && !broken.has(tab.url)}
                <img src={tab.favicon || faviconUrl(tab.url)} alt="" on:error={() => tab.url && (broken = new Set(broken).add(tab.url))} />
              {:else if provider && hasMark(provider)}
                <ProviderLogo {provider} size={14} mono />
              {:else if tab.kind === "session" && !tab.sessionId}
                <Icon name="home" />
              {:else}
                <Icon name={tab.kind === "page" ? "globe" : tab.kind === "artifact" ? "file" : tab.sessionId?.startsWith("r:") || tab.sessionId?.startsWith("m:") ? "server" : "bot"} />
              {/if}
            </span>
        <span class="title">{tab.title || (tab.kind === "page" ? "New page" : "New session")}</span>
        {#if dotOf(tab.sessionId)}<span class="dot {dotOf(tab.sessionId)}" />{/if}
      </div>
      {#if attached.length}
        <button
          class="close count"
          tabindex="-1"
          aria-hidden="true"
          use:tooltip={`Show ${linked}: ${attached.map((a) => a.title || hostOf(a.url ?? "") || "page").join(", ")}`}
          on:click|stopPropagation={() => tab.sessionId && toggleGroup(tab.sessionId)}
        >
          {attached.length}
        </button>
      {/if}
      <button
        class="close"
        tabindex="-1"
        aria-hidden="true"
        use:tooltip={"Close tab"}
        on:click|stopPropagation={() => dispatch("close", { id: tab.id })}
      >
        <Icon name="close" size={12} />
      </button>
    </div>
    {/if}
  {/each}
</div>
<button class="new" use:tooltip={"New session (Ctrl+T)"} on:click={() => dispatch("newTab")}>
  <Icon name="plus" />
</button>

<style>
  .tabs {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space);
    min-width: 0;
    overflow-x: auto;
  }
  .tabs.none {
    display: none;
  }
  .tab {
    display: inline-flex;
    align-items: center;
    height: var(--h);
    max-width: 220px;
    flex: 0 1 auto;
    min-width: 96px;
    padding: 0 var(--space) 0 0;
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
    transition: background var(--dur) ease, color var(--dur) ease, transform var(--dur) ease;
  }
  .tab.dragging {
    position: relative;
    z-index: 2;
    background: var(--surface);
    border-color: transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    box-shadow: var(--shadow-float);
    cursor: grabbing;
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .tab:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  /* The open tab is the glass of what it opens onto: the session card's
     (no blur, like the card), and on Home the composer's (App.svelte adds
     the blur there). */
  .tab.active {
    background: var(--surface);
    border-color: var(--edge);
    color: var(--text);
  }
  .pick {
    flex: 1;
    align-self: stretch;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 2) 0 calc(var(--space) * 3);
  }
  .pick:focus-visible {
    outline: none;
  }
  .tab:has(> .pick:focus-visible) {
    outline: 2px solid color-mix(in srgb, var(--accent) 70%, transparent);
    outline-offset: 2px;
  }
  .kind {
    display: inline-flex;
    flex: none;
    color: var(--muted);
  }
  .kind img {
    width: 14px;
    height: 14px;
  }
  .dot {
    width: 7px;
    height: 7px;
    flex: none;
    border-radius: 50%;
    background: var(--warn);
  }
  .dot.done {
    background: var(--ok);
  }
  .dot.failed {
    background: var(--bad);
  }
  .spinner {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 1.6px solid color-mix(in srgb, var(--muted) 30%, transparent);
    border-top-color: var(--muted);
    animation: spin 0.8s linear infinite;
  }
  .tab.active .kind {
    color: var(--text);
  }

  .tab.sub {
    max-width: 168px;
    min-width: 80px;
  }
  /* Connected tabs sit in one shell, so they read as one thing.
     The shell has no inset, so its tabs sit flush with its outer curve
     and land at tab height like every lone tab. */
  .group {
    flex: 0 1 auto;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    padding: 0;
    background: var(--surface);
    border: none;
    /* The card edge, drawn inside so the shell stays at tab height. */
    box-shadow: none;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius-ctl);
  }
  .group .tab {
    height: var(--h);
    border-radius: var(--radius-ctl);
  }
  .group .tab.active {
    background: var(--selected);
    border-color: transparent;
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
  }
  .group .tab:hover:not(.active) {
    background: var(--hover);
  }
  .close.count {
    opacity: 1;
    width: auto;
    min-width: 18px;
    height: 18px;
    padding: 0 var(--space);
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    background: var(--surface);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    background-clip: border-box;
    font-size: var(--fs-xs);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .close.count.on {
    color: var(--text);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .close {
    width: 18px;
    height: 18px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
  }
  .close + .close {
    margin-left: var(--space);
  }
  .tab:hover .close,
  .tab.active .close {
    opacity: 1;
  }
  .close:hover {
    background: var(--selected);
    color: var(--text);
  }
  .new {
    width: var(--h);
    height: var(--h);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .new:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
