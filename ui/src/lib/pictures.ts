// Pictures a tool made, raster or a drawing (an svg a diagram connector
// wrote). Only what a tool says it made counts: a path in a JSON `path` or
// `svg` field, or one right after "saved", "wrote", "created" and the like.
// A path that merely appears in a listing, a search or a log is not shown.
const IMAGE = /\.(png|jpe?g|webp|gif|svg)$/i;
const FULL = /(?<![\w.\\/:~-])(?:[A-Za-z]:[\\/]|\/(?![\\/]))[^\s"'`<>|*?]+?\.(?:png|jpe?g|webp|gif|svg)\b/gi;
const REMOTE = /^[\\/]{2}/;
const MADE = /\b(?:saved|wrote|written|created|exported|rendered|screenshot)\b[^\n]{0,40}$/i;

/** What one output says it made, kept per text: the thread asks again on
 *  every frame a reply streams, for every step on screen. */
const made = new Map<string, string[]>();

function madeIn(text: string): string[] {
  const known = made.get(text);
  if (known) return known;
  const out: string[] = [];
  const add = (p: string) => {
    const clean = p.trim();
    if (IMAGE.test(clean) && !REMOTE.test(clean) && !out.includes(clean)) out.push(clean);
  };
  let json = false;
  try {
    const v = JSON.parse(text);
    const path = v && typeof v === "object" ? (v.path ?? v.output?.path ?? v.svg) : null;
    if (typeof path === "string") {
      add(path);
      json = true;
    }
  } catch {}
  if (!json) {
    for (const m of text.matchAll(FULL)) {
      const at = m.index ?? 0;
      if (MADE.test(text.slice(Math.max(0, at - 60), at))) add(m[0]);
    }
  }
  if (made.size > 2000) made.clear();
  made.set(text, out);
  return out;
}

export function picturesIn(outputs: string[]): string[] {
  const out: string[] = [];
  for (const text of outputs) {
    if (!text) continue;
    for (const p of madeIn(text)) if (!out.includes(p)) out.push(p);
  }
  return out.slice(0, 12);
}
