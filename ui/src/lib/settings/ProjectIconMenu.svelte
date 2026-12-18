<script lang="ts">
  import { createEventDispatcher } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { DUR } from "../motion";
  import { placeAbove, popover } from "../popover";
  import ProjectIcon from "../ProjectIcon.svelte";
  import { PROJECT_COLORS } from "../projectLook";

  /** Picks a project's icon: its colour, and the one or two characters it
   *  shows instead of the initial. Opens from the icon, like the composer's
   *  menus; Escape or a click elsewhere closes it. */
  export let anchor: HTMLElement | null;
  export let title: string;
  export let color: string | null = null;
  export let icon: string | null = null;

  const dispatch = createEventDispatcher<{ change: { color: string | null; icon: string | null }; close: void }>();
  const WIDTH = 248;
  const style = placeAbove(anchor, WIDTH);

  let letters = icon ?? "";

  function pick(next: string | null) {
    color = next;
    dispatch("change", { color, icon });
  }

  function setLetters() {
    const next = letters.trim() || null;
    if (next === icon) return;
    icon = next;
    dispatch("change", { color, icon });
  }
</script>

<div class="icon-menu" {style} use:popover={{ anchor, close: () => dispatch("close") }} transition:fly={{ y: style.includes("bottom:") ? 6 : -6, duration: DUR, easing: cubicOut }}>
  <div class="preview">
    <ProjectIcon {title} {color} icon={letters.trim() || null} />
    <span class="truncate">{title}</span>
  </div>
  <div class="swatches" role="radiogroup" aria-label="Colour">
    <button class="swatch plain" role="radio" aria-checked={!color} aria-label="No colour" on:click={() => pick(null)} />
    {#each PROJECT_COLORS as c (c.id)}
      <button class="swatch" role="radio" aria-checked={color === c.id} aria-label={c.label} style:--tint={c.value} on:click={() => pick(c.id)} />
    {/each}
  </div>
  <label class="letters">
    <span>Letters</span>
    <input
      class="tin"
      bind:value={letters}
      maxlength="2"
      placeholder={([...title.trim()][0] ?? "").toUpperCase()}
      spellcheck="false"
      on:keydown={(e) => e.key === "Enter" && setLetters()}
      on:blur={setLetters}
    />
  </label>
</div>

<style>
  .icon-menu {
    width: 248px;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    padding: calc(var(--space) * 3);
    box-shadow: var(--shadow-float);
  }
  .preview {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    font-weight: 600;
  }
  .truncate {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .swatches {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: calc(var(--space) * 2);
  }
  .swatch {
    aspect-ratio: 1;
    padding: 0;
    background: color-mix(in srgb, var(--tint) 70%, transparent);
    border: none;
    border-radius: var(--radius-ctl);
    cursor: pointer;
  }
  .swatch.plain {
    background: var(--selected);
  }
  .swatch:hover {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 40%, transparent);
  }
  .swatch[aria-checked="true"] {
    box-shadow: inset 0 0 0 2px var(--text);
  }
  .letters {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 3);
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .letters .tin {
    width: calc(var(--space) * 12);
    text-align: center;
  }
</style>
