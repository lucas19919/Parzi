/** Transition lengths for Svelte transitions in script, matching the CSS tokens. */
export const DUR = 140;
export const MOVE = 220;
export const SLOW = 340;
/** A block sliding open: a move. */
export const SLIDE = MOVE;

/** A CSS cubic-bezier as an easing function, solved by Newton steps with
 *  bisection to fall back on. */
export function bezier(x1: number, y1: number, x2: number, y2: number): (t: number) => number {
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
  const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  const sx = (u: number) => ((ax * u + bx) * u + cx) * u;
  const sy = (u: number) => ((ay * u + by) * u + cy) * u;
  const dx = (u: number) => (3 * ax * u + 2 * bx) * u + cx;
  return (t: number) => {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    let u = t;
    for (let i = 0; i < 6; i++) {
      const err = sx(u) - t;
      if (Math.abs(err) < 1e-5) return sy(u);
      const d = dx(u);
      if (Math.abs(d) < 1e-6) break;
      u -= err / d;
    }
    let lo = 0, hi = 1;
    u = t;
    for (let i = 0; i < 24; i++) {
      const x = sx(u);
      if (Math.abs(x - t) < 1e-5) break;
      if (x < t) lo = u;
      else hi = u;
      u = (lo + hi) / 2;
    }
    return sy(u);
  };
}

/** --ease-out: what everything that moves or fades in script uses, so it
 *  keeps pace with what moves in CSS. */
export const easeOut = bezier(0.16, 1, 0.3, 1);
/** The same curve as --ease-out, for the Web Animations API. */
export const EASE_OUT = "cubic-bezier(0.16, 1, 0.3, 1)";
/** For the card, which travels the whole window: --ease-out would jump most of the way at once. */
export const EASE_SHEET = "cubic-bezier(0.32, 0.72, 0, 1)";
