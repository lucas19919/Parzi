<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import { displayTitle, type Tab } from "./tabs";
  import { faviconUrl } from "./browserData";
  import { crossDragOver, overSideDrop, pressDrag, tabDragStarted, tabRelease, type PressDrag } from "./gestures";
  import { sessionMarks } from "./activity";
  import { tooltip } from "./tooltip";
  import { popover } from "./popover";

  export let tabs: Tab[] = [];
  export let activeTabId = "";
  export let threads: { id: string; model: string }[] = [];
  export let liveModel = "";
  export let paneOpen = false;
  export let canSwap = false;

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
    dockSide: { id: string };
    swap: { id: string };
    closeOthers: { id: string };
  }>();

  let menu: { id: string; left: number; top: number } | null = null;
  let menuEl: HTMLDivElement | null = null;

  const blankHome = (t: Tab) => t.kind === "session" && !t.sessionId && !t.filePath;
  const swappable = (t: Tab) =>
    (t.kind === "session" && (!!t.sessionId || !!t.filePath || !!t.doc)) ||
    t.kind === "page" ||
    (t.kind === "artifact" && !!t.doc) ||
    t.kind === "files" ||
    (t.kind === "terminal" && !!t.terminalId);

  function menuActions(t: Tab): { id: string; label: string }[] {
    const out: { id: string; label: string }[] = [];
    if (tabs.length > 1 && !blankHome(t)) out.push({ id: "dock", label: "Move to side pane" });
    if (canSwap && swappable(t)) out.push({ id: "swap", label: "Swap with side pane" });
    out.push({ id: "close", label: "Close" });
    if (tabs.length > 1) out.push({ id: "others", label: "Close other tabs" });
    return out;
  }

  function runMenu(action: string, id: string) {
    menu = null;
    if (action === "dock") dispatch("dockSide", { id });
    else if (action === "swap") dispatch("swap", { id });
    else if (action === "close") dispatch("close", { id });
    else if (action === "others") dispatch("closeOthers", { id });
  }

  function openMenu(e: MouseEvent, t: Tab) {
    const count = menuActions(t).length;
    const width = 200;
    const height = count * 24 + 10;
    menu = {
      id: t.id,
      left: Math.max(8, Math.min(e.clientX, window.innerWidth - width - 8)),
      top: Math.max(8, Math.min(e.clientY, window.innerHeight - height - 8)),
    };
    void tick().then(() => menuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus());
  }

  function onMenuKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = Array.from(menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []);
    if (!items.length) return;
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = (at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items[next]?.focus();
  }

  let strip: HTMLElement;
  let availW = 0;
  const els: Record<string, HTMLElement> = {};
  let broken = new Set<string>();
  let dragId = "";
  let dragX = 0;
  let order: string[] | null = null;
  let swallow = "";
  let overSide = false;

  onMount(() => {
    const host = strip?.parentElement;
    if (!host || typeof ResizeObserver === "undefined") return;
    const measure = () => (availW = Math.max(0, host.clientWidth - 116));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(host);
    return () => ro.disconnect();
  });

  let compact = false;
  let tight = false;
  $: shown = order ? order.map((id) => tabs.find((t) => t.id === id)).filter((t): t is Tab => !!t) : tabs;
  $: if (!dragId && availW > 0 && shown.length > 0) {
    const per = availW / shown.length;
    compact = compact ? per < 152 : per < 140;
    tight = tight ? per < 108 : per < 96;
  } else if (!dragId && shown.length === 0) {
    compact = false;
    tight = false;
  }
  $: markOf = (sessionId?: string | null) => (sessionId ? $sessionMarks[sessionId] : undefined);
  const MARK_WORDS: Record<string, string> = { waiting: "waiting for you", running: "working", done: "finished", failed: "failed" };
  $: markTitle = (title: string, sessionId?: string | null) => {
    const mark = markOf(sessionId);
    return mark ? `${title} · ${MARK_WORDS[mark]}` : title;
  };
  /** The dot after a session tab's title: it needs you, or its last run finished or failed and
   *  nobody has opened it since. Working shows as the spinner instead. */
  $: dotOf = (sessionId?: string | null) => {
    const mark = markOf(sessionId);
    return mark && mark !== "running" ? mark : "";
  };

  $: if (strip && activeTabId) void tick().then(() => strip?.querySelector('[aria-selected="true"]')?.closest(".tab")?.scrollIntoView({ block: "nearest", inline: "nearest" }));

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
    drag: (p, e) => {
      const sideRect = paneOpen ? (document.querySelector(".pane-strip")?.getBoundingClientRect() ?? null) : null;
      const next = overSideDrop(e.clientX, e.clientY, sideRect, window.innerWidth);
      overSide = next;
      crossDragOver.set(next ? "side" : null);
      if (next) {
        order = tabs.map((t) => t.id);
        dragX = 0;
      } else void follow(p, e.clientX);
    },
    release(p) {
      if (overSide) {
        reset();
        swallow = p.id;
        dispatch("dockSide", { id: p.id });
        return;
      }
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
    overSide = false;
    crossDragOver.set(null);
  }
</script>

<div class="tabs" class:none={!shown.length} class:compact class:tight class:drop-main={$crossDragOver === "main"} role="tablist" bind:this={strip}>
  {#each shown as tab (tab.id)}
    {@const provider = markById.get(tab.id) ?? ""}
    {@const busy = !!tab.loading || markOf(tab.sessionId) === "running"}
    <div
      bind:this={els[tab.id]}
      class="top-tab tab"
      class:active={tab.id === activeTabId}
      class:dragging={tab.id === dragId}
      style={tab.id === dragId ? `transform: translateX(${dragX}px)` : ""}
      use:pressDrag={drag(tab.id)}
      on:auxclick={(e) => onAux(e, tab.id)}
    >
      <div
        class="pick"
        role="tab"
        on:contextmenu|preventDefault={(e) => openMenu(e, tab)}
        tabindex="0"
        aria-selected={tab.id === activeTabId}
        title={tab.kind === "page" ? tab.url || tab.title : markTitle(tab.title, tab.sessionId)}
        on:click={() => onPick(tab.id)}
        on:keydown={(e) => onKey(e, tab.id)}
      >
            <span class="kind" class:is-busy={busy}>
              {#if tab.loading || markOf(tab.sessionId) === "running"}
                <span class="spinner" />
              {:else if tab.kind === "page" && tab.url && !broken.has(tab.url)}
                <img src={tab.favicon || faviconUrl(tab.url)} alt="" on:error={() => tab.url && (broken = new Set(broken).add(tab.url))} />
              {:else if tab.kind === "files"}
                <Icon name="folder" />
              {:else if tab.kind === "terminal"}
                <Icon name="terminal" />
              {:else if tab.kind === "session" && !tab.sessionId && tab.filePath}
                <Icon name="file" />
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
  {/each}
</div>
<button class="new" use:tooltip={"New session (Ctrl+T)"} on:click={() => dispatch("newTab")}>
  <Icon name="plus" />
</button>

{#if menu}
  {@const target = tabs.find((t) => t.id === menu?.id)}
  {@const items = target ? menuActions(target) : []}
  {#if target && items.length}
    <div
      class="ctx-menu menu-pop"
      bind:this={menuEl}
      style="left:{menu.left}px;top:{menu.top}px;"
      role="menu"
      tabindex="-1"
      aria-label="Tab menu"
      use:popover={{ anchor: null, close: () => (menu = null) }}
      on:keydown={onMenuKey}
    >
      {#each items as item (item.id)}
        <button class="ctx-item" class:danger={item.id === "close"} role="menuitem" on:click={() => runMenu(item.id, target.id)}>{item.label}</button>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .ctx-menu {
    position: fixed;
    z-index: var(--z-pop);
    width: auto;
    min-width: 180px;
    padding: var(--space);
    background: var(--surface-raised);
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    box-shadow: var(--shadow-float);
    display: flex;
    flex-direction: column;
    gap: 0;
  }
  .ctx-item {
    height: var(--h-sm);
    padding: 0 calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 400;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    text-align: left;
    cursor: pointer;
  }
  .ctx-item:hover {
    background: var(--hover);
  }
  .ctx-item.danger:hover {
    color: var(--bad);
  }
  .tabs {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  .tabs.none {
    display: none;
  }
  .tabs.drop-main {
    background: var(--mark);
    border-radius: var(--radius-ctl);
  }
  .tab {
    position: relative;
    max-width: 220px;
    flex: 0 1 auto;
    min-width: 72px;
    padding: 0;
    cursor: pointer;
    user-select: none;
  }
  .tabs.compact .tab {
    flex: 1 1 0;
    min-width: 68px;
    max-width: 180px;
  }
  .tab.dragging {
    position: relative;
    z-index: 2;
    cursor: grabbing;
  }

  /* The open tab is the glass of what it opens onto: the session card's (no blur, like the
     card), and on Home the composer's (App.svelte adds the blur there). */
  .pick {
    flex: 1;
    align-self: stretch;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 var(--h) 0 calc(var(--space) * 3);
  }
  .pick:focus-visible {
    outline: none;
  }
  .tab:has(> .pick:focus-visible) {
    outline: 2px solid var(--accent);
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
    background: var(--accent);
    transition: opacity var(--dur) ease;
  }
  .dot.done {
    background: var(--ok);
  }
  .dot.failed {
    background: var(--bad);
  }
  .tab.active .kind {
    color: var(--text);
  }

  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .close {
    position: absolute;
    right: var(--space);
    top: 50%;
    transform: translateY(-50%);
    width: 18px;
    height: 18px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: transparent;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur) ease, background var(--dur) ease, color var(--dur) ease;
  }
  .tab:hover .close,
  .tab.active .close {
    opacity: 1;
    pointer-events: auto;
  }
  .close:hover {
    background: var(--top);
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
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .new:hover {
    background: var(--hover);
    color: var(--text);
  }
  .tabs.compact .kind:not(.is-busy) {
    display: none;
  }
  .tabs.compact .pick {
    padding: 0 calc(var(--space) * 2);
    gap: var(--space);
  }
  .tabs.compact .tab:hover .title,
  .tabs.compact:not(.tight) .tab.active .title {
    -webkit-mask-image: linear-gradient(to right, currentColor calc(100% - 32px), transparent calc(100% - 16px));
    mask-image: linear-gradient(to right, currentColor calc(100% - 32px), transparent calc(100% - 16px));
  }
  .tabs.compact .tab:hover .close:hover,
  .tabs.compact .tab.active .close:hover {
    background: var(--top);
  }
  .tabs.compact .tab:hover .dot,
  .tabs.compact .tab.active .dot {
    opacity: 0;
  }
  .tabs.tight .tab.active:not(:hover) .close {
    opacity: 0;
    pointer-events: none;
  }
  .tabs.tight .tab.active:not(:hover) .dot {
    opacity: 1;
  }
</style>
