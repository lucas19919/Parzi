const MAX_MATCHES = 2000;
const HL_ALL = "parzi-find";
const HL_CUR = "parzi-find-current";

export interface MatchOffset {
  start: number;
  end: number;
}

/** Pure case-insensitive substring matcher for find-in-page. */
export function findMatchOffsets(text: string, query: string, max = MAX_MATCHES): MatchOffset[] {
  const needle = query.toLowerCase();
  if (!needle || !text) return [];
  const hay = text.toLowerCase();
  const out: MatchOffset[] = [];
  let at = 0;
  while (out.length < max) {
    const idx = hay.indexOf(needle, at);
    if (idx < 0) break;
    out.push({ start: idx, end: idx + needle.length });
    at = idx + needle.length;
  }
  return out;
}

function skipNode(node: Text): boolean {
  const el = node.parentElement;
  if (!el) return true;
  if (el.closest("script, style, noscript, .find-bar, [aria-hidden='true']")) return true;
  return false;
}

/** Collects DOM `Range`s for every case-insensitive match inside `root`. */
export function collectRanges(root: HTMLElement | null, query: string): Range[] {
  if (!root || !query) return [];
  const ranges: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let node: Node | null;
  while ((node = walker.nextNode()) && ranges.length < MAX_MATCHES) {
    const text = node as Text;
    if (!text.nodeValue || skipNode(text)) continue;
    const offsets = findMatchOffsets(text.nodeValue, query, MAX_MATCHES - ranges.length);
    for (const off of offsets) {
      const r = document.createRange();
      r.setStart(text, off.start);
      r.setEnd(text, off.end);
      ranges.push(r);
    }
  }
  return ranges;
}

type HighlightCtor = new (...ranges: AbstractRange[]) => unknown;
type CssWithHighlights = { highlights?: Map<string, unknown> };

function cssHighlights(): { map: Map<string, unknown>; Ctor: HighlightCtor } | null {
  const css = (globalThis as { CSS?: CssWithHighlights }).CSS;
  const Ctor = (globalThis as { Highlight?: HighlightCtor }).Highlight;
  if (!css?.highlights || !Ctor) return null;
  return { map: css.highlights, Ctor };
}

export function clearHighlights(): void {
  const hl = cssHighlights();
  if (!hl) return;
  hl.map.delete(HL_ALL);
  hl.map.delete(HL_CUR);
}

export function applyHighlights(ranges: Range[], currentIndex: number): void {
  const hl = cssHighlights();
  if (hl) {
    if (!ranges.length) {
      hl.map.delete(HL_ALL);
      hl.map.delete(HL_CUR);
      return;
    }
    const others = ranges.filter((_, i) => i !== currentIndex);
    if (others.length) hl.map.set(HL_ALL, new hl.Ctor(...others));
    else hl.map.delete(HL_ALL);
    const cur = ranges[currentIndex];
    if (cur) hl.map.set(HL_CUR, new hl.Ctor(cur));
    else hl.map.delete(HL_CUR);
    return;
  }
  // Fallback when CSS Custom Highlight API isn't available: select the active match.
  const cur = ranges[currentIndex];
  const sel = typeof window !== "undefined" ? window.getSelection() : null;
  if (!sel) return;
  sel.removeAllRanges();
  if (cur) sel.addRange(cur);
}

/** Scrolls `container` (or the range's element) so the exact matched line sits near the center. */
export function scrollRangeIntoView(range: Range, container: HTMLElement | null): void {
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const rect = range.getBoundingClientRect();
  if (container && rect.height > 0) {
    const box = container.getBoundingClientRect();
    const targetTop = container.scrollTop + (rect.top - box.top) - Math.max(0, (box.height - rect.height) / 2);
    container.scrollTo({ top: Math.max(0, targetTop), behavior: reduced ? "auto" : "smooth" });
    return;
  }
  const el = range.startContainer.parentElement;
  el?.scrollIntoView({ block: "center", behavior: reduced ? "auto" : "smooth" });
}
