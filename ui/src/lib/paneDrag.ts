import { writable } from "svelte/store";
import { tabDragStarted, type PressDrag } from "./gestures";
import type { PaneColumn } from "./sidePane";

/** A pane tab being dragged: which one, from which column, and the column
 *  under the pointer (null: nowhere it can go). Strips and columns read it
 *  to show where it would land. */
export const paneDrag = writable<{ id: string; from: PaneColumn; over: PaneColumn | null } | null>(null);

/** The column under the pointer: an element marked data-pane-column (each
 *  column's strip and body, and the stage, which takes a tab to a split). */
function columnAt(e: PointerEvent): PaneColumn | null {
  const el = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-pane-column]");
  const col = el?.dataset.paneColumn;
  return col === "main" || col === "split" ? col : null;
}

/** Drag for a pane tab (pointer events, like the top strip's tabs): let go
 *  over the other column and `drop` moves it there. A press that does not
 *  travel stays a click. */
export function dragPaneTab(id: string, from: PaneColumn, drop: (id: string, to: PaneColumn) => void): PressDrag<{ x: number; y: number }> {
  return {
    press: (e) => ({ x: e.clientX, y: e.clientY }),
    starts: (p, e) => tabDragStarted(p.x, p.y, e.clientX, e.clientY),
    start: () => paneDrag.set({ id, from, over: null }),
    drag: (_p, e) => {
      const over = columnAt(e);
      paneDrag.update((d) => (d && d.over !== over ? { ...d, over } : d));
    },
    release: (_p, e, dragged) => {
      paneDrag.set(null);
      if (!dragged) return;
      const to = columnAt(e);
      if (to && to !== from) drop(id, to);
    },
    cancel: () => paneDrag.set(null),
  };
}
