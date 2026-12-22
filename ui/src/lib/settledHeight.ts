/** Reports an element's height once it has stopped changing: the first
 *  size at once, then each new one after `quiet` ms without another. For a
 *  composer that folds and grows: what sits under it is padded once at the
 *  end, not laid out again on every frame of the motion. */
export function settledHeight(node: HTMLElement, opts: { set: (h: number) => void; quiet?: number }) {
  let set = opts.set;
  let quiet = opts.quiet ?? 180;
  let last = -1;
  let timer = 0;
  const commit = (h: number) => {
    if (h === last) return;
    last = h;
    set(h);
  };
  const ro = new ResizeObserver((entries) => {
    const box = entries[entries.length - 1]?.borderBoxSize?.[0];
    const h = Math.round(box ? box.blockSize : node.offsetHeight);
    if (last < 0) return commit(h);
    clearTimeout(timer);
    timer = window.setTimeout(() => commit(h), quiet);
  });
  ro.observe(node);
  return {
    update(next: { set: (h: number) => void; quiet?: number }) {
      set = next.set;
      quiet = next.quiet ?? 180;
    },
    destroy() {
      clearTimeout(timer);
      ro.disconnect();
    },
  };
}
