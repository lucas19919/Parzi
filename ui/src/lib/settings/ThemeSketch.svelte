<script lang="ts">
  import type { Theme } from "../api";

  /** A small drawing of a theme: its window, its sheet with text, and a box with a button. */
  export let colors: Theme["colors"];
  const mix = (share: number, on: string) => `color-mix(in srgb, ${colors.text} ${share}%, ${on})`;
  $: card = colors.card || mix(6, colors.stage);
</script>

<span
  class="sketch"
  aria-hidden="true"
  style:--bg={colors.stage}
  style:--card={card}
  style:--raised={colors.raised || mix(11, colors.stage)}
  style:--edge={colors.outline || mix(14, colors.stage)}
  style:--text={colors.text}
  style:--accent={colors.accent}
>
  <span class="sheet">
    <i class="line" /><i class="line short" />
    <span class="box"><i class="go" /></span>
  </span>
</span>

<style>
  .sketch {
    display: block;
    box-sizing: border-box;
    width: 100%;
    height: 84px;
    padding: calc(var(--space) * 3) calc(var(--space) * 3) 0;
    overflow: hidden;
    background: var(--bg);
    border: 1px solid var(--edge);
    border-color: var(--ring, var(--edge));
    border-radius: var(--radius-sm);
  }
  .sheet {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    box-sizing: border-box;
    height: 100%;
    padding: calc(var(--space) * 3);
    background: var(--card);
    border: 1px solid var(--edge);
    border-bottom: none;
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  }
  .line {
    flex: none;
    width: 62%;
    height: 3px;
    background: var(--text);
    border-radius: var(--radius-sm);
  }
  .short {
    width: 40%;
    opacity: 0.5;
  }
  .box {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    height: 18px;
    padding: 0 var(--space);
    background: var(--raised);
    border-radius: var(--radius-sm);
  }
  .go {
    width: 14px;
    height: 8px;
    background: var(--accent);
    border-radius: var(--radius-sm);
  }
</style>
