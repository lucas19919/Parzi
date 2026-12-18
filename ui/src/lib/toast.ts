import { writable } from "svelte/store";

interface Toast {
  id: number;
  text: string;
  err: boolean;
  session?: string;
  key?: string;
  action?: { label: string; run: () => void };
}

export const toasts = writable<Toast[]>([]);

let seq = 0;
const timers = new Map<number, number>();

function expire(id: number, ms: number) {
  clearTimeout(timers.get(id));
  timers.delete(id);
  if (ms > 0) timers.set(id, window.setTimeout(() => dismissToast(id), ms));
}

function push(text: string, err: boolean, session: string | undefined, ms: number) {
  const id = ++seq;
  toasts.update((all) => [...all, { id, text, err, session }]);
  expire(id, ms);
}

export function dismissToast(id: number) {
  clearTimeout(timers.get(id));
  timers.delete(id);
  toasts.update((all) => all.filter((t) => t.id !== id));
}

export function keyedToast(
  key: string,
  text: string | null,
  opts: { err?: boolean; action?: Toast["action"]; ms?: number; session?: string } = {},
) {
  let id = 0;
  toasts.update((all) => {
    const prev = all.find((t) => t.key === key);
    if (text === null) {
      if (prev) id = prev.id;
      return all.filter((t) => t.key !== key);
    }
    const next: Toast = { id: prev?.id ?? ++seq, key, text, err: !!opts.err, action: opts.action, session: opts.session };
    id = next.id;
    return prev ? all.map((t) => (t.key === key ? next : t)) : [...all, next];
  });
  if (text === null) {
    if (id) expire(id, 0);
    return;
  }
  expire(id, opts.ms ?? (opts.err ? 5000 : 3000));
}

export function toast(text: string, err = false) {
  push(text, err, undefined, err ? 5000 : 3000);
}

export function notify(text: string, session: string) {
  push(text, false, session, 6000);
}

export function toastError(e: unknown) {
  toast(String(e), true);
}

let ctx: AudioContext | null = null;

export function chime(ok: boolean) {
  try {
    ctx ??= new AudioContext();
    if (ctx.state === "suspended") {
      // Woken, it plays: a run ending while Parzi is in the background is
      // exactly when the sound matters.
      const c = ctx;
      void c.resume().then(() => c.state === "running" && chime(ok)).catch(() => {});
      return;
    }
    const t = ctx.currentTime;
    for (const [i, f] of (ok ? [660, 880] : [440, 330]).entries()) {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.type = "sine";
      o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, t + i * 0.14);
      g.gain.exponentialRampToValueAtTime(0.18, t + i * 0.14 + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t + i * 0.14 + 0.3);
      o.connect(g).connect(ctx.destination);
      o.start(t + i * 0.14);
      o.stop(t + i * 0.14 + 0.32);
    }
  } catch {}
}
