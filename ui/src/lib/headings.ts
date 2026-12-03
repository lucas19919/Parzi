import { safeDecode } from "./linkRules.ts";

/** GitHub-compatible heading slug: lowercase, drop punctuation/symbols, spaces to hyphens. */
export function slugifyHeading(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/\s/g, "-");
}

function looseSlug(s: string): string {
  return slugifyHeading(s)
    .replace(/[_-]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/** Per-document heading slugger matching GitHub's `-1`, `-2` deduplication. */
export function createSlugger(): (text: string) => string {
  const used = new Set<string>();
  const counts = new Map<string, number>();
  return (text: string) => {
    const base = slugifyHeading(text);
    if (!base) return "";
    let slug = base;
    let n = counts.get(base) ?? 0;
    while (used.has(slug)) {
      n += 1;
      slug = `${base}-${n}`;
    }
    counts.set(base, n);
    used.add(slug);
    return slug;
  };
}

/** Finds the heading or anchored element matching a `#fragment` inside `root`. */
export function findHeading(root: ParentNode, rawHash: string): HTMLElement | null {
  const decoded = safeDecode(rawHash.replace(/^#/, "")).trim();
  if (!decoded) return null;
  const lower = decoded.toLowerCase();
  const slug = slugifyHeading(decoded);
  const loose = looseSlug(decoded);

  const nodes = Array.from(root.querySelectorAll<HTMLElement>("h1, h2, h3, h4, h5, h6, [id]"));
  // 1. Exact id match
  for (const el of nodes) {
    if (el.id === decoded) return el;
  }
  // 2. Case-insensitive id match
  for (const el of nodes) {
    if (el.id && el.id.toLowerCase() === lower) return el;
  }
  // 3. Slugified id match (handles e.g. `#Getting Started` or encoded punctuation)
  if (slug) {
    for (const el of nodes) {
      if (el.id && el.id.toLowerCase() === slug) return el;
    }
  }
  // 4. Loose match on id (collapses `--`, `_`, leading/trailing `-`)
  if (loose) {
    for (const el of nodes) {
      if (el.id && looseSlug(el.id) === loose) return el;
    }
  }
  // 5. Fallback to visible heading text
  if (loose) {
    for (const el of nodes) {
      if (!/^H[1-6]$/.test(el.tagName)) continue;
      const text = el.textContent ?? "";
      if (slugifyHeading(text) === slug || looseSlug(text) === loose) return el;
    }
  }
  return null;
}

const flashTimers = new WeakMap<HTMLElement, ReturnType<typeof setTimeout>>();

export interface HeadingItem {
  id: string;
  text: string;
  level: number;
  el: HTMLElement;
}

/** Collects document headings for the side navigator, preferring h1–h3 (or h1–h4 if sparse). */
export function collectHeadings(root: ParentNode): HeadingItem[] {
  const pick = (sel: string): HeadingItem[] =>
    Array.from(root.querySelectorAll<HTMLElement>(sel))
      .map((el) => ({
        id: el.id || slugifyHeading(el.textContent ?? ""),
        text: (el.textContent ?? "").trim(),
        level: Number(el.tagName.slice(1)) || 2,
        el,
      }))
      .filter((h) => h.text.length > 0);
  const main = pick("h1, h2, h3");
  return main.length >= 2 ? main : pick("h1, h2, h3, h4");
}

/** Index of the active heading given each heading's top offset inside the scroll container. */
export function activeHeadingIndex(
  tops: number[],
  scrollTop: number,
  clientHeight = 0,
  scrollHeight = 0,
  margin = 48,
): number {
  if (!tops.length) return -1;
  if (scrollHeight > 0 && clientHeight > 0 && scrollTop + clientHeight >= scrollHeight - 4) {
    return tops.length - 1;
  }
  let active = 0;
  for (let i = 0; i < tops.length; i++) {
    if (tops[i] <= scrollTop + margin) active = i;
    else break;
  }
  return active;
}

/** Scrolls to the heading matching `rawHash` inside `root` and briefly highlights it. */
export function scrollToHeading(root: ParentNode, rawHash: string, smooth = true): boolean {
  const target = findHeading(root, rawHash);
  if (!target) return false;
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  target.scrollIntoView({ behavior: smooth && !reduced ? "smooth" : "auto", block: "start" });
  const prev = flashTimers.get(target);
  if (prev) clearTimeout(prev);
  target.classList.remove("heading-target");
  // Force reflow so repeated clicks on the same ToC link replay the highlight.
  void target.offsetWidth;
  target.classList.add("heading-target");
  flashTimers.set(
    target,
    setTimeout(() => {
      target.classList.remove("heading-target");
      flashTimers.delete(target);
    }, 1200),
  );
  return true;
}
