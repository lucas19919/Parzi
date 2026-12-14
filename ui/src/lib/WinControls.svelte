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
  .win-btn {
    width: var(--h);
    height: var(--h-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
  }
  .win-btn:hover {
    background: var(--hover);
    color: var(--text);
  }
  .win-btn.close:hover {
    background: var(--bad);
    color: white;
  }
</style>
