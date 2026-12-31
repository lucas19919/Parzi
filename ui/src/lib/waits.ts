import { get, writable } from "svelte/store";
import { api, onRunEvent, type WaitView } from "./api";
import { toastError } from "./toast";

/** What each session waits for while its turn is over. Parzi watches it (crates/parzi-runtime,
 *  waits.rs) and wakes the session. */
export const sessionWaits = writable<Record<string, WaitView[]>>({});

const NONE: WaitView[] = [];
export const waitsOf = (all: Record<string, WaitView[]>, session: string | null | undefined): WaitView[] => (session && all[session]) || NONE;
export const isWaiting = (session: string): boolean => waitsOf(get(sessionWaits), session).length > 0;

function set(session: string, now: WaitView[]) {
  sessionWaits.update((all) => {
    const { [session]: _, ...rest } = all;
    return now.length ? { ...rest, [session]: now } : rest;
  });
}

export function watchWaits(): () => void {
  const told = new Set<string>();
  const un = onRunEvent((e) => {
    if (e.kind !== "waits") return;
    told.add(e.session);
    set(e.session, e.waits);
  });
  // The ones from before the window opened; an event since then is newer.
  void api
    .waits()
    .then((list) => {
      for (const id of new Set(list.map((w) => w.session))) if (!told.has(id)) set(id, list.filter((w) => w.session === id));
    })
    .catch(() => {});
  return () => void un.then((f) => f()).catch(() => {});
}

export async function stopWait(w: WaitView) {
  await api.stopWait(w.id).catch(toastError);
}
