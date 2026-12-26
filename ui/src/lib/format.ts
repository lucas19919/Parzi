/** Small formatters shared across the window, so the same quantity reads
 *  the same everywhere. */

/** How long something took: "320ms", "1.4s", "2m 5s". */
export function duration(ms: number): string {
  if (ms >= 60_000) return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
  if (ms >= 1000) return `${(ms / 1000).toFixed(1)}s`;
  return `${Math.round(ms)}ms`;
}

/** Time that ticks by the second: "41s", "2m 5s", "1h 12m". */
export function elapsed(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}

/** A token count: "950", "48.2k", "152k", "1.2M". */
export function tokenCount(n: number): string {
  if (n >= 1_000_000) return `${+(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${+(n / 1_000).toFixed(n >= 100_000 ? 0 : 1)}k`;
  return String(n);
}

/** "1 step", "3 steps". */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** The files a sent message carried, from the "[attached: a, b]" line the
 *  engine adds to it. */
export function attachedPaths(text: string): string[] {
  const m = /\[attached: ([^\]]+)\]/.exec(text);
  return m ? m[1].split(",").map((s) => s.trim()).filter(Boolean) : [];
}

/** When a provider's limit window starts over, from its reset time in Unix
 *  seconds: "resets in 40 min", "resets in 3 h", "resets in 2 d". */
export function resetsIn(at?: number, now = Date.now()): string {
  if (!at) return "";
  const s = at - now / 1000;
  if (s <= 0) return "resets now";
  if (s < 3600) return `resets in ${Math.round(s / 60)} min`;
  if (s < 86400) return `resets in ${Math.round(s / 3600)} h`;
  return `resets in ${Math.round(s / 86400)} d`;
}
