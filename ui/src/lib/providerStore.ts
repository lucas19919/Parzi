import { writable, get } from "svelte/store";
import { api, onboard, onProviders, onSignIn, type ProviderStatus, type TerminalInfo } from "./api";
import { nameOf } from "./providerRows";
import { focusOn, opened, terminalEnded } from "./terminals";
import { toast, toastError } from "./toast";

export const board = writable<ProviderStatus[]>([]);
const boardLoaded = writable(false);
export const checking = writable<Set<string>>(new Set());

export interface SetupWait {
  action: "install" | "sign_in";
  note: string;
  eta: number;
}
export const setupWaits = writable<Map<string, SetupWait>>(new Map());

/** Each look starts the agent's own program, so it is not looked at for ever. */
const WATCH_EVERY = 15_000;
const WATCH_LOOKS = 20;
const START_ETA = 75_000;
const STALE_SECS = 120;

let loading: Promise<ProviderStatus[]> | null = null;
let listening = false;

function listen() {
  if (listening) return;
  listening = true;
  void onProviders((fresh) => merge(fresh));
  void onSignIn(({ provider, step }) => {
    const wait = get(setupWaits).get(provider);
    if (!wait) return;
    setWait(
      provider,
      step === "starting"
        ? { ...wait, note: `Starting ${nameOf(provider)}. This takes about a minute…`, eta: START_ETA }
        : { ...wait, note: "Finish signing in in your browser…", eta: 0 },
    );
  });
}

function merge(fresh: ProviderStatus[]) {
  if (!Array.isArray(fresh)) return;
  board.set(fresh);
  boardLoaded.set(true);
}

function setWait(id: string, wait: SetupWait | null) {
  setupWaits.update((m) => {
    const next = new Map(m);
    if (wait) next.set(id, wait);
    else next.delete(id);
    return next;
  });
}

export function ensureBoard(): Promise<ProviderStatus[]> {
  listen();
  if (get(boardLoaded)) return Promise.resolve(get(board));
  if (loading) return loading;
  loading = api
    .providerStatuses()
    .then((all) => {
      merge(all);
      return all;
    })
    .finally(() => {
      loading = null;
    });
  return loading;
}

/** Re-read the board without probing any agent. A turn updates its limits there. */
export async function reloadBoard(): Promise<void> {
  merge(await api.providerStatuses().catch(() => [] as ProviderStatus[]));
}

/** The agents' real plan limits, read from their own sources. One read at a
 *  time, and throttled (30s normally, 5s when forced after a finished turn). */
let usageRead: Promise<void> | null = null;
let usageAt = 0;
export function refreshUsage(force = false): Promise<void> {
  if (usageRead) return usageRead;
  if (Date.now() - usageAt < (force ? 5_000 : 30_000)) return Promise.resolve();
  usageRead = api
    .refreshUsage()
    .then((all) => merge(all))
    .catch(() => {})
    .finally(() => {
      usageAt = Date.now();
      usageRead = null;
    });
  return usageRead;
}

export async function refreshBoard(ids: string[] = []): Promise<ProviderStatus[]> {
  listen();
  const keys = ids.length ? ids : ["*"];
  checking.update((s) => new Set([...s, ...keys]));
  try {
    const all = await api.refreshProviders(ids);
    merge(all);
    return all;
  } finally {
    checking.update((s) => {
      const next = new Set(s);
      for (const k of keys) next.delete(k);
      return next;
    });
  }
}

export function ageOf(p: ProviderStatus | undefined): number {
  if (!p) return Infinity;
  return Date.now() / 1000 - p.checked_at;
}

export async function refreshStale(maxAge = STALE_SECS): Promise<void> {
  const all = await ensureBoard();
  const stale = all.filter((p) => p.state !== "disabled" && ageOf(p) >= maxAge).map((p) => p.provider);
  if (stale.length === all.length) await refreshBoard();
  else if (stale.length) await refreshBoard(stale);
}

const stateOf = (id: string) => get(board).find((b) => b.provider === id)?.state;

/** Waits until the terminal's program ends, or the agent is seen to be ready
 *  before that. False when the program failed. */
async function watch(id: string, from: string | undefined, t: TerminalInfo): Promise<boolean> {
  focusOn.set(opened(t).id);
  const ended = terminalEnded(t.id);
  for (let look = 0; ; look++) {
    const pause = look < WATCH_LOOKS ? [new Promise<undefined>((r) => setTimeout(() => r(undefined), WATCH_EVERY))] : [];
    const end = await Promise.race([ended, ...pause]);
    const fresh = await refreshBoard([id]).catch(() => [] as ProviderStatus[]);
    if (end !== undefined) return !end || end.stopped || end.exit === 0;
    const now = fresh.find((b) => b.provider === id)?.state;
    if (now && now !== from) return true;
  }
}

async function act(id: string, wait: SetupWait, work: () => Promise<TerminalInfo | null>) {
  listen();
  if (get(setupWaits).has(id)) return;
  const from = stateOf(id);
  setWait(id, wait);
  try {
    const t = await work();
    if (!t) await refreshBoard([id]);
    else if (!(await watch(id, from, t))) {
      toast(`${wait.action === "install" ? "The install of" : "The sign-in to"} ${nameOf(id)} didn't finish. The terminal shows why.`, true);
    }
  } catch (e) {
    toastError(e);
  } finally {
    setWait(id, null);
  }
}

export const installAgent = (id: string) =>
  act(id, { action: "install", note: "Installing in the terminal…", eta: 0 }, () => onboard.install(id));

export const signInAgent = (id: string) =>
  act(id, { action: "sign_in", note: "Finish signing in…", eta: 0 }, () => onboard.login(id));

export function nextStep(p: ProviderStatus | undefined): { label: string; run: (id: string) => Promise<void> } | null {
  switch (p?.state) {
    case "not_installed":
      return { label: "Install", run: installAgent };
    case "signed_out":
      return { label: "Sign in", run: signInAgent };
    case "error":
      return { label: "Try again", run: (id) => refreshBoard([id]).then(() => {}) };
    default:
      return null;
  }
}
