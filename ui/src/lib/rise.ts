import { EASE_OUT, EASE_SHEET, MOVE, SLOW } from "./motion";

/** bare: no card, Home. still: a web page or the side pane is what opened. */
type Stage = { bare: boolean; still: boolean };

/** The card slides up from below when it opens. For the side pane it fades in, as the pane slides in
 *  itself, and for a web page too: its native view cannot slide along. A tab switch does neither. */
export function rise(card: HTMLElement, now: Stage) {
  let was: Stage = { bare: true, still: false };
  const update = (next: Stage) => {
    const opens = was.bare && !next.bare;
    was = next;
    if (!opens || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    if (next.still) card.animate([{ backgroundColor: "transparent", borderColor: "transparent" }, {}], { duration: MOVE, easing: EASE_OUT });
    else card.animate([{ transform: "translateY(100%)" }, { transform: "none" }], { duration: SLOW, easing: EASE_SHEET });
  };
  update(now);
  return { update };
}

/** Resolves once nothing around `el` is moving, so its place on screen can be measured. */
export async function settled(el: HTMLElement): Promise<void> {
  const moves: Promise<unknown>[] = [];
  for (let n: HTMLElement | null = el; n; n = n.parentElement) {
    for (const a of n.getAnimations()) if (a.playState === "running") moves.push(a.finished.catch(() => {}));
  }
  if (moves.length) await Promise.race([Promise.all(moves), new Promise((done) => setTimeout(done, SLOW * 2))]);
}
