<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import Icon from "./Icon.svelte";
  import TabBar from "./TabBar.svelte";
  import WinControls from "./WinControls.svelte";
  import type { Tab } from "./tabs";
  import { installUpdate, updateState, updateVersion } from "./updateStore";
  import { startWindowDrag } from "./windowChrome";
  import { tooltip } from "./tooltip";
  import { snapIcons } from "./snapIcons";
  import { fade } from "svelte/transition";
  import { DUR, MOVE, easeOut } from "./motion";

  export let tabs: Tab[] = [];
  export let activeTabId = "";
  export let threads: { id: string; model: string }[] = [];
  export let liveModel = "";
  export let panelable = false;
  export let panelOpen = false;
  export let panelCount = 0;
  /** Px from the window's right edge to the side pane's left edge; the
   *  pane's tabs (slot "pane") sit over that span. 0 = no pane tabs. */
  export let paneSpan = 0;
  /** What the pane belongs to (a tab): its tabs fade in and out as the pane
   *  slides on the same tab, and come and go at once on a change of tab. */
  export let paneKey = "";

  let endWidth = 0;
  // Held while the strip fades out, so it keeps its place instead of folding.
  let stripWidth = 0;
  $: if (paneSpan > 0) stripWidth = Math.max(0, paneSpan - endWidth);
  let fadeStrip = true;
  let stripFor = paneKey;
  $: stripMoved(paneKey, paneSpan > 0);
  function stripMoved(key: string, _open: boolean) {
    fadeStrip = key === stripFor;
    stripFor = key;
  }

  const dispatch = createEventDispatcher<{
    select: { id: string };
    close: { id: string };
    move: { id: string; to: number };
    newTab: void;
    manager: void;
    settings: void;
    panel: void;
  }>();
</script>

<!-- svelte-ignore a11y-no-static-element-interactions -->
<div class="chrome">
<header class="topbar" use:snapIcons on:mousedown={startWindowDrag}>
  <div class="left">
      <button
        class="icon-btn"
        aria-label="Settings"
        use:tooltip={"Settings (Ctrl+,)"}
        on:click={() => dispatch("settings")}
      >
        <Icon name="menu" />
      </button>
      <button
        class="icon-btn manager-btn"
        aria-label="Session manager"
        use:tooltip={"Sessions"}
        on:click={() => dispatch("manager")}
      >
        <Icon name="sessions" />
      </button>
      <TabBar
        {tabs}
        {activeTabId}
        {threads}
        {liveModel}
        on:select={(e) => dispatch("select", e.detail)}
        on:close={(e) => dispatch("close", e.detail)}
        on:move={(e) => dispatch("move", e.detail)}
        on:newTab={() => dispatch("newTab")}
      />
  </div>

  {#if paneSpan > 0}
    <div
      class="pane-strip"
      style:width="{stripWidth}px"
      in:fade={{ duration: fadeStrip ? MOVE : 0, easing: easeOut }}
      out:fade={{ duration: fadeStrip ? DUR : 0, easing: easeOut }}
    >
      <slot name="pane" />
    </div>
  {/if}

  <div class="end" bind:clientWidth={endWidth}>
      {#if $updateState === "ready"}
        <button
          class="update"
          aria-label={`Update to ${$updateVersion} and restart Parzi`}
          use:tooltip={`Update to ${$updateVersion} and restart`}
          on:click={installUpdate}
        >
          <Icon name="arrowUp" />
        </button>
      {/if}
      {#if panelable}
        <button
          class="icon-btn panel-btn flip"
          class:active={panelOpen}
          aria-pressed={panelOpen}
          aria-label={panelCount > 0 ? `Side pane, ${panelCount} agents running` : "Side pane"}
          use:tooltip={"Side pane (Ctrl+B / Ctrl+J)"}
          on:click={() => dispatch("panel")}
        >
          <Icon name="panel" />
          {#if panelCount > 0 && !panelOpen}<span class="panel-dot" aria-hidden="true" />{/if}
        </button>
      {/if}
      <WinControls />
  </div>
</header>
</div>

<style>
  .chrome {
    flex: none;
    display: flex;
    flex-direction: column;
  }

  .topbar {
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    position: relative;
    z-index: 100;
    padding-left: var(--gap);
    user-select: none;
  }
  .panel-btn.flip :global(svg) {
    transform: scaleX(-1);
  }
  .left {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: 100%;
    flex: 1;
    min-width: 0;
  }
  /* Starts at the pane's left edge, so its tabs read as the pane's own. */
  .pane-strip {
    position: relative;
    flex: none;
    height: 100%;
    display: flex;
    align-items: center;
    gap: var(--space);
    padding: 0 var(--space) 0 calc(var(--space) * 2);
  }
  /* The divider, on the pane's own left hairline. */
  .pane-strip::before {
    content: "";
    position: absolute;
    left: 0;
    top: 50%;
    width: 1px;
    height: var(--h);
    transform: translateY(-50%);
    background: var(--edge);
  }
  .end {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: 100%;
    flex: none;
    /* The window frame's line: the close button's glyph ends as far from the
       right edge as the menu's starts from the left. */
    padding-right: var(--gap);
  }
  /* The composer's send button, ready to send. */
  .update {
    width: calc(var(--space) * 6);
    height: calc(var(--space) * 6);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: var(--accent);
    border: none;
    border-radius: 50%;
    color: var(--bg);
    cursor: pointer;
  }
  .update:active {
    transform: scale(0.94);
    transition-duration: var(--dur-fast);
  }
  .panel-btn {
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
  }
  .panel-btn:hover {
    background: var(--hover);
    border-color: transparent;
    color: var(--text);
  }
  .panel-btn.active {
    background: var(--selected);
    border-color: transparent;
    color: var(--text);
  }
  .panel-dot {
    position: absolute;
    top: 5px;
    right: 5px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }
</style>
