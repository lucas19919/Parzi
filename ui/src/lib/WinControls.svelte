<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./Icon.svelte";
  import { tooltip } from "./tooltip";
  import { windowClose, windowMaximize, windowMinimize } from "./windowChrome";

  let maximized = false;

  async function syncChrome() {
    try {
      const w = getCurrentWindow();
      const full = await w.isFullscreen().catch(() => false);
      maximized = full || (await w.isMaximized().catch(() => false));
      document.documentElement.classList.toggle("parzi-maximized", maximized);
    } catch {}
  }

  onMount(() => {
    void syncChrome();
    window.addEventListener("resize", syncChrome);
    return () => window.removeEventListener("resize", syncChrome);
  });
</script>

<div class="window-controls">
  <!-- The same icon set and grid as the rest of the top bar. -->
  <button class="win-btn" use:tooltip={"Minimize"} tabindex="-1" on:click={windowMinimize}>
    <Icon name="winMin" />
  </button>
  <button class="win-btn" use:tooltip={maximized ? "Restore" : "Maximize"} tabindex="-1" on:click={windowMaximize}>
    <Icon name={maximized ? "winRestore" : "winMax"} />
  </button>
  <button class="win-btn close" use:tooltip={"Close"} tabindex="-1" on:click={windowClose}>
    <Icon name="winClose" />
  </button>
</div>

<style>
  .window-controls {
    display: flex;
    align-items: center;
    gap: var(--space);
    flex: none;
  }
  /* Square, like every icon button. A glyph's 1px lines sit on pixel
     centres, so its middle is half a pixel past the middle of an even box:
     the hover square is drawn 1px in from the top and left, an odd 27px,
     centred on the glyph itself. */
  .win-btn {
    position: relative;
    isolation: isolate;
    width: var(--h);
    height: var(--h);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    color: var(--muted);
    cursor: pointer;
  }
  .win-btn::before {
    content: "";
    position: absolute;
    inset: 1px 0 0 1px;
    z-index: -1;
    border-radius: var(--radius-ctl);
    transition: background var(--dur) ease;
  }
  .win-btn:hover {
    color: var(--text);
  }
  .win-btn:hover::before {
    background: var(--hover);
  }
  .win-btn.close:hover {
    color: white;
  }
  .win-btn.close:hover::before {
    background: var(--bad);
  }
</style>
