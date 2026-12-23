/** Where a thread was read to: how far into a turn, and into the paragraph
 *  of it that was at the top. */
export interface Place {
  key: string;
  offset: number;
  block?: { at: number; opening: string; offset: number };
}

export interface Follower {
  attach: (node: HTMLElement) => { destroy: () => void };
  /** Follows in this one of the attached boxes (the thread in front). */
  focus: (node: HTMLElement) => void;
  toBottom: (smooth?: boolean) => void;
  /** Stops following, as reaching up does: for a jump back in the thread. */
  release: () => void;
  holding: () => boolean;
}

const NEAR = 24;
const GLIDE_MS = 360;
/** The share of the way left that following covers each frame. */
const CHASE = 0.3;

export function follower(onChange?: (holding: boolean) => void): Follower {
  let el: HTMLElement | null = null;
  let hold = true;
  let lastTop = 0;
  let glide = 0;
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const gap = () => (el ? el.scrollHeight - el.scrollTop - el.clientHeight : 0);
  const set = (h: boolean) => {
    if (h === hold) return;
    hold = h;
    onChange?.(h);
  };
  const pin = () => {
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    lastTop = el.scrollTop;
  };

  /** Following a reply: each new line eases the view down over a few
   *  frames rather than jumping it a line at a time. A view moved up
   *  meanwhile (the scrollbar dragged) lets go. */
  let chase = 0;
  const chaseStep = () => {
    chase = 0;
    if (!el || !hold || glide) return;
    const left = el.scrollHeight - el.clientHeight - el.scrollTop;
    // Up, and not because the page got shorter (that leaves it at the bottom).
    if (el.scrollTop < lastTop - 2 && left > 2) {
      set(false);
      return;
    }
    if (left < 1) {
      lastTop = el.scrollTop;
      return;
    }
    if (left > el.clientHeight) {
      pin();
      return;
    }
    el.scrollTop += Math.max(1, Math.ceil(left * CHASE));
    lastTop = el.scrollTop;
    chase = requestAnimationFrame(chaseStep);
  };
  const follow = () => {
    if (reduced) pin();
    else if (!chase) chase = requestAnimationFrame(chaseStep);
  };

  function toBottom(smooth = false) {
    set(true);
    if (!el) return;
    cancelAnimationFrame(glide);
    glide = 0;
    cancelAnimationFrame(chase);
    chase = 0;
    if (!smooth || reduced || gap() < 2) {
      pin();
      return;
    }
    const from = el.scrollTop;
    const start = performance.now();
    const step = (now: number) => {
      if (!el) return;
      const t = Math.min(1, (now - start) / GLIDE_MS);
      const ease = 1 - Math.pow(1 - t, 3);
      const target = el.scrollHeight - el.clientHeight;
      el.scrollTop = from + (target - from) * ease;
      lastTop = el.scrollTop;
      glide = t < 1 ? requestAnimationFrame(step) : 0;
    };
    glide = requestAnimationFrame(step);
  }

  function focus(node: HTMLElement) {
    if (el === node) return;
    cancelAnimationFrame(glide);
    glide = 0;
    cancelAnimationFrame(chase);
    chase = 0;
    el = node;
    lastTop = node.scrollTop;
  }

  function attach(node: HTMLElement) {
    el = node;
    lastTop = node.scrollTop;
    const onScroll = () => {
      if (glide || el !== node) return;
      const top = node.scrollTop;
      if (top < lastTop - 1 && gap() > NEAR) set(false);
      else if (gap() <= NEAR) set(true);
      lastTop = top;
    };
    // Reaching back up lets go at once. Waiting for the scroll event is not
    // enough: a reply growing in between pins the view back to the bottom
    // and swallows the first notches of the wheel.
    const UP_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);
    const takeOver = (e: Event) => {
      if (el !== node) return;
      const up = e instanceof WheelEvent ? e.deltaY < 0 : e instanceof KeyboardEvent && UP_KEYS.has(e.key);
      if (!up) return;
      if (glide) {
        cancelAnimationFrame(glide);
        glide = 0;
      }
      cancelAnimationFrame(chase);
      chase = 0;
      if (gap() > 0 || el?.scrollTop) set(false);
    };
    const grew = () => {
      if (el === node && hold && !glide) follow();
    };
    const ro = new ResizeObserver(grew);
    ro.observe(node);
    const watchContent = () => {
      for (const child of Array.from(node.children)) ro.observe(child);
    };
    watchContent();
    const mo = new MutationObserver(watchContent);
    mo.observe(node, { childList: true });
    node.addEventListener("scroll", onScroll, { passive: true });
    node.addEventListener("wheel", takeOver, { passive: true });
    node.addEventListener("keydown", takeOver);
    return {
      destroy() {
        ro.disconnect();
        mo.disconnect();
        node.removeEventListener("scroll", onScroll);
        node.removeEventListener("wheel", takeOver);
        node.removeEventListener("keydown", takeOver);
        cancelAnimationFrame(glide);
        cancelAnimationFrame(chase);
        if (el === node) el = null;
      },
    };
  }

  function release() {
    cancelAnimationFrame(glide);
    glide = 0;
    cancelAnimationFrame(chase);
    chase = 0;
    set(false);
  }

  return { attach, focus, toBottom, release, holding: () => hold };
}
