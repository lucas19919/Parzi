/** Keeps every icon inside `node` on a whole device pixel.
 *
 *  The icons are drawn so each line runs along a pixel's centre, but that only
 *  holds when the icon itself starts on a whole pixel. In the top bar, tabs are
 *  as wide as their titles, so whatever follows a tab can land at x.5 and its
 *  lines blur. This nudges each icon back by the fraction, again whenever
 *  anything in the bar changes size. */
export function snapIcons(node: HTMLElement) {
  let frame = 0;
  const run = () => {
    frame = 0;
    const icons = [...node.querySelectorAll<SVGSVGElement>("svg")];
    for (const s of icons) s.style.translate = "";
    const dpr = window.devicePixelRatio || 1;
    const snap = (v: number) => Math.round(v * dpr) / dpr - v;
    for (const s of icons) {
      const r = s.getBoundingClientRect();
      const dx = snap(r.x);
      const dy = snap(r.y);
      if (Math.abs(dx) > 0.01 || Math.abs(dy) > 0.01) s.style.translate = `${dx}px ${dy}px`;
    }
  };
  const later = () => {
    if (!frame) frame = requestAnimationFrame(run);
  };
  const ro = new ResizeObserver(later);
  const watch = () => {
    ro.disconnect();
    ro.observe(node);
    for (const el of node.querySelectorAll("*")) if (!(el instanceof SVGElement)) ro.observe(el);
    later();
  };
  const mo = new MutationObserver(watch);
  mo.observe(node, { childList: true, subtree: true, characterData: true });
  window.addEventListener("resize", later);
  watch();
  return {
    destroy() {
      cancelAnimationFrame(frame);
      ro.disconnect();
      mo.disconnect();
      window.removeEventListener("resize", later);
    },
  };
}
