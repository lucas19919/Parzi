<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { paneQuote } from "./paneStore";
  import type { Quote } from "./quotes";
  import { hasMath, selectionText } from "./selectionText";

  /** Whether this session has a side chat to quote into. */
  export let enabled = false;
  /** The pane shows a side chat in front: text picked in it is quoted there. */
  export let chatInFront = false;

  // Text picked in a thread, the session's or a side chat's.
  const THREAD = ".workarea .scroll [data-turn], aside.pane .chat [data-turn]";

  let at: { x: number; y: number } | null = null;
  let picked: Quote | null = null;
  let label = "Quote in side chat";

  function inThread(node: Node | null): Element | null {
    const el = node instanceof Element ? node : (node?.parentElement ?? null);
    return el?.closest(THREAD) ?? null;
  }

  function place() {
    const sel = window.getSelection();
    const text = sel && !sel.isCollapsed ? selectionText(sel) : "";
    const from = sel ? inThread(sel.anchorNode) : null;
    if (!enabled || !sel?.rangeCount || !text || !from || !inThread(sel.focusNode)) {
      at = null;
      return;
    }
    const inPane = !!from.closest("aside.pane");
    label = inPane && chatInFront ? "Quote" : "Quote in side chat";
    const range = sel.getRangeAt(0);
    const rects = range.getClientRects();
    const r = rects.length ? rects[rects.length - 1] : range.getBoundingClientRect();
    const below = r.bottom + 40 < window.innerHeight;
    at = {
      x: Math.max(8, Math.min(r.right - 24, window.innerWidth - 180)),
      y: below ? r.bottom + 6 : Math.max(8, (rects[0] ?? r).top - 38),
    };
    picked = { text, from: inPane ? "chat" : "session", who: from.querySelector(".row.user")?.contains(sel.anchorNode) ? "you" : "agent" };
  }

  function quote() {
    if (picked) paneQuote(picked);
    window.getSelection()?.removeAllRanges();
    at = null;
  }

  onMount(() => {
    // Shown once the pick is made (mouse up or a shift-arrow), gone as soon
    // as the selection is.
    const later = () => setTimeout(place, 0);
    const onKey = (e: KeyboardEvent) => e.shiftKey && later();
    const onChange = () => {
      if (at && window.getSelection()?.isCollapsed) at = null;
    };
    const hide = () => (at = null);
    // Math copied out of a thread comes as its TeX.
    const onCopy = (e: ClipboardEvent) => {
      const sel = window.getSelection();
      if (!e.clipboardData || !sel || !inThread(sel.anchorNode) || !hasMath(sel)) return;
      e.clipboardData.setData("text/plain", selectionText(sel));
      e.preventDefault();
    };
    document.addEventListener("copy", onCopy);
    document.addEventListener("mouseup", later);
    document.addEventListener("keyup", onKey);
    document.addEventListener("selectionchange", onChange);
    document.addEventListener("scroll", hide, true);
    return () => {
      document.removeEventListener("mouseup", later);
      document.removeEventListener("keyup", onKey);
      document.removeEventListener("selectionchange", onChange);
      document.removeEventListener("scroll", hide, true);
      document.removeEventListener("copy", onCopy);
    };
  });
</script>

{#if at}
  <button
    class="quote-pick"
    style:left="{at.x}px"
    style:top="{at.y}px"
    on:mousedown|preventDefault
    on:mouseup|stopPropagation
    on:click={quote}
  >
    <Icon name="chat" size={12} />
    {label}
  </button>
{/if}

<style>
  .quote-pick {
    position: fixed;
    z-index: 60;
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    padding: var(--space) calc(var(--space) * 2);
    background: var(--surface-float);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border: 1px solid var(--edge);
    border-radius: var(--radius-ctl);
    box-shadow: var(--shadow-float);
    color: var(--text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .quote-pick:hover {
    background: var(--raised);
  }
</style>
