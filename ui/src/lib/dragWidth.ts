type Snap = { canMax?: boolean; change: (zone: "max" | "min" | null) => void; commit: (zone: "max" | "min") => void };
type Drag = { width: number; min: number; max: number; on: boolean; resize: (width: number) => void; snap?: Snap };

/** Less than this is still a click. */
const SLOP = 4;

/** Dragging `el` sets the width of the column to its right. A click on it stays a click.
 *  With `snap`, dragging wide past 78% of the stage or narrow under 180px offers a snap. */
export function dragWidth(el: HTMLElement, opts: Drag) {
  let from: { x: number; width: number } | null = null;
  let moved = false;
  let zone: "max" | "min" | null = null;
  const setZone = (next: "max" | "min" | null) => {
    if (next === zone) return;
    zone = next;
    opts.snap?.change(zone);
  };
  const down = (e: PointerEvent) => {
    moved = false;
    if (!opts.on || e.button !== 0) return;
    from = { x: e.clientX, width: opts.width };
    el.setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent) => {
    if (!from) return;
    const by = from.x - e.clientX;
    if (!moved && Math.abs(by) < SLOP) return;
    moved = true;
    const raw = from.width + by;
    if (opts.snap) {
      const stage = el.closest<HTMLElement>(".stage-card")?.clientWidth || window.innerWidth;
      setZone(opts.snap.canMax !== false && raw > stage * 0.78 ? "max" : raw < 180 ? "min" : null);
    }
    opts.resize(Math.round(Math.min(opts.max, Math.max(opts.min, raw))));
  };
  const finish = (commit: boolean) => {
    if (commit && moved && zone) opts.snap?.commit(zone);
    setZone(null);
    from = null;
    setTimeout(() => (moved = false));
  };
  const up = () => finish(true);
  const cancel = () => finish(false);
  const click = (e: MouseEvent) => moved && e.stopImmediatePropagation();
  el.style.touchAction = "none";
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", cancel);
  el.addEventListener("click", click, true);
  return {
    update: (next: Drag) => void (opts = next),
    destroy() {
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", cancel);
      el.removeEventListener("click", click, true);
    },
  };
}
