import { readJSON, writeJSON } from "./storage.ts";

const KEY = "parzi.readerScroll.v1";
const MAX_ENTRIES = 200;
const DEBOUNCE_MS = 150;

export interface ScrollEntry {
  top: number;
  at: number;
}

export type ScrollMap = Record<string, ScrollEntry>;

let cache: ScrollMap | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;

/** Normalizes a file or vault path so slash/case differences map to one scroll entry. */
export function scrollKey(id: string): string {
  const clean = id.trim().replace(/\\/g, "/");
  return /^[a-z]:\//i.test(clean) ? clean.toLowerCase() : clean;
}

function validMap(v: unknown): boolean {
  return !!v && typeof v === "object" && !Array.isArray(v);
}

function load(): ScrollMap {
  if (!cache) {
    const raw = readJSON<ScrollMap>(KEY, {}, validMap);
    const out: ScrollMap = {};
    for (const [k, entry] of Object.entries(raw)) {
      if (entry && typeof entry.top === "number" && Number.isFinite(entry.top) && entry.top > 0) {
        out[k] = { top: Math.round(entry.top), at: typeof entry.at === "number" ? entry.at : 0 };
      }
    }
    cache = out;
  }
  return cache;
}

export function pruneScrollMap(map: ScrollMap, max = MAX_ENTRIES): ScrollMap {
  const entries = Object.entries(map);
  if (entries.length <= max) return map;
  entries.sort((a, b) => b[1].at - a[1].at);
  return Object.fromEntries(entries.slice(0, max));
}

function writeNow() {
  if (timer) {
    clearTimeout(timer);
    timer = null;
  }
  if (!cache) return;
  cache = pruneScrollMap(cache);
  writeJSON(KEY, cache);
}

export function loadReaderScroll(id: string): number {
  const key = scrollKey(id);
  if (!key) return 0;
  return load()[key]?.top ?? 0;
}

export function saveReaderScroll(id: string, top: number, now = Date.now()): void {
  const key = scrollKey(id);
  if (!key || !Number.isFinite(top)) return;
  const map = load();
  const rounded = Math.max(0, Math.round(top));
  if (rounded === 0) {
    if (!(key in map)) return;
    delete map[key];
  } else {
    map[key] = { top: rounded, at: now };
  }
  if (!timer) {
    timer = setTimeout(writeNow, DEBOUNCE_MS);
  }
}

export function flushReaderScroll(): void {
  if (timer) writeNow();
}

/** Test helper: drops the in-memory cache so tests see fresh storage. */
export function resetReaderScrollCache(): void {
  if (timer) {
    clearTimeout(timer);
    timer = null;
  }
  cache = null;
}
