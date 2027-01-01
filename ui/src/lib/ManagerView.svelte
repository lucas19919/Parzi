<script lang="ts">
  import { createEventDispatcher, onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import Page from "./Page.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { activity, sessionMarks } from "./activity";
  import { sessionWaits, waitsOf } from "./waits";
  import { brain, type Project, type SessionMeta } from "./api";
  import { stepIntent } from "./intentLabel";
  import { hasMark } from "./providerMarks";
  import { nameOf } from "./providerRows";
  import { folderName } from "./tabs";
  import { byDay, formatTime } from "./time";
  import { tooltip } from "./tooltip";

  /** Sessions, by the questions a person brings here: what needs me, what is working, and where
   *  is the one from earlier. Type to find, arrows and Enter to open. */
  export let threads: SessionMeta[] = [];

  const dispatch = createEventDispatcher<{
    openSession: { id: string };
    deleteSession: { id: string };
    pinSession: { id: string; pinned: boolean };
    newSession: void;
  }>();

  let query = "";
  let field: HTMLInputElement | null = null;
  let list: HTMLElement | null = null;
  let only: string | null = null;
  let projects: Project[] = [];
  let pick = 0;

  onMount(() => {
    field?.focus({ preventScroll: true });
    brain
      .projects()
      .then((p) => (projects = p ?? []))
      .catch(() => {});
  });

  type Mark = "waiting" | "running" | "";
  const ownMark = (s: SessionMeta, marks: Record<string, string>): Mark =>
    marks[s.id] === "waiting" ? "waiting" : marks[s.id] === "running" || s.status === "active" ? "running" : "";

  // Helpers (subagents) live under the session that started them; their work marks that session.
  // One whose parent is gone stays visible.
  $: byId = new Map(threads.map((t) => [t.id, t]));
  $: tops = threads.filter((t) => t.status !== "draft" && (!t.parent_id || !byId.has(t.parent_id)));
  $: topOf = (t: SessionMeta): SessionMeta => {
    const seen = new Set<string>();
    let cur = t;
    while (cur.parent_id && byId.has(cur.parent_id) && !seen.has(cur.id)) {
      seen.add(cur.id);
      cur = byId.get(cur.parent_id) as SessionMeta;
    }
    return cur;
  };
  $: marks = (() => {
    const m = new Map<string, Mark>();
    for (const t of threads) {
      const own = ownMark(t, $sessionMarks);
      if (!own) continue;
      const top = topOf(t).id;
      // A helper's work marks the session above it.
      if (own === "waiting" || !m.get(top)) m.set(top, own);
    }
    return m;
  })();
  /** What a working session is doing now: its newest tool call, its own or a helper's. */
  $: doing = (() => {
    const m = new Map<string, { label: string; at: number }>();
    for (const [id, a] of $activity) {
      const t = byId.get(id);
      if (!t) continue;
      const top = topOf(t).id;
      if ((m.get(top)?.at ?? 0) < a.at) m.set(top, a);
    }
    return m;
  })();

  const projectOf = (t: SessionMeta): string =>
    (t.project && projects.find((x) => x.slug === t.project)?.title) || "";
  const placeOf = (t: SessionMeta): string => {
    const p = projectOf(t);
    if (p) return p;
    const leaf = folderName(t.cwd ?? "");
    return leaf && !/scratch/i.test(t.cwd ?? "") ? leaf : "";
  };
  const agentOf = (t: SessionMeta) => t.model.split("/")[0] ?? "";

  $: places = (() => {
    const m = new Map<string, number>();
    for (const t of tops) {
      const p = projectOf(t);
      if (p) m.set(p, (m.get(p) ?? 0) + 1);
    }
    return [...m].sort((a, b) => b[1] - a[1]);
  })();

  $: q = query.trim().toLowerCase();
  let expanded = new Set<string>();

  $: childrenOf = (() => {
    const m = new Map<string, SessionMeta[]>();
    for (const t of threads) {
      if (t.status === "draft" || !t.parent_id || !byId.has(t.parent_id)) continue;
      const rootId = topOf(t).id;
      if (rootId === t.id) continue;
      const list = m.get(rootId) ?? [];
      list.push(t);
      m.set(rootId, list);
    }
    for (const list of m.values()) list.sort((a, b) => (Date.parse(b.updated) || 0) - (Date.parse(a.updated) || 0));
    return m;
  })();

  const matchesQ = (t: SessionMeta, needle: string): boolean =>
    !needle || t.title.toLowerCase().includes(needle) || placeOf(t).toLowerCase().includes(needle) || (t.cwd ?? "").toLowerCase().includes(needle);

  $: kidsView = (parentId: string): { open: boolean; all: SessionMeta[]; vis: SessionMeta[] } => {
    const all = childrenOf.get(parentId) ?? [];
    const matching = q ? all.filter((k) => matchesQ(k, q)) : all;
    const auto = q ? matching.length > 0 : false;
    const open = expanded.has(parentId) || auto;
    return { open, all, vis: open ? (q && auto ? matching : all) : [] };
  };

  function toggleKids(parentId: string) {
    const next = new Set(expanded);
    if (next.has(parentId)) next.delete(parentId);
    else next.add(parentId);
    expanded = next;
  }

  $: shown = tops
    .filter((t) => !only || projectOf(t) === only)
    .filter((t) => !q || matchesQ(t, q) || (childrenOf.get(t.id) ?? []).some((k) => matchesQ(k, q)))
    .map((t) => ({ ...t, at: Date.parse(t.updated) || 0, mark: marks.get(t.id) ?? ("" as Mark) }))
    .sort((a, b) => b.at - a.at);
  // Pinned sessions stay together at the top, whatever they are doing:
  // their row still shows when one works or waits.
  $: loose = shown.filter((t) => !t.pinned);
  $: groups = [
    { label: "Pinned", items: shown.filter((t) => t.pinned) },
    { label: "Needs you", items: loose.filter((t) => t.mark === "waiting") },
    { label: "Working", items: loose.filter((t) => t.mark === "running") },
    ...byDay(loose.filter((t) => !t.mark)),
  ].filter((g) => g.items.length);
  $: flatIds = groups.flatMap((g) => g.items.flatMap((s) => [s.id, ...kidsView(s.id).vis.map((k) => k.id)]));
  $: if (pick >= flatIds.length) pick = Math.max(0, flatIds.length - 1);
  // A new search starts at the top.
  $: q, only, (pick = 0);

  /** Only show live detail when it adds information beyond the section label. */
  function detailOf(t: (typeof shown)[number]): string {
    if (t.mark === "running") {
      const raw = doing.get(t.id)?.label ?? "";
      return raw ? stepIntent(raw, true) : "";
    }
    const first = waitsOf($sessionWaits, t.id)[0];
    return first && !t.mark ? `Waiting for ${first.label}` : "";
  }

  function progressOf(t: (typeof shown)[number]): string {
    const steps = t.plan?.items ?? [];
    const left = steps.some((i) => i.state !== "done");
    return steps.length && left ? `${steps.filter((i) => i.state === "done").length}/${steps.length}` : "";
  }

  function whenOf(t: (typeof shown)[number]): string {
    if (t.mark === "waiting" || t.mark === "running") return "";
    return Date.now() - t.at < 86_400_000 * 2 ? formatTime(t.at) : new Date(t.at).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }

  async function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      pick = Math.max(0, Math.min(flatIds.length - 1, pick + (e.key === "ArrowDown" ? 1 : -1)));
      await tick();
      list?.querySelector(".sess.on")?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "ArrowRight" && flatIds[pick] && childrenOf.get(flatIds[pick])?.length) {
      e.preventDefault();
      if (!expanded.has(flatIds[pick])) toggleKids(flatIds[pick]);
    } else if (e.key === "ArrowLeft" && flatIds[pick] && expanded.has(flatIds[pick])) {
      e.preventDefault();
      toggleKids(flatIds[pick]);
    } else if (e.key === "Enter" && flatIds[pick]) {
      e.preventDefault();
      dispatch("openSession", { id: flatIds[pick] });
    }
  }
</script>

<Page>
  <div slot="bar" class="page-tabs"><span class="page-title">Sessions</span></div>

  <div class="head-bar">
    <div class="page-search">
      <Icon name="search" />
      <input
        bind:this={field}
        bind:value={query}
        on:keydown={onKey}
        placeholder="Find a session"
        aria-label="Find a session"
        spellcheck="false"
      />
      {#if query}
        <button class="clear-q" aria-label="Clear search" on:click={() => { query = ""; field?.focus(); }}>
          <Icon name="close" size={12} />
        </button>
      {/if}
    </div>
    <button class="new-btn" use:tooltip={"New session (Ctrl+T)"} on:click={() => dispatch("newSession")}>
      <Icon name="plus" />
      <span>New</span>
    </button>
  </div>

  {#if places.length > 1}
    <div class="filters" role="group" aria-label="Project">
      <button class="filter" class:on={!only} aria-pressed={!only} on:click={() => (only = null)}>All</button>
      {#each places as [p, n] (p)}
        <button class="filter" class:on={only === p} aria-pressed={only === p} on:click={() => (only = only === p ? null : p)}>
          <span>{p}</span><span class="n">{n}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="groups" bind:this={list}>
    {#each groups as g (g.label)}
      <section class="group">
        <div class="group-head">
          <span class="t-group">{g.label}</span>
          {#if g.label === "Needs you" || g.label === "Working"}
            <span class="count">{g.items.length}</span>
          {/if}
        </div>
        <div class="items">
          {#each g.items as s (s.id)}
            {@const agent = agentOf(s)}
            {@const detail = detailOf(s)}
            {@const prog = progressOf(s)}
            {@const place = !only ? placeOf(s) : ""}
            {@const when = whenOf(s)}
            {@const kv = kidsView(s.id)}
            <div class="sess" class:on={flatIds[pick] === s.id}>
              <div class="row-wrap">
                <button
                  class="row-main"
                  title={s.title}
                  on:click={() => dispatch("openSession", { id: s.id })}
                  on:mouseenter={() => (pick = flatIds.indexOf(s.id))}
                >
                  <span class="lead" use:tooltip={nameOf(agent)}>
                    {#if s.mark === "running"}
                      <span class="spinner" aria-label="Working" role="img" />
                    {:else if s.mark === "waiting"}
                      <span class="wait-dot" aria-label="Waiting for you" role="img" />
                    {:else if hasMark(agent)}
                      <ProviderLogo provider={agent} size={14} mono />
                    {:else}
                      <Icon name="chat" />
                    {/if}
                  </span>
                  <span class="name">{s.title || "Untitled session"}</span>
                  {#if detail}
                    <span class="detail">{detail}</span>
                  {/if}
                  <span class="meta">
                    {#if prog}<span class="prog">{prog}</span>{/if}
                    {#if place}<span class="place">{place}</span>{/if}
                    {#if when}<span class="when">{when}</span>{/if}
                  </span>
                </button>
                <span class="acts">
                  <button
                    class="icon-btn act pin"
                    class:on={s.pinned}
                    use:tooltip={s.pinned ? "Unpin" : "Pin to top"}
                    aria-label={`${s.pinned ? "Unpin" : "Pin"} ${s.title || "session"}`}
                    aria-pressed={s.pinned}
                    on:click={() => dispatch("pinSession", { id: s.id, pinned: !s.pinned })}
                  >
                    <Icon name="pin" size={12} />
                  </button>
                  <button
                    class="icon-btn act x"
                    use:tooltip={"Delete session"}
                    aria-label={`Delete ${s.title || "session"}`}
                    on:click={() => dispatch("deleteSession", { id: s.id })}
                  >
                    <Icon name="trash" size={12} />
                  </button>
                </span>
              </div>
              {#if kv.all.length}
                <button
                  class="kids-btn"
                  aria-expanded={kv.open}
                  aria-label={`${kv.open ? "Collapse" : "Expand"} ${kv.all.length} helper${kv.all.length === 1 ? "" : "s"} for ${s.title || "session"}`}
                  on:click={() => toggleKids(s.id)}
                >
                  <Icon name={kv.open ? "chevDown" : "chevRight"} size={12} />
                  <span>{kv.all.length} {kv.all.length === 1 ? "helper" : "helpers"}</span>
                </button>
              {/if}
            </div>
            {#if kv.vis.length}
              <div class="kids-list">
                {#each kv.vis as kid (kid.id)}
                  {@const ka = agentOf(kid)}
                  {@const krow = { ...kid, at: Date.parse(kid.updated) || 0, mark: ownMark(kid, $sessionMarks) }}
                  {@const kdetail = detailOf(krow)}
                  <div class="sess child" class:on={flatIds[pick] === kid.id}>
                    <div class="row-wrap">
                      <button
                        class="row-main child-row"
                        title={kid.title}
                        on:click={() => dispatch("openSession", { id: kid.id })}
                        on:mouseenter={() => (pick = flatIds.indexOf(kid.id))}
                      >
                        <span class="lead" use:tooltip={nameOf(ka)}>
                          {#if krow.mark === "running"}
                            <span class="spinner" aria-label="Working" role="img" />
                          {:else if krow.mark === "waiting"}
                            <span class="wait-dot" aria-label="Waiting for you" role="img" />
                          {:else if hasMark(ka)}
                            <ProviderLogo provider={ka} size={14} mono />
                          {:else}
                            <Icon name="bot" size={12} />
                          {/if}
                        </span>
                        <span class="name">{kid.title || "Untitled session"}</span>
                        {#if kdetail}<span class="detail">{kdetail}</span>{/if}
                        <span class="meta"><span class="when">{whenOf(krow)}</span></span>
                      </button>
                      <span class="acts">
                        <button
                          class="icon-btn act x"
                          use:tooltip={"Delete session"}
                          aria-label={`Delete ${kid.title || "helper"}`}
                          on:click={() => dispatch("deleteSession", { id: kid.id })}
                        >
                          <Icon name="trash" size={12} />
                        </button>
                      </span>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </section>
    {:else}
      <p class="empty t-hint">{q || only ? "Nothing matches." : "No sessions yet."}</p>
    {/each}
  </div>
</Page>

<style>
  .head-bar {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
  }
  .page-search {
    flex: 1;
    height: var(--h-row);
    background: var(--top);
  }
  .clear-q {
    width: 20px;
    height: 20px;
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
  .clear-q:hover {
    background: var(--hover);
    color: var(--text);
  }
  .new-btn {
    flex: none;
    height: var(--h-row);
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    background: var(--top);
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .new-btn:hover {
    background: var(--press);
  }
  .new-btn:active {
    transform: scale(0.97);
    transition-duration: var(--dur-fast);
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space);
    margin-top: calc(var(--space) * -3);
  }
  .filter {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h-sm);
    padding: 0 calc(var(--space) * 3);
    background: transparent;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .filter:hover {
    color: var(--text);
    background: var(--hover);
  }
  .filter.on {
    background: var(--top);
    color: var(--text);
  }
  .n {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .groups {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 6);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
  }
  .count {
    font-size: var(--fs-xs);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .items {
    display: flex;
    flex-direction: column;
    gap: var(--space);
  }
  .sess {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-ctl);
    transition: background var(--dur) ease;
  }
  .sess:hover,
  .sess.on {
    background: var(--hover);
  }
  .row-wrap {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
  }
  .kids-btn {
    flex: none;
    height: var(--h-sm);
    margin-right: var(--space);
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    padding: 0 calc(var(--space) * 2);
    border-radius: var(--radius-ctl);
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .kids-btn:hover {
    background: var(--hover);
    color: var(--text);
  }
  .kids-list {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    margin-left: calc(var(--space) * 6);
    padding-left: calc(var(--space) * 3);
    border-left: 1px solid var(--edge);
  }
  .sess.child .child-row {
    height: var(--h-sm);
  }
  .sess.child .name {
    font-size: var(--fs-sm);
    font-weight: 400;
  }
  .row-main {
    flex: 1;
    min-width: 0;
    height: var(--h-row);
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    padding: 0 calc(var(--space) * 3);
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .lead {
    flex: none;
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  .sess:hover .lead,
  .sess.on .lead {
    color: var(--text);
  }
  .wait-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .name {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-md);
    font-weight: 500;
    color: var(--text);
  }
  .detail {
    flex: 1 2 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .meta {
    margin-left: auto;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    transition: opacity var(--dur) ease;
  }
  .prog {
    color: var(--muted);
  }
  .place {
    color: var(--muted);
  }
  .when {
    color: var(--muted);
    min-width: 6ch;
    text-align: right;
  }
  /* Pin and delete take the meta's place on hover. */
  .acts {
    position: absolute;
    right: var(--space);
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur) ease;
  }
  .act {
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .row-wrap:hover .meta,
  .row-wrap:focus-within .meta {
    opacity: 0;
  }
  .row-wrap:hover .acts,
  .row-wrap:focus-within .acts {
    opacity: 1;
    pointer-events: auto;
  }
  .pin.on {
    color: var(--text);
  }
  .pin:hover:not(:disabled) {
    background: var(--top);
    color: var(--text);
  }
  .x:hover:not(:disabled) {
    background: var(--top);
    color: var(--bad);
  }
  .empty {
    margin: 0;
    padding: calc(var(--space) * 8) calc(var(--space) * 4);
    text-align: center;
  }
</style>
