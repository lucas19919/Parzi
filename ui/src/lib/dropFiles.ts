import { writable } from "svelte/store";

/** Files dragged onto the window from outside. The page never sees them (the
 *  OS hands them to the window, lib/windowEvents), so the composer that takes
 *  them is found by where the pointer is. */

export interface DropBox {
  /** The composer's own box. */
  el: HTMLElement;
  add(paths: string[]): void;
}

const boxes = new Set<DropBox>();
/** The composer that would take what is being dragged, while it is over the window. */
export const taking = writable<DropBox | null>(null);

export function dropBox(box: DropBox): () => void {
  boxes.add(box);
  return () => boxes.delete(box);
}

const inside = (r: DOMRect, x: number, y: number) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;

/** The composer for a point of the page: the side chat's when it is over
 *  one, else the main chat's. `exact`: the point is on the composer itself. */
export function boxAt(x: number, y: number): { box: DropBox; exact: boolean } | null {
  const shown = [...boxes].filter((b) => b.el.offsetWidth > 0);
  const over = shown.find((b) => inside(b.el.getBoundingClientRect(), x, y));
  if (over) return { box: over, exact: true };
  const near = shown.find((b) => {
    const zone = b.el.closest("[data-drop-zone]");
    return !!zone && inside(zone.getBoundingClientRect(), x, y);
  });
  const box = near ?? shown.find((b) => !b.el.closest("[data-drop-zone]")) ?? shown[0];
  return box ? { box, exact: !!near } : null;
}
