import type { Quote } from "./quotes.ts";

export interface Draft {
  input: string;
  attachments: string[];
  /** Passages quoted into a side chat's composer. */
  quotes?: Quote[];
  at: number;
}

/** What is typed in a composer, before it is a kept draft. */
export type Typed = Omit<Draft, "at">;

export type Drafts = Record<string, Draft>;

const KEY = "parzi.drafts.v1";
const MAX = 60;

export function draftKey(tab: { id: string; sessionId?: string | null }): string {
  return tab.sessionId ? `s:${tab.sessionId}` : `t:${tab.id}`;
}

/** A side chat's draft, by its pane tab: it has one before it has a session. */
export const sideDraftKey = (item: string): string => `side:${item}`;

const empty = (d: Typed) => !d.input.trim() && !d.attachments.length && !d.quotes?.length;

export function withDraft(all: Drafts, key: string, d: Typed, now = Date.now()): Drafts {
  const next = { ...all };
  if (empty(d)) delete next[key];
  else next[key] = { input: d.input, attachments: [...d.attachments], ...(d.quotes?.length ? { quotes: [...d.quotes] } : {}), at: now };
  const keys = Object.keys(next);
  if (keys.length > MAX) {
    for (const k of keys.sort((a, b) => next[a].at - next[b].at).slice(0, keys.length - MAX)) delete next[k];
  }
  return next;
}

export function sameDraft(a: Draft | undefined, b: Typed): boolean {
  if (!a) return empty(b);
  const [was, now] = [a.quotes ?? [], b.quotes ?? []];
  return (
    a.input === b.input &&
    a.attachments.length === b.attachments.length &&
    a.attachments.every((x, i) => x === b.attachments[i]) &&
    was.length === now.length &&
    was.every((q, i) => q.text === now[i].text)
  );
}

export function loadDrafts(): Drafts {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    if (!v || typeof v !== "object" || Array.isArray(v)) return {};
    const out: Drafts = {};
    for (const [k, d] of Object.entries(v as Record<string, Partial<Draft>>)) {
      if (!d || typeof d.input !== "string") continue;
      out[k] = {
        input: d.input,
        attachments: Array.isArray(d.attachments) ? d.attachments.filter((a) => typeof a === "string") : [],
        ...(Array.isArray(d.quotes) ? { quotes: d.quotes.filter((q) => q && typeof q.text === "string") } : {}),
        at: typeof d.at === "number" ? d.at : 0,
      };
    }
    return out;
  } catch {
    return {};
  }
}

let pending = 0;
let latest: Drafts | null = null;

let kept: Drafts | null = null;

/** The draft kept under `key`, if any. */
export function draftAt(key: string): Draft | undefined {
  return (kept ??= loadDrafts())[key];
}

/** Keeps what is typed under `key`; nothing typed drops it. */
export function keepDraftAt(key: string, d: Typed): void {
  kept ??= loadDrafts();
  if (sameDraft(kept[key], d)) return;
  kept = withDraft(kept, key, d);
  saveDrafts(kept);
}

export const dropDraftAt = (key: string): void => keepDraftAt(key, { input: "", attachments: [] });

function saveDrafts(all: Drafts): void {
  latest = all;
  if (pending) return;
  pending = window.setTimeout(flushDrafts, 400);
}

export function flushDrafts(): void {
  if (pending) window.clearTimeout(pending);
  pending = 0;
  if (!latest) return;
  try {
    localStorage.setItem(KEY, JSON.stringify(latest));
  } catch {}
  latest = null;
}
