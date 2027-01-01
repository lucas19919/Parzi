<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { hasMark } from "./providerMarks";
  import type { IconName } from "./icons";
  import { faviconUrl } from "./browserData";
  import { leafName, type PaneItem } from "./sidePane";
  import type { Tab } from "./tabs";
  import { terminalsById } from "./terminals";
  import { crossDragOver, overMainDrop, pressDrag, tabDragStarted, type PressDrag } from "./gestures";
  import { sessionMarks } from "./activity";
  import { threadList } from "./sessionController";
  import { tooltip } from "./tooltip";
  import { popover } from "./popover";

  /** The side pane's tabs: its sessions, pages, files and New tabs, then + for a New tab. */
  export let items: PaneItem[] = [];
  export let active = "";
  export let pages: Tab[] = [];
  export let infoCount = 0;
  export let canSwap = false;

  const dispatch = createEventDispatcher<{
    pick: { id: string };
    close: { id: string };
    launcher: void;
    reorder: { id: string; to: number };
    moveToMain: { id: string };
    swap: { id: string };
    closeOthers: { id: string };
  }>();

  let menu: { id: string; left: number; top: number } | null = null;
  let menuEl: HTMLDivElement | null = null;

  function menuActions(item: PaneItem): { id: string; label: string }[] {
    const out: { id: string; label: string }[] = [];
    if (item.kind !== "new" && item.kind !== "info") out.push({ id: "main", label: "Move to main" });
    if (canSwap && item.kind !== "new" && item.kind !== "plan" && item.kind !== "agent" && item.kind !== "info") out.push({ id: "swap", label: "Swap with main" });
    out.push({ id: "close", label: "Close" });
    if (items.length > 1) out.push({ id: "others", label: "Close other tabs" });
    return out;
  }

  function runMenu(action: string, id: string) {
    menu = null;
    if (action === "main") dispatch("moveToMain", { id });
    else if (action === "swap") dispatch("swap", { id });
    else if (action === "close") dispatch("close", { id });
    else if (action === "others") dispatch("closeOthers", { id });
  }

  function openMenu(e: MouseEvent, item: PaneItem) {
    const count = menuActions(item).length;
    const width = 200;
    const height = count * 24 + 10;
    menu = {
      id: item.id,
      left: Math.max(8, Math.min(e.clientX, window.innerWidth - width - 8)),
      top: Math.max(8, Math.min(e.clientY, window.innerHeight - height - 8)),
    };
    void tick().then(() => menuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus());
  }

  function onMenuKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const list = Array.from(menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []);
    if (!list.length) return;
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    const next = (at + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length;
    list[next]?.focus();
  }

  $: pageOf = (id: string) => pages.find((t) => t.id === id);
  $: metaById = new Map($threadList.map((t) => [t.id, t]));
  function titleOf(item: PaneItem): string {
    if (item.kind === "session") return (item.session && metaById.get(item.session)?.title) || item.title || "Session";
    if (item.kind === "files") return "Files";
    if (item.kind === "plan") return "Plan";
    if (item.kind === "info") return "Session";
    if (item.kind === "chat") return (item.session && metaById.get(item.session)?.title) || item.title || "Side chat";
    if (item.kind === "agent") return item.title || "Subagent";
    if (item.kind === "terminal") return item.title || "Terminal";
    if (item.kind === "new") return "New tab";
    if (item.kind === "file") return leafName(item.path ?? "");
    return pageOf(item.id)?.title || "New page";
  }
  function iconOf(item: PaneItem): IconName {
    return item.kind === "session" ? "chat" : item.kind === "files" ? "folder" : item.kind === "file" ? "file" : item.kind === "plan" ? "plan" : item.kind === "info" ? "panel" : item.kind === "chat" ? "chat" : item.kind === "agent" ? "bot" : item.kind === "terminal" ? "terminal" : "globe";
  }
  const MARK_WORDS: Record<string, string> = { waiting: "waiting for you", running: "working", done: "finished", failed: "failed" };
  let broken = new Set<string>();

  let els: Record<string, HTMLElement> = {};
  let dragId = "";
  let order: string[] | null = null;
  let overMain = false;
  let swallow = "";
  $: shown = order ? order.map((id) => items.find((i) => i.id === id)).filter((i): i is PaneItem => !!i) : items;

  function onPick(id: string) {
    if (swallow === id) {
      swallow = "";
      return;
    }
    dispatch("pick", { id });
  }

  type Press = { id: string; x: number; y: number };
  const drag = (id: string): PressDrag<Press> => ({
    press(e) {
      swallow = "";
      if ((e.target as HTMLElement).closest(".x")) return null;
      return { id, x: e.clientX, y: e.clientY };
    },
    starts: (p, e) => tabDragStarted(p.x, p.y, e.clientX, e.clientY),
    start(p) {
      dragId = p.id;
      order = items.map((i) => i.id);
    },
    drag(p, e) {
      const mainRect = document.querySelector(".tabs")?.getBoundingClientRect() ?? null;
      const nextOver = overMainDrop(e.clientX, e.clientY, mainRect);
      overMain = nextOver;
      crossDragOver.set(nextOver ? "main" : null);
      if (nextOver) {
        order = items.map((i) => i.id);
        return;
      }
      const parent = els[p.id]?.parentElement;
      const others = [...(parent?.querySelectorAll<HTMLElement>(":scope > .tab") ?? [])]
        .filter((el) => el.dataset.paneItem && el.dataset.paneItem !== p.id)
        .map((el) => {
          const r = el.getBoundingClientRect();
          return { id: el.dataset.paneItem!, mid: r.left + r.width / 2 };
        });
      const to = others.filter((o) => e.clientX > o.mid).length;
      const next = [...others.slice(0, to).map((o) => o.id), p.id, ...others.slice(to).map((o) => o.id)];
      if (next.join() !== order?.join()) order = next;
    },
    release(p) {
      const nextOrder = order;
      const from = items.findIndex((i) => i.id === p.id);
      const to = nextOrder ? nextOrder.indexOf(p.id) : from;
      const toMain = overMain;
      reset();
      if (toMain) {
        swallow = p.id;
        dispatch("moveToMain", { id: p.id });
      } else if (to >= 0 && from >= 0 && to !== from) {
        swallow = p.id;
        dispatch("reorder", { id: p.id, to });
      }
    },
    cancel() {
      reset();
      swallow = "";
    },
  });

  function reset() {
    dragId = "";
    order = null;
    overMain = false;
    crossDragOver.set(null);
  }
  let addBtn: HTMLButtonElement;
  let availW = 0;
  let compact = false;
  let tight = false;
  function measureAvail() {
    const strip = addBtn?.parentElement;
    if (!strip) return;
    const info = strip.querySelector<HTMLElement>(".info");
    availW = Math.max(0, strip.clientWidth - (info?.offsetWidth ?? 0) - 36);
  }
  onMount(() => {
    const strip = addBtn?.parentElement;
    if (!strip || typeof ResizeObserver === "undefined") return;
    measureAvail();
    const ro = new ResizeObserver(measureAvail);
    ro.observe(strip);
    const mo = new MutationObserver(measureAvail);
    mo.observe(strip, { childList: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  });
  $: if (!dragId && availW > 0 && shown.length > 0) {
    const per = availW / shown.length;
    compact = compact ? per < 148 : per < 136;
    tight = tight ? per < 108 : per < 96;
  } else if (!dragId && shown.length === 0) {
    compact = false;
    tight = false;
  }
</script>

{#each shown as item (item.id)}
  {@const t = item.kind === "browser" ? pageOf(item.id) : undefined}
  {@const term = item.terminal ? $terminalsById[item.terminal] : undefined}
  {@const meta = item.session ? metaById.get(item.session) : undefined}
  {@const provider = meta?.model?.split("/")[0] || ""}
  {@const mark = item.session ? $sessionMarks[item.session] : undefined}
  {@const isSession = item.kind === "session" || (item.kind === "chat" && !!item.session)}
  {@const busy = !!term?.waiting || !!t?.loading || mark === "running" || !!(term?.running && term.kind !== "shell")}
  <div
    bind:this={els[item.id]}
    data-pane-item={item.id}
    class="top-tab tab"
    class:compact
    class:tight
    class:active={item.id === active}
    class:dragging={item.id === dragId}
    use:pressDrag={drag(item.id)}
    on:auxclick={(e) => e.button === 1 && dispatch("close", { id: item.id })}
  >
    <button class="pick" role="tab" aria-selected={item.id === active} title={t?.url || item.path || (mark ? `${titleOf(item)} · ${MARK_WORDS[mark]}` : titleOf(item))} on:click={() => onPick(item.id)} on:contextmenu|preventDefault={(e) => openMenu(e, item)}>
      <!-- A New tab is only its words: it is not anything yet. -->
      {#if item.kind !== "new"}
      <span class="kind" class:is-busy={busy}>
        {#if term?.waiting}
          <span class="asks" role="img" aria-label="Waiting for you" />
        {:else if t?.loading || mark === "running" || (term?.running && term.kind !== "shell")}
          <span class="spinner" />
        {:else if isSession && provider && hasMark(provider)}
          <ProviderLogo {provider} size={14} mono />
        {:else if t?.url && !broken.has(t.url)}
          <img src={t.favicon || faviconUrl(t.url)} alt="" on:error={() => t?.url && (broken = new Set(broken).add(t.url))} />
        {:else}
          <Icon name={iconOf(item)} />
        {/if}
      </span>
      {/if}
      <span class="title">{titleOf(item)}</span>
      {#if mark && mark !== "running"}<span class="dot {mark}" aria-hidden="true" />{:else if item.kind === "info" && infoCount > 0 && item.id !== active}<span class="dot" aria-hidden="true" />{/if}
    </button>
    <button class="x" tabindex="-1" aria-label="Close {titleOf(item)}" on:click={() => dispatch("close", { id: item.id })}>
      <Icon name="close" size={12} />
    </button>
  </div>
{/each}
<button class="add" bind:this={addBtn} aria-label="New" use:tooltip={"New tab (Ctrl+B)"} on:click={() => dispatch("launcher")}>
  <Icon name="plus" />
</button>

{#if menu}
  {@const target = items.find((i) => i.id === menu?.id)}
  {@const actions = target ? menuActions(target) : []}
  {#if target && actions.length}
    <div
      class="ctx-menu menu-pop"
      bind:this={menuEl}
      style="left:{menu.left}px;top:{menu.top}px;"
      role="menu"
      tabindex="-1"
      aria-label="Side pane tab menu"
      use:popover={{ anchor: null, close: () => (menu = null) }}
      on:keydown={onMenuKey}
    >
      {#each actions as action (action.id)}
        <button class="ctx-item" class:danger={action.id === "close"} role="menuitem" on:click={() => runMenu(action.id, target.id)}>{action.label}</button>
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
  .tab {
    position: relative;
    flex: 0 1 auto;
    min-width: 72px;
    max-width: 220px;
    padding: 0;
  }
  .tab.compact {
    flex: 1 1 0;
    min-width: 68px;
    max-width: 180px;
  }
  .tab.dragging {
    cursor: grabbing;
  }
  /* The open tab is glass like the cards, as in the session tabs. */
  .pick {
    flex: 1;
    min-width: 0;
    align-self: stretch;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 var(--h) 0 calc(var(--space) * 3);
    background: none;
    border-radius: var(--radius-ctl);
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .kind {
    flex: none;
    display: inline-flex;
    color: var(--muted);
  }
  .tab.active .kind {
    color: var(--text);
  }
  .kind img {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-sm);
  }
  .asks {
    width: 7px;
    height: 7px;
    margin: 0 var(--space);
    border-radius: 50%;
    background: var(--accent);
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
  .title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x,
  .add {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .x {
    position: absolute;
    right: var(--space);
    top: 50%;
    transform: translateY(-50%);
    width: 18px;
    height: 18px;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur) ease, background var(--dur) ease, color var(--dur) ease;
  }
  .add {
    width: var(--h);
    height: var(--h);
    border-radius: var(--radius-ctl);
  }
  .tab:hover .x,
  .tab.active .x {
    opacity: 1;
    pointer-events: auto;
  }
  .x:hover {
    background: var(--top);
    color: var(--text);
  }
  .add:hover {
    background: var(--hover);
    color: var(--text);
  }
  .tab.compact .kind:not(.is-busy) {
    display: none;
  }
  .tab.compact .pick {
    padding: 0 calc(var(--space) * 2);
    gap: var(--space);
  }
  .tab.compact:hover .title,
  .tab.compact:not(.tight).active .title {
    -webkit-mask-image: linear-gradient(to right, currentColor calc(100% - 32px), transparent calc(100% - 16px));
    mask-image: linear-gradient(to right, currentColor calc(100% - 32px), transparent calc(100% - 16px));
  }
  .tab.compact:hover .x:hover,
  .tab.compact.active .x:hover {
    background: var(--top);
  }
  .tab.compact:hover .dot,
  .tab.compact.active .dot {
    opacity: 0;
  }
  .tab.tight.active:not(:hover) .x {
    opacity: 0;
    pointer-events: none;
  }
  .tab.tight.active:not(:hover) .dot {
    opacity: 1;
  }
</style>
