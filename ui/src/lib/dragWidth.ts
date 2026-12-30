type Drag = { width: number; min: number; max: number; on: boolean; resize: (width: number) => void };

/** Less than this is still a click. */
const SLOP = 4;

/** Dragging `el` sets the width of the column to its right. A click on it stays a click. */
export function dragWidth(el: HTMLElement, opts: Drag) {
  let from: { x: number; width: number } | null = null;
  let moved = false;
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
    opts.resize(Math.round(Math.min(opts.max, Math.max(opts.min, from.width + by))));
  };
  const up = () => {
    from = null;
    setTimeout(() => (moved = false));
  };
  const click = (e: MouseEvent) => moved && e.stopImmediatePropagation();
  el.style.touchAction = "none";
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
  el.addEventListener("click", click, true);
  return { update: (next: Drag) => void (opts = next) };
}
