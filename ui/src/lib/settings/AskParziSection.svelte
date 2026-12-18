<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { quickShortcut, type QuickShortcut } from "../api";
  import Switch from "./Switch.svelte";
  import "./shared.css";

  /** Ask Parzi's shortcut: the keys that bring the composer up over any
   *  app. Record new ones, or turn it off. Keys another program holds are
   *  refused here, and the old ones stay. */
  export let notify: (msg: string, err?: boolean) => void = () => {};

  let state: QuickShortcut | null = null;
  let recording = false;
  let problem = "";
  /** The last shortcut that was on, to turn back on. */
  let lastOn = "Super+Alt+Space";

  const isWindows = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  const isMac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
  const NAMES: Record<string, string> = {
    Super: isWindows ? "Win" : isMac ? "Cmd" : "Super",
    Control: "Ctrl",
    Alt: isMac ? "Option" : "Alt",
  };

  /** "Super+Alt+KeyK" as a person reads it: Win, Alt, K. */
  function keysOf(shortcut: string): string[] {
    return shortcut
      .split("+")
      .filter(Boolean)
      .map((k) => NAMES[k] ?? k.replace(/^Key/, "").replace(/^Digit/, "").replace(/^Arrow/, ""));
  }

  async function set(shortcut: string) {
    try {
      state = await quickShortcut.set(shortcut);
      problem = "";
      if (shortcut) lastOn = shortcut;
      notify(shortcut ? `Ask Parzi is on ${keysOf(shortcut).join("+")}` : "Ask Parzi's shortcut is off");
    } catch (e) {
      problem = String(e);
      await quickShortcut.pause(false).catch(() => {});
    }
  }

  async function record() {
    problem = "";
    recording = true;
    // The old keys are let go meanwhile, so pressing them is recorded.
    await quickShortcut.pause(true).catch(() => {});
  }

  async function stopRecording() {
    if (!recording) return;
    recording = false;
    await quickShortcut.pause(false).catch(() => {});
  }

  /** A key press while recording: modifiers alone wait for the key; at
   *  least Ctrl, Alt or Win must be held, so typing is never taken. */
  function onKey(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return void stopRecording();
    if (["Control", "Alt", "Shift", "Meta", "OS"].includes(e.key)) return;
    if (!e.ctrlKey && !e.altKey && !e.metaKey) {
      problem = "Hold Ctrl, Alt or Win with the key.";
      return;
    }
    const keys = [e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super", e.code].filter(Boolean).join("+");
    recording = false;
    void set(keys);
  }

  onMount(async () => {
    state = await quickShortcut.get().catch(() => null);
    if (state?.shortcut) lastOn = state.shortcut;
    problem = state?.problem ?? "";
  });
  onDestroy(() => void stopRecording());
</script>

<svelte:window on:keydown|capture={onKey} />

<div class="pref-section">
  <div class="rows">
    <div class="row row-title"><span>Ask Parzi</span></div>
    {#if state}
      <div class="row">
        <span class="row-label">Shortcut
          {#if problem}<small class="bad">{problem}</small>{/if}
        </span>
        <span class="row-ctl auto keys">
          {#if state.shortcut}
            <button class="btn record" class:live={recording} on:click={() => (recording ? void stopRecording() : void record())} on:blur={() => void stopRecording()}>
              {#if recording}
                <span>Press the keys…</span>
              {:else}
                {#each keysOf(state.shortcut) as k, i}{#if i}<span class="plus">+</span>{/if}<kbd>{k}</kbd>{/each}
              {/if}
            </button>
          {/if}
          <Switch on={!!state.shortcut} title="Ask Parzi shortcut" on:toggle={() => void set(state?.shortcut ? "" : lastOn)} />
        </span>
      </div>
    {/if}
  </div>
</div>

<style>
  .keys {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
  }
  .record {
    min-width: calc(var(--space) * 36);
    justify-content: center;
    gap: var(--space);
  }
  .record.live {
    background: var(--selected);
    color: var(--muted);
  }
  kbd {
    font: inherit;
    font-weight: 500;
  }
  .plus {
    color: var(--faint);
  }
</style>
