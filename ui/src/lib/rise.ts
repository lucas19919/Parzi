import { EASE_SHEET, SLOW } from "./motion";

/** bare: no card, Home. page: a web page, whose native view cannot slide along. */
type Stage = { bare: boolean; page: boolean };

const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const DOWN = { transform: "translateY(100%)" };
const UP = { transform: "none" };

/** The card slides up from below when it opens, side pane and all, or from where it was if it was
 *  still on its way down. A tab switch leaves it still. */
export function rise(card: HTMLElement, now: Stage) {
  let was: Stage = { bare: true, page: false };
  const update = (next: Stage) => {
    const opens = was.bare && !next.bare && !next.page;
    was = next;
    if (!opens || still()) return;
    const down = card.parentElement?.querySelector(":scope > .sinking");
    const from = down ? { transform: `translateY(${down.getBoundingClientRect().top - card.getBoundingClientRect().top}px)` } : DOWN;
    down?.remove();
    card.animate([from, UP], { duration: SLOW, easing: EASE_SHEET });
  };
  update(now);
  return { update };
}

/** The card slides back down over what comes next. Call it before the change is drawn: what slides
 *  is a copy of the card as it looks now. */
export function sink(card: HTMLElement) {
  const row = card.parentElement;
  if (!row || still()) return;
  row.querySelector(":scope > .sinking")?.remove();
  const at = card.getBoundingClientRect();
  const from = row.getBoundingClientRect();
  const scrolled: [HTMLElement, number][] = [];
  const copy = picture(card, at, scrolled) as HTMLElement;
  copy.classList.add("sinking");
  copy.inert = true;
  Object.assign(copy.style, { left: `${at.left - from.left}px`, top: `${at.top - from.top}px`, width: `${at.width}px`, height: `${at.height}px` });
  row.append(copy);
  for (const [el, top] of scrolled) el.scrollTop = top;
  const gone = () => copy.remove();
  copy.animate([UP, DOWN], { duration: SLOW, easing: EASE_SHEET, fill: "forwards" }).finished.then(gone, gone);
}

/** A copy of what shows of `el`. What is scrolled out of view becomes a blank of its height. */
function picture(el: Element, view: DOMRect, scrolled: [HTMLElement, number][]): Node {
  const box = el.getBoundingClientRect();
  const out = box.height > 0 && (box.bottom < view.top || box.top > view.bottom);
  if (out || el.tagName === "IFRAME") {
    const blank = el.tagName === "IFRAME" ? document.createElement("div") : (el.cloneNode(false) as HTMLElement);
    blank.style.cssText += `;box-sizing:border-box;flex:none;height:${box.height}px`;
    return blank;
  }
  // Small enough to take whole.
  if (box.height > 0 && box.height < 120 && !el.querySelector("iframe")) return el.cloneNode(true);
  const copy = el.cloneNode(false) as HTMLElement;
  if (el.scrollTop) scrolled.push([copy, el.scrollTop]);
  for (const child of el.childNodes) {
    if (!(child instanceof Element)) copy.append(child.cloneNode());
    else if (!child.matches(".asleep, .away, .edge")) copy.append(picture(child, view, scrolled));
  }
  return copy;
}

/** Resolves once nothing around `el` is moving, so its place on screen can be measured. */
export async function settled(el: HTMLElement): Promise<void> {
  const moves: Promise<unknown>[] = [];
  for (let n: HTMLElement | null = el; n; n = n.parentElement) {
    for (const a of n.getAnimations()) if (a.playState === "running") moves.push(a.finished.catch(() => {}));
  }
  if (moves.length) await Promise.race([Promise.all(moves), new Promise((done) => setTimeout(done, SLOW * 2))]);
}
