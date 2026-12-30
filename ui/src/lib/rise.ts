import { EASE_SHEET, SLOW } from "./motion";

type Stage = { bare: boolean; page: boolean };

/** The card slides up from below when it opens. A tab switch leaves it still, and so does a web
 *  page: its native view cannot slide along. */
export function rise(card: HTMLElement, now: Stage) {
  let was: Stage = { bare: true, page: false };
  const update = (next: Stage) => {
    const opens = was.bare && !next.bare && !next.page;
    was = next;
    if (!opens || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    card.animate([{ transform: "translateY(100%)" }, { transform: "none" }], { duration: SLOW, easing: EASE_SHEET });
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
