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
  import { width as widthOf } from "./width";
  import { crossDragOver } from "./gestures";

  export let tabs: Tab[] = [];
  export let activeTabId = "";
  export let threads: { id: string; model: string }[] = [];
  export let liveModel = "";
  /** Px from the window's right edge to the side pane's left edge; the
   *  pane's tabs (slot "pane") sit over that span. 0 = no pane tabs. */
  export let paneSpan = 0;
  /** What the pane belongs to (a tab): its tabs fade in and out as the pane
   *  slides on the same tab, and come and go at once on a change of tab. */
  export let paneKey = "";
  export let canSwap = false;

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
    dockSide: { id: string };
    swap: { id: string };
    closeOthers: { id: string };
  }>();
</script>

<!-- svelte-ignore a11y-no-static-element-interactions -->
<div class="chrome">
<header class="topbar" style:--end-w="{endWidth}px" use:snapIcons on:mousedown={startWindowDrag}>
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
        paneOpen={paneSpan > 0}
        {canSwap}
        on:select={(e) => dispatch("select", e.detail)}
        on:close={(e) => dispatch("close", e.detail)}
        on:move={(e) => dispatch("move", e.detail)}
        on:newTab={() => dispatch("newTab")}
        on:dockSide={(e) => dispatch("dockSide", e.detail)}
        on:swap={(e) => dispatch("swap", e.detail)}
        on:closeOthers={(e) => dispatch("closeOthers", e.detail)}
      />
  </div>

  {#if paneSpan === 0 && $crossDragOver === "side"}
    <div class="drop-pill" aria-hidden="true">
      <Icon name="panelRight" size={12} />
      <span>Dock to side pane</span>
    </div>
  {/if}

  {#if paneSpan > 0}
    <div
      class="pane-strip"
      class:drop-over={$crossDragOver === "side"}
      style:width="{stripWidth}px"
      in:fade={{ duration: fadeStrip ? MOVE : 0, easing: easeOut }}
      out:fade={{ duration: fadeStrip ? DUR : 0, easing: easeOut }}
    >
      <slot name="pane" />
    </div>
  {/if}

  <div class="end" use:widthOf={(px) => (endWidth = px)}>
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
    transition: background-color var(--dur) ease;
  }
  .pane-strip.drop-over {
    background: var(--mark);
  }
  .pane-strip.drop-over::before {
    width: 2px;
    background: var(--accent);
  }
  .drop-pill {
    position: absolute;
    right: calc(var(--end-w, 120px) + var(--space));
    top: 50%;
    transform: translateY(-50%);
    z-index: 5;
    pointer-events: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    height: var(--h);
    padding: 0 calc(var(--space) * 2);
    background: var(--mark);
    border-radius: var(--radius-ctl);
    color: var(--text);
    font-size: var(--fs-sm);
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
    border-radius: 50%;
    color: var(--on-accent);
    cursor: pointer;
  }
  .update:active {
    transform: scale(0.94);
    transition-duration: var(--dur-fast);
  }
</style>
