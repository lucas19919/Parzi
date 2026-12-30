<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { isHex, normalizeHex } from "../theme";
  import { tooltip } from "../tooltip";

  export let label = "";
  export let value = "#000000";
  /** The colour can go back to being worked out from the others. */
  export let auto = false;

  const dispatch = createEventDispatcher<{ input: string; auto: void }>();

  let draft = value;
  $: draft = value;

  function fromPicker(e: Event) {
    dispatch("input", normalizeHex((e.currentTarget as HTMLInputElement).value));
  }
  function fromText() {
    const v = draft.trim();
    if (isHex(v)) dispatch("input", normalizeHex(v));
    else draft = value;
  }
</script>

<label class="cf">
  <span class="lab">{label}</span>
  <span class="sw" style="background:{value}">
    <input type="color" value={isHex(value) ? normalizeHex(value) : "#000000"} on:input={fromPicker} aria-label="{label} colour" />
  </span>
  <span class="field">
    <input
      class="tin hex"
      bind:value={draft}
      on:change={fromText}
      on:keydown={(e) => e.key === "Enter" && fromText()}
      spellcheck="false"
      aria-label="{label} hex"
    />
    {#if auto}<button type="button" class="auto" use:tooltip={"Work it out from text and background"} on:click|preventDefault={() => dispatch("auto")}>Auto</button>{/if}
  </span>
</label>

<style>
  .cf {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 3);
    min-width: 0;
  }
  .sw {
    position: relative;
    flex: none;
    width: 28px;
    height: 28px;
    overflow: hidden;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px var(--faint);
    cursor: pointer;
  }
  .sw input {
    position: absolute;
    inset: -10px;
    width: 44px;
    height: 44px;
    padding: 0;
    opacity: 0;
    cursor: pointer;
  }
  .lab {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-size: var(--fs-md);
    font-weight: 500;
  }
  .field {
    position: relative;
    flex: none;
    width: var(--w-ctl);
  }
  .hex {
    box-sizing: border-box;
    width: 100%;
    height: var(--h-field);
    font-variant-numeric: tabular-nums;
    text-transform: uppercase;
  }
  /* In the field, so every swatch and field lines up with the next row's. */
  .auto {
    position: absolute;
    inset: 0 0 0 auto;
    padding: 0 var(--pad);
    background: none;
    color: var(--muted);
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .auto:hover {
    color: var(--text);
  }
</style>
