/** Where a thread was read to: how far into a turn, and into the paragraph
 *  of it that was at the top. */
export interface Place {
  key: string;
  offset: number;
  block?: { at: number; opening: string; offset: number };
}

export interface Follower {
  attach: (node: HTMLElement) => { destroy: () => void };
  /** Works on this one of the attached boxes (the thread in front). */
  focus: (node: HTMLElement) => void;
  /** To the end, once: gliding, or at once and held there while a thread
   *  just drawn finds its real height. */
  toBottom: (smooth?: boolean) => void;
  /** Lets go of a move under way, as scrolling by hand does. */
  release: () => void;
}

const GLIDE_MS = 360;
const SETTLE_MS = 800;
/** Less than this out of view under the composer is not worth a button. */
const BELOW = 32;

/** Scrolls a thread to its end when asked to: a chat opened, a message sent.
 *  Never because a reply grew: whoever reads it keeps their place, and
 *  `onBelow` says when there is more under the view. */
export function follower(onBelow?: (below: boolean) => void): Follower {
  let el: HTMLElement | null = null;
  let glide = 0;
  let settling: ReturnType<typeof setTimeout> | undefined;
  let below = false;
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const end = () => (el ? el.scrollHeight - el.clientHeight : 0);

  /** Measured on the thread itself: the box also holds the empty room under a new message. */
  const look = () => {
    if (!onBelow) return;
    const thread = el?.firstElementChild;
    let more = false;
    if (el && thread) {
      const foot = parseFloat(getComputedStyle(el).paddingBottom) || 0;
      more = thread.getBoundingClientRect().bottom - (el.getBoundingClientRect().bottom - foot) > BELOW;
    }
    if (more !== below) onBelow((below = more));
  };

  function release() {
    cancelAnimationFrame(glide);
    glide = 0;
    clearTimeout(settling);
    settling = undefined;
  }

  function toBottom(smooth = false) {
    release();
    if (!el) return;
    if (!smooth || reduced || end() - el.scrollTop < 2) {
      el.scrollTop = end();
      settling = setTimeout(release, SETTLE_MS);
      return;
    }
    // Counted from the end, so work folding away above does not jolt it.
    const way = end() - el.scrollTop;
    const start = performance.now();
    const step = (now: number) => {
      if (!el) return;
      const t = Math.min(1, Math.max(0, now - start) / GLIDE_MS);
      el.scrollTop = end() - way * Math.pow(1 - t, 3);
      glide = t < 1 ? requestAnimationFrame(step) : 0;
    };
    glide = requestAnimationFrame(step);
  }

  function focus(node: HTMLElement) {
    if (el === node) return;
    release();
    el = node;
    look();
  }

  const REACHES = ["wheel", "pointerdown", "keydown"] as const;

  function attach(node: HTMLElement) {
    el = node;
    const seen = () => el === node && look();
    const reach = () => el === node && release();
    const ro = new ResizeObserver(() => {
      if (el !== node) return;
      if (settling) node.scrollTop = end();
      look();
    });
    ro.observe(node);
    const watchContent = () => {
      for (const child of Array.from(node.children)) ro.observe(child);
      seen();
    };
    watchContent();
    const mo = new MutationObserver(watchContent);
    mo.observe(node, { childList: true });
    node.addEventListener("scroll", seen, { passive: true });
    for (const e of REACHES) node.addEventListener(e, reach, { passive: true });
    return {
      destroy() {
        ro.disconnect();
        mo.disconnect();
        node.removeEventListener("scroll", seen);
        for (const e of REACHES) node.removeEventListener(e, reach);
        if (el !== node) return;
        release();
        el = null;
      },
    };
  }

  return { attach, focus, toBottom, release };
}
