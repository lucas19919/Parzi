import { derived, get, writable } from "svelte/store";
import { onTerminal, onTerminalClosed, onTerminalOut, onTerminals, terminal, type TerminalInfo } from "./api";
import { bytesOf, unseenPart } from "./terminalRules";

/** The app's terminals (src-tauri/src/terminal.rs) as the window sees them:
 *  what runs, what waits for the person, and the output for the one drawn. */

export const terminalsById = writable<Record<string, TerminalInfo>>({});
/** In the order they were opened. */
export const terminalList = derived(terminalsById, (m) => Object.values(m).sort((a, b) => a.started - b.started));
/** The backend's list has been read once: one not in it is gone. */
export const terminalsKnown = writable(false);
/** The terminal the person just went to; its view takes the focus. */
export const focusOn = writable("");

type Draw = (at: number, data: Uint8Array) => void;
const views = new Map<string, Set<Draw>>();

let listening: Promise<unknown> | null = null;
export function watchTerminals(): Promise<unknown> {
  listening ??= Promise.all([
    onTerminal((t) => note(t)),
    onTerminalClosed((id) => forget(id)),
    onTerminals((list) => terminalsById.set(Object.fromEntries(list.map((t) => [t.id, t])))),
    onTerminalOut((o) => {
      const draws = views.get(o.id);
      if (!draws?.size) return;
      const data = bytesOf(o.data);
      for (const draw of draws) draw(o.at, data);
    }),
  ])
    .then(() => terminal.list())
    .then((list) => {
      if (Array.isArray(list)) terminalsById.update((m) => ({ ...Object.fromEntries(list.map((t) => [t.id, t])), ...m }));
      terminalsKnown.set(true);
    })
    .catch(() => terminalsKnown.set(true));
  return listening;
}

function note(t: TerminalInfo) {
  terminalsById.update((m) => ({ ...m, [t.id]: t }));
}

function forget(id: string) {
  terminalsById.update(({ [id]: _, ...rest }) => rest);
}

export const terminalOf = (id: string) => get(terminalsById)[id] as TerminalInfo | undefined;

/** Draws terminal `id` from the start and then as it goes on, each byte
 *  once. `replayed` runs when what it had already shown is drawn. */
export function followOutput(id: string, draw: (data: Uint8Array) => void, replayed: () => void): () => void {
  let have = -1;
  const early: [number, Uint8Array][] = [];
  const show: Draw = (at, data) => {
    if (have < 0) return void early.push([at, data]);
    const fresh = unseenPart(have, at, data);
    have = Math.max(have, at + data.length);
    if (fresh.length) draw(fresh);
  };
  const mine = views.get(id) ?? new Set<Draw>();
  views.set(id, mine.add(show));
  void watchTerminals()
    .then(() => terminal.read(id, 0))
    .catch(() => null)
    .then((past) => {
      if (!mine.has(show)) return;
      const data = past ? bytesOf(past.data) : new Uint8Array();
      have = past ? past.at + data.length : 0;
      if (data.length) draw(data);
      replayed();
      for (const [at, piece] of early.splice(0)) show(at, piece);
    });
  return () => {
    mine.delete(show);
    if (!mine.size) views.delete(id);
  };
}

/** Resolves once terminal `id` has ended or is gone. */
export function terminalEnded(id: string): Promise<TerminalInfo | null> {
  return new Promise((done) => {
    let last: TerminalInfo | null = null;
    let off = () => {};
    let over = false;
    const finish = (t: TerminalInfo | null) => {
      if (over) return;
      over = true;
      queueMicrotask(() => off());
      done(t);
    };
    off = terminalsById.subscribe((m) => {
      const t = m[id];
      if (t && !t.running) finish(t);
      else if (t) last = t;
      else if (last) finish({ ...last, running: false, stopped: true, waiting: null });
    });
  });
}

/** A terminal just opened by a call of this window: listed at once, its
 *  own event may come later. */
export function opened(t: TerminalInfo): TerminalInfo {
  terminalsById.update((m) => (m[t.id] ? m : { ...m, [t.id]: t }));
  return t;
}
