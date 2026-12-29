// The terminals' plain rules, without the window: what of a piece of output
// is new, how one's state reads, and which ones wait for the person.

export type TerminalKind = "ask" | "setup" | "shell";

export interface TerminalInfo {
  id: string;
  kind: TerminalKind;
  /** The session whose agent opened it. */
  session: string | null;
  title: string;
  /** What the person has to do, in the agent's words. */
  reason: string;
  cmd: string;
  cwd: string;
  running: boolean;
  exit: number | null;
  stopped: boolean;
  started: number;
  /** The line it waits for the person at. */
  waiting: string | null;
}

/** The part of a piece of output (starting at byte `at`) a view that has
 *  everything before byte `have` still has to draw. */
export function unseenPart(have: number, at: number, data: Uint8Array): Uint8Array {
  if (at >= have) return data;
  return data.subarray(Math.min(data.length, have - at));
}

export function bytesOf(base64: string): Uint8Array {
  const raw = atob(base64);
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

export type TerminalTone = "wait" | "run" | "ok" | "off" | "bad";

export function stateOf(t: TerminalInfo): { text: string; tone: TerminalTone } {
  if (t.running) return t.waiting ? { text: "Waiting for you", tone: "wait" } : { text: "Running", tone: "run" };
  if (t.stopped) return { text: "Stopped", tone: "off" };
  if (t.exit === 0) return { text: "Finished", tone: "ok" };
  return { text: t.exit === null ? "Ended" : `Ended with code ${t.exit}`, tone: "bad" };
}

/** What it wants from the person, for a card or a notice. */
export const wants = (t: TerminalInfo) => t.reason || t.waiting || t.title;

export const waitingFor = (all: TerminalInfo[]) => all.filter((t) => t.running && !!t.waiting);

/** The tab id of a terminal's place in a side pane. Numbers start again with
 *  the app, so the start time is in it. */
export const paneIdOf = (t: Pick<TerminalInfo, "id" | "started">) => `term-${t.id}-${t.started}`;

/** Terminals that should be in a pane and are in none: those that agents and
 *  setups opened and that still run. The person's own only go where they
 *  were opened. */
export function homeless(all: TerminalInfo[], placed: Set<string>): TerminalInfo[] {
  return all.filter((t) => t.running && t.kind !== "shell" && !placed.has(paneIdOf(t)));
}

export type KeyLike = Pick<KeyboardEvent, "key" | "ctrlKey" | "shiftKey" | "metaKey" | "altKey">;

/** Keys that stay Parzi's while a terminal has the focus. All others,
 *  Ctrl and a letter and Escape too, are the program's. */
export function isAppKey(e: KeyLike): boolean {
  if (e.key === "F11" || e.metaKey) return true;
  if (!e.ctrlKey || e.altKey) return false;
  return e.key === "Tab" || e.key === "," || (e.shiftKey && e.key.length === 1);
}
