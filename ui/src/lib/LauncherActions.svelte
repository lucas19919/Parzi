<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { toAddress } from "./tabs";

  export let variant: "home" | "pane" = "pane";
  export let hasChat = false;
  export let hasInfo = false;
  export let planCount = 0;

  type PickKind = "browser" | "files" | "terminal" | "plan" | "chat" | "info";
  const dispatch = createEventDispatcher<{
    openUrl: { url: string };
    pick: { kind: PickKind };
  }>();

  let url = "";
  function submitUrl() {
    const to = toAddress(url);
    if (!to) return;
    url = "";
    dispatch("openUrl", { url: to });
  }

  const ROWS: { kind: PickKind; icon: IconName; label: string; hint: string }[] = [
    { kind: "files", icon: "folder", label: "Files", hint: "Browse project files" },
    { kind: "terminal", icon: "terminal", label: "Terminal", hint: "Run commands yourself" },
    { kind: "plan", icon: "plan", label: "Plan", hint: "View session checklist" },
    { kind: "chat", icon: "chat", label: "Side chat", hint: "Ask without leaving the session" },
    { kind: "info", icon: "panel", label: "Session", hint: "Context, branch and activity" },
  ];
  const PILLS: { kind: "browser" | "files" | "terminal"; icon: IconName; label: string }[] = [
    { kind: "browser", icon: "globe", label: "Browser" },
    { kind: "files", icon: "folder", label: "Files" },
    { kind: "terminal", icon: "terminal", label: "Terminal" },
  ];
  $: rows = ROWS.filter((r) => (r.kind === "chat" ? hasChat : r.kind === "info" ? hasInfo : r.kind === "plan" ? planCount > 0 : true));
</script>

{#if variant === "pane"}
  <div class="launch">
    <form class="launch-bar" on:submit|preventDefault={submitUrl}>
      <Icon name="globe" />
      <input
        bind:value={url}
        placeholder="Search or enter an address"
        aria-label="Open a web page"
        spellcheck="false"
        autocomplete="off"
      />
    </form>
    <div class="launch-list">
      {#each rows as r (r.kind)}
        <button class="go" on:click={() => dispatch("pick", { kind: r.kind })}>
          <Icon name={r.icon} />
          <span class="go-label">{r.label}</span>
          <span class="go-hint">{r.hint}</span>
        </button>
      {/each}
    </div>
  </div>
{:else}
  <div class="home-launch">
    <div class="pills">
      {#each PILLS as p (p.kind)}
        <button class="pill" on:click={() => dispatch("pick", { kind: p.kind })}>
          <Icon name={p.icon} />
          <span>{p.label}</span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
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
    background: var(--top);
    border-radius: var(--radius-ctl);
    color: var(--muted);
  }
  .launch-bar input {
    flex: 1;
    min-width: 0;
    background: none;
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
    border-radius: var(--radius-ctl);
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
    color: var(--muted);
    font-weight: 400;
  }
  .go:hover {
    background: var(--hover);
  }

  .home-launch {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--space) * 3);
  }
  .pills {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: calc(var(--space) * 2);
  }
  .pill {
    height: var(--h);
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    padding: 0 calc(var(--space) * 3);
    background: transparent;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color var(--dur) ease,
      color var(--dur) ease;
  }
  .pill :global(svg) {
    flex: none;
    color: var(--muted);
    transition: color var(--dur) ease;
  }
  .pill:hover {
    background: var(--hover);
    color: var(--text);
  }
  .pill:hover :global(svg) {
    color: var(--text);
  }
</style>
