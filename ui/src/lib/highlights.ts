import { get, writable } from "svelte/store";

export type Highlight = {
  id: string;
  text: string;
  section?: string;
  note?: string;
};

const KEY = "parzi.highlights.v1";
const DOC_CAP = 30;
const ITEM_CAP = 40;

export type HighlightBook = Record<string, Highlight[]>;

function load(): HighlightBook {
  if (typeof localStorage === "undefined") return {};
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "{}") as unknown;
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
    const out: HighlightBook = {};
    for (const [doc, list] of Object.entries(raw as Record<string, unknown>)) {
      if (!Array.isArray(list)) continue;
      const items = list
        .filter((x): x is Partial<Highlight> => !!x && typeof x === "object")
        .filter((x) => typeof x.id === "string" && typeof x.text === "string" && x.text.trim().length > 0)
        .slice(-ITEM_CAP)
        .map((x) => ({
          id: x.id as string,
          text: (x.text as string).trim(),
          ...(typeof x.section === "string" && x.section ? { section: x.section } : {}),
          ...(typeof x.note === "string" && x.note ? { note: x.note } : {}),
        }));
      if (items.length) out[doc] = items;
    }
    const keys = Object.keys(out);
    return keys.length > DOC_CAP ? Object.fromEntries(keys.slice(-DOC_CAP).map((k) => [k, out[k]])) : out;
  } catch {
    return {};
  }
}

export const highlights = writable<HighlightBook>(load());

if (typeof localStorage !== "undefined") {
  highlights.subscribe((book) => {
    try {
      localStorage.setItem(KEY, JSON.stringify(book));
    } catch {
      // Storage full or blocked: highlights still live for this window.
    }
  });
}

function writeDoc(docId: string, fn: (list: Highlight[]) => Highlight[]): void {
  if (!docId) return;
  highlights.update((book) => {
    const nextList = fn(book[docId] ?? []).slice(0, ITEM_CAP);
    const next: HighlightBook = { ...book, [docId]: nextList };
    if (!nextList.length) delete next[docId];
    const keys = Object.keys(next);
    if (keys.length > DOC_CAP) {
      for (const k of keys.slice(0, keys.length - DOC_CAP)) delete next[k];
    }
    return next;
  });
}

/** Adds a passage once (per text in a document); returns the highlight's id. */
export function addHighlight(docId: string, item: Highlight): string {
  const text = item.text.trim();
  const list = get(highlights)[docId] ?? [];
  const same = list.find((h) => h.text === text);
  if (same) {
    if (item.note?.trim() && item.note.trim() !== same.note) writeDoc(docId, (l) => l.map((h) => (h.id === same.id ? { ...h, note: item.note!.trim() } : h)));
    return same.id;
  }
  writeDoc(docId, (l) => [
    ...l,
    {
      id: item.id,
      text,
      ...(item.section?.trim() ? { section: item.section.trim() } : {}),
      ...(item.note?.trim() ? { note: item.note.trim() } : {}),
    },
  ]);
  return item.id;
}

export function setHighlightNote(docId: string, id: string, note: string): void {
  const clean = note.replace(/\s+/g, " ").trim();
  writeDoc(docId, (list) =>
    list.map((h) => {
      if (h.id !== id) return h;
      if (clean) return { ...h, note: clean };
      const { note: _drop, ...rest } = h;
      return rest;
    }),
  );
}

export function removeHighlight(docId: string, id: string): void {
  writeDoc(docId, (list) => list.filter((h) => h.id !== id));
}

export function clearHighlights(docId: string): void {
  writeDoc(docId, () => []);
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Finds a passage in plain text: exact first, then ignoring line/indent differences. */
export function findPassage(haystack: string, needle: string, from = 0): { start: number; end: number } | null {
  const target = needle.trim();
  if (!target) return null;
  const exact = haystack.indexOf(target, from);
  if (exact >= 0) return { start: exact, end: exact + target.length };
  const words = target.split(/\s+/).map(escapeRe);
  const re = new RegExp(words.join("\\s+"), "g");
  re.lastIndex = Math.max(0, from);
  const m = re.exec(haystack);
  return m ? { start: m.index, end: m.index + m[0].length } : null;
}

function clearMarks(inner: HTMLElement): void {
  for (const mark of Array.from(inner.querySelectorAll("mark.md-hl"))) {
    const parent = mark.parentNode;
    mark.replaceWith(...Array.from(mark.childNodes));
    parent?.normalize();
  }
}

/** Wraps each passage's text in .doc-inner in <mark class="md-hl">, cleanly from scratch each time. */
export function applyHighlights(root: HTMLElement, items: Highlight[]): void {
  const inner = root.matches(".doc-inner") ? root : (root.querySelector<HTMLElement>(".doc-inner") ?? root);
  const win = inner.ownerDocument.defaultView;
  if (!win) return;
  clearMarks(inner);

  for (const item of items) {
    const needle = item.text.trim();
    if (!needle) continue;
    const walker = win.document.createTreeWalker(inner, 4 /* SHOW_TEXT */, {
      acceptNode(node) {
        const p = node.parentElement;
        if (!p || p.closest("mark.md-hl, code, pre, script, style, .katex")) return 2 /* FILTER_REJECT */;
        return node.nodeValue?.trim() ? 1 /* FILTER_ACCEPT */ : 2;
      },
    });
    const segs: { node: Text; start: number; end: number }[] = [];
    let full = "";
    while (walker.nextNode()) {
      const node = walker.currentNode as Text;
      segs.push({ node, start: full.length, end: full.length + node.data.length });
      full += node.data;
    }
    const found = findPassage(full, needle);
    if (!found || !segs.length) continue;
    const first = segs.find((s) => found.start >= s.start && found.start < s.end) ?? segs[segs.length - 1];
    const last = [...segs].reverse().find((s) => found.end > s.start && found.end <= s.end) ?? first;
    const range = inner.ownerDocument.createRange();
    range.setStart(first.node, Math.max(0, found.start - first.start));
    range.setEnd(last.node, Math.min(last.node.data.length, Math.max(0, found.end - last.start)));
    const mark = inner.ownerDocument.createElement("mark");
    mark.className = "md-hl";
    mark.setAttribute("data-hl-id", item.id);
    if (item.note?.trim()) {
      mark.setAttribute("data-has-note", "");
      mark.title = item.note;
    }
    mark.appendChild(range.extractContents());
    range.insertNode(mark);
  }
}
