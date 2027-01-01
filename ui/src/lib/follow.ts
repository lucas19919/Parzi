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

/** The room a thread is read in: its width, and what the composer takes from its foot. */
export interface Room {
  width: number;
  foot: number;
}

/** Whether to bring the end back: it was in view, and the room changed. A reply that grows never moves the reader. */
export const keepsEnd = (ended: boolean, was: Room, now: Room): boolean => ended && (was.width !== now.width || was.foot !== now.foot);

/** Scrolls a thread to its end when asked to: a chat opened, a message sent. */
export function follower(onBelow?: (below: boolean) => void): Follower {
  let el: HTMLElement | null = null;
  let glide = 0;
  let settling: ReturnType<typeof setTimeout> | undefined;
  let below = false;
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const end = () => (el ? el.scrollHeight - el.clientHeight : 0);

  const footOf = (node: HTMLElement) => parseFloat(getComputedStyle(node).paddingBottom) || 0;

  /** How much of the thread's end is under the composer. Measured on the thread itself: the box
   *  also holds the empty room under a new message. */
  const hidden = (node: HTMLElement) => {
    const thread = node.firstElementChild;
    return thread ? thread.getBoundingClientRect().bottom - (node.getBoundingClientRect().bottom - footOf(node)) : 0;
  };

  const look = () => {
    if (!onBelow) return;
    const more = !!el && hidden(el) > BELOW;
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

  const REACHES = ["wheel", "pointerdown", "touchstart", "keydown"] as const;

  function attach(node: HTMLElement) {
    if (!el || !node.classList.contains("asleep")) el = node;
    let cachedFoot = footOf(node);
    const roomOf = (): Room => ({ width: node.clientWidth, foot: cachedFoot });
    let room = roomOf();
    let ended = false;
    let scrollFrame = 0;
    const measureScroll = () => {
      scrollFrame = 0;
      if (el !== node || !node.clientHeight) return;
      // Scrolled by the browser as the room changed: the observer, next, still has to know.
      if (!keepsEnd(true, room, roomOf())) ended = hidden(node) <= 2;
      look();
    };
    const seen = () => {
      if (el !== node || scrollFrame) return;
      scrollFrame = requestAnimationFrame(measureScroll);
    };
    const reach = () => el === node && release();
    const ro = new ResizeObserver(() => {
      if (el !== node || !node.clientHeight) return;
      cachedFoot = footOf(node);
      const now = roomOf();
      const keep = keepsEnd(ended, room, now);
      room = now;
      if (settling) node.scrollTop = end();
      else if (keep && !glide) node.scrollTop += Math.max(0, hidden(node));
      ended = hidden(node) <= 2;
      look();
    });
    ro.observe(node);
    const watchContent = () => {
      for (const child of Array.from(node.children)) ro.observe(child);
      measureScroll();
    };
    watchContent();
    const mo = new MutationObserver(watchContent);
    mo.observe(node, { childList: true });
    node.addEventListener("scroll", seen, { passive: true });
    for (const e of REACHES) node.addEventListener(e, reach, { passive: true });
    return {
      destroy() {
        cancelAnimationFrame(scrollFrame);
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
