<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import ProviderLogo from "./ProviderLogo.svelte";
  import { sessionMarks } from "./activity";
  import type { SessionMeta } from "./api";
  import { hasMark } from "./providerMarks";
  import { chipOf, shownOf } from "./providerRows";
  import { board } from "./providerStore";
  import { threadList } from "./sessionController";
  import { sessionTone, type Tone } from "./sessionTone";
  import type { Block } from "./timeline";

  type DelegateBlock = Extract<Block, { kind: "delegate" }>;

  export let block: DelegateBlock;
  export let parentModel = "";
  export let parentProvider = "";
  export let streaming = false;

  const dispatch = createEventDispatcher<{
    peek: { sessionId?: string; callId: string; title: string };
  }>();

  function resolveModel(explicit: string, sessionModel: string, inherited: string, fallbackProv: string): string {
    const picked = explicit && !/^inherit$/i.test(explicit) ? explicit : sessionModel || inherited;
    if (!picked) return fallbackProv ? `${fallbackProv}/` : "";
    if (picked.includes("/")) return picked;
    const prov = inherited.split("/")[0] || fallbackProv;
    return prov ? `${prov}/${picked}` : picked;
  }

  $: sessionId = block.sessionId ?? "";
  $: meta = $threadList.find((t: SessionMeta) => t.id === sessionId);
  $: marks = $sessionMarks;
  $: mark = sessionId ? marks[sessionId] : undefined;
  $: runningIds = new Set(Object.keys(marks).filter((id) => marks[id] === "running"));
  $: waitingIds = new Set(Object.keys(marks).filter((id) => marks[id] === "waiting"));
  $: tone = toneOf(meta, mark, runningIds, waitingIds, block, streaming);
  $: live = tone === "live";
  $: need = tone === "need";
  $: rawModel = resolveModel(block.model ?? "", meta?.model ?? "", parentModel, parentProvider);
  $: modelShown = rawModel ? shownOf(rawModel, $board) : null;
  $: modelChip = modelShown ? chipOf(modelShown.name) : null;
  $: modelLabel = modelChip ? [modelChip.title, modelChip.version].filter(Boolean).join(" ") : modelShown?.name ?? "";
  $: title = meta?.title || block.title;

  function toneOf(m: SessionMeta | undefined, mk: string | undefined, run: Set<string>, wait: Set<string>, b: DelegateBlock, active: boolean): Tone {
    if (mk === "waiting") return "need";
    if (mk === "running") return "live";
    if (mk === "failed") return "bad";
    if (m) return sessionTone(m, run, wait);
    if (b.running && active) return "live";
    return b.ok === false ? "bad" : b.ok === true ? "ok" : "idle";
  }

  function openPeek() {
    dispatch("peek", {
      ...(sessionId ? { sessionId } : {}),
      callId: block.callId,
      title,
    });
  }
</script>

<section class="helper" class:need>
  <button class="row" on:click={openPeek}>
    <span class="mark" aria-hidden="true">
      {#if modelShown && hasMark(modelShown.provider)}
        <ProviderLogo provider={modelShown.provider} size={14} mono />
      {:else}
        <Icon name="bot" size={12} />
      {/if}
    </span>
    <span class="title truncate">{title}</span>
    <span class="tail">
      {#if live}
        <span class="spinner" aria-label="Working" role="img" />
      {:else if need}
        <span class="wait">Waiting</span>
      {/if}
      {#if modelLabel}
        <span class="model">{modelLabel}</span>
      {/if}
      <span class="arrow" aria-hidden="true"><Icon name="chevRight" size={12} /></span>
    </span>
  </button>
</section>

<style>
  .helper {
    min-width: 0;
    background: var(--well);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    width: 100%;
    min-width: 0;
    min-height: var(--h-row);
    padding: 0 var(--inset);
    background: transparent;
    border-radius: 0;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur) ease;
  }
  .row:hover {
    background: var(--hover);
  }
  .mark {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  .row:hover .mark {
    color: var(--text);
  }
  .title {
    flex: 1;
    min-width: 0;
    font-weight: 500;
  }
  .tail {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    color: var(--muted);
  }
  .wait {
    color: var(--accent);
    font-size: var(--fs-xs);
    font-weight: 500;
  }
  .model {
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .arrow {
    display: inline-flex;
    align-items: center;
    color: var(--muted);
    transition: color var(--dur) ease;
  }
  .row:hover .arrow {
    color: var(--text);
  }
</style>
