<script lang="ts">
  import { createEventDispatcher, onDestroy, onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { activity, sessionMarks } from "./activity";
  import type { SessionMeta } from "./api";
  import { duration, elapsed } from "./format";
  import { stepIntent } from "./intentLabel";
  import { hasMark } from "./providerMarks";
  import { chipOf, shownOf } from "./providerRows";
  import { board } from "./providerStore";
  import { threadList } from "./sessionController";
  import { sessionTone, type Tone } from "./sessionTone";
  import type { Block } from "./timeline";
  import { gist } from "./timeline";
  import { tooltip } from "./tooltip";

  type DelegateBlock = Extract<Block, { kind: "delegate" }>;

  export let block: DelegateBlock;
  export let streaming = false;

  const dispatch = createEventDispatcher<{
    peek: { sessionId?: string; callId: string; title: string };
  }>();

  let expanded = false;
  let now = Date.now();
  let timer: ReturnType<typeof setInterval> | undefined;

  $: sessionId = block.sessionId ?? "";
  $: meta = $threadList.find((t: SessionMeta) => t.id === sessionId);
  $: marks = $sessionMarks;
  $: mark = sessionId ? marks[sessionId] : undefined;
  $: runningIds = new Set(Object.keys(marks).filter((id) => marks[id] === "running"));
  $: waitingIds = new Set(Object.keys(marks).filter((id) => marks[id] === "waiting"));
  $: tone = toneOf(meta, mark, runningIds, waitingIds, block, streaming);
  $: live = tone === "live";
  $: need = tone === "need";
  $: rawStep = sessionId ? $activity.get(sessionId)?.label : "";
  $: stepText = need ? "Waiting for you" : rawStep ? stepIntent(rawStep, live) : block.prompt ? gist(block.prompt, 96) : live ? "Working…" : "";
  $: planItems = meta?.plan?.items ?? [];
  $: planDone = planItems.filter((p) => p.state === "done").length;
  $: planTotal = planItems.length;
  $: planPct = planTotal ? Math.round((planDone / planTotal) * 100) : 0;
  $: rawModel = block.model || meta?.model || "";
  $: modelShown = rawModel ? shownOf(rawModel, $board) : null;
  $: modelChip = modelShown ? chipOf(modelShown.name) : null;
  $: summary = (block.answer || meta?.last_run?.summary || "").trim();
  $: preview = summary || block.prompt;
  $: timeText = timeLabel(block, meta, live, now);

  function toneOf(m: SessionMeta | undefined, mk: string | undefined, run: Set<string>, wait: Set<string>, b: DelegateBlock, active: boolean): Tone {
    if (mk === "waiting") return "need";
    if (mk === "running") return "live";
    if (mk === "failed") return "bad";
    if (m) return sessionTone(m, run, wait);
    if (b.running && active) return "live";
    return b.ok === false ? "bad" : b.ok === true ? "ok" : "idle";
  }

  function timeLabel(b: DelegateBlock, m: SessionMeta | undefined, isLive: boolean, atNow: number): string {
    if (isLive && b.at) return elapsed(Math.max(0, atNow - b.at * 1000));
    const ms = m?.last_run?.ms || (!b.running || !isLive ? b.ms ?? 0 : 0);
    return ms > 0 ? duration(ms) : "";
  }

  function openPeek() {
    dispatch("peek", {
      ...(sessionId ? { sessionId } : {}),
      callId: block.callId,
      title: meta?.title || block.title,
    });
  }

  onMount(() => {
    timer = setInterval(() => {
      if (!document.hidden && live) now = Date.now();
    }, 1000);
  });
  onDestroy(() => {
    if (timer) clearInterval(timer);
  });
</script>

<div class="helper" class:need>
  <div class="top">
    <button class="lead" aria-expanded={expanded} on:click={() => (expanded = !expanded)}>
      <span class="status" class:ok={tone === "ok"} class:bad={tone === "bad"} class:want={need}>
        {#if live}
          <span class="spinner" aria-hidden="true"></span>
        {:else if need}
          <Icon name="alert" size={12} />
        {:else if tone === "ok"}
          <Icon name="check" size={12} />
        {:else if tone === "bad"}
          <Icon name="close" size={12} />
        {:else}
          <Icon name="bot" size={12} />
        {/if}
      </span>
      <span class="title truncate" use:tooltip={block.title}>{meta?.title || block.title}</span>
      {#if block.role}<span class="role">{block.role}</span>{/if}
      {#if modelShown && modelChip}
        <span class="model-chip" use:tooltip={modelShown.name}>
          {#if hasMark(modelShown.provider)}<ProviderLogo provider={modelShown.provider} size={14} mono />{/if}
          <span class="truncate">{modelChip.title}</span>
          {#if modelChip.version}<span class="ver">{modelChip.version}</span>{/if}
        </span>
      {/if}
      {#if timeText}<span class="time">{timeText}</span>{/if}
    </button>
    <div class="actions">
      <button class="mini-btn chev" class:open={expanded} aria-label={expanded ? "Collapse helper details" : "Expand helper details"} aria-expanded={expanded} on:click={() => (expanded = !expanded)}>
        <Icon name="chevDown" size={12} />
      </button>
      <button class="btn sm peek" on:click={openPeek} use:tooltip={need ? "Respond to this helper in the side pane" : "Peek in the side pane"}>
        {need ? "Respond" : "Peek"}
      </button>
    </div>
  </div>

  {#if live || need || planTotal}
    <div class="subline">
      {#if stepText && (live || need)}
        <span class="step truncate" class:shine={live} class:wait={need}>{stepText}</span>
      {/if}
      {#if planTotal}
        <div class="progress" aria-label={`Plan progress: ${planDone} of ${planTotal} done`}>
          <div class="track"><div class="bar" style:width={`${planPct}%`}></div></div>
          <span class="count">{planDone}/{planTotal}</span>
        </div>
      {/if}
    </div>
  {/if}

  {#if expanded}
    <div class="detail">
      {#if planTotal}
        <ul class="plan-list">
          {#each planItems as p (p.title)}
            <li class:done={p.state === "done"} class:active={p.state === "active"}>
              <span class="pmark">
                {#if p.state === "done"}
                  <Icon name="check" size={12} />
                {:else}
                  <span class="pdot" class:live={p.state === "active"}></span>
                {/if}
              </span>
              <span class="ptext">{p.title}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if preview}
        <p class="preview">{preview}</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .helper {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    width: 100%;
    min-width: 0;
    padding: calc(var(--space) * 3) var(--inset);
    background: var(--top);
    border-radius: var(--radius);
  }
  .top,
  .lead,
  .actions {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .top {
    gap: calc(var(--space) * 2);
  }
  .lead {
    flex: 1;
    gap: calc(var(--space) * 2);
    padding: 0;
    background: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .status {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    color: var(--muted);
  }
  .status.ok {
    color: var(--ok);
  }
  .status.bad {
    color: var(--bad);
  }
  .status.want {
    color: var(--accent);
  }
  .title {
    flex: 0 1 auto;
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .role,
  .model-chip {
    flex: none;
    max-width: 160px;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .model-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    min-width: 0;
  }
  .model-chip .ver {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .time {
    flex: none;
    color: var(--muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
  .actions {
    flex: none;
    gap: var(--space);
  }
  .chev {
    transform: rotate(-90deg);
    transition: transform var(--dur) var(--ease-out);
  }
  .chev.open {
    transform: none;
  }
  .subline {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    min-width: 0;
    padding-left: calc(var(--space) * 6);
  }
  .step {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .step.wait {
    color: var(--accent);
  }
  .progress {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
  }
  .track {
    width: calc(var(--space) * 12);
    height: 2px;
    overflow: hidden;
    background: var(--edge);
    border-radius: var(--radius-sm);
  }
  .bar {
    height: 100%;
    background: var(--accent);
    border-radius: var(--radius-sm);
    transition: width var(--dur-move) var(--ease-out);
  }
  .count {
    color: var(--muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
  .detail {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    padding-top: var(--space);
    padding-left: calc(var(--space) * 6);
    border-top: 1px solid var(--edge);
  }
  .plan-list {
    display: flex;
    flex-direction: column;
    gap: var(--space);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .plan-list li {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-width: 0;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .plan-list li.done {
    color: var(--faint);
  }
  .plan-list li.active {
    color: var(--text);
  }
  .pmark {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 12px;
    height: 12px;
    color: var(--ok);
  }
  .pdot {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--faint);
  }
  .pdot.live {
    background: var(--accent);
  }
  .ptext {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .preview {
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: var(--lh-read);
  }
  @media (prefers-reduced-motion: reduce) {
    .chev,
    .bar {
      transition: none;
    }
  }
</style>
