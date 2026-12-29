import { readable, type Readable } from "svelte/store";

/** One part of a store, which speaks up only when that part is another
 *  value. The session store changes on every frame of a reply; whoever only
 *  follows the queue should not be redrawn with it. */
export function part<T, V>(from: Readable<T>, pick: (all: T) => V): Readable<V> {
  return readable<V>(undefined as V, (set) => {
    let first = true;
    let last: V;
    return from.subscribe((all) => {
      const now = pick(all);
      if (!first && now === last) return;
      first = false;
      last = now;
      set(now);
    });
  });
}
