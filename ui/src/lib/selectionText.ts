// The text of a selection in a thread, with each formula as its TeX: the
// webview copies MathML one symbol per line, which reads as noise in a quote
// or a paste.

function formulaOf(n: Node | null): Element | null {
  const el = n instanceof Element ? n : (n?.parentElement ?? null);
  return el?.closest(".katex[data-tex]") ?? null;
}

/** Whether the selection holds any formula. */
export function hasMath(sel: Selection | null): boolean {
  if (!sel?.rangeCount) return false;
  const r = sel.getRangeAt(0);
  return !!formulaOf(r.startContainer) || !!formulaOf(r.endContainer) || !!r.cloneContents().querySelector(".katex[data-tex]");
}

export function selectionText(sel: Selection | null): string {
  if (!sel?.rangeCount || sel.isCollapsed) return "";
  const range = sel.getRangeAt(0).cloneRange();
  // Half a formula is no formula: a pick that starts or ends inside one takes all of it.
  const start = formulaOf(range.startContainer);
  if (start) range.setStartBefore(start);
  const end = formulaOf(range.endContainer);
  if (end) range.setEndAfter(end);
  const frag = range.cloneContents();
  // Footnote numbers and a code block's label and Copy are not the passage.
  for (const x of frag.querySelectorAll("a.cite, .code-tools, button")) x.parentNode?.removeChild(x);
  for (const k of frag.querySelectorAll(".katex[data-tex]")) {
    const tex = k.getAttribute("data-tex") ?? "";
    const block = !!k.closest(".md-math") || !!k.querySelector('math[display="block"]');
    k.replaceWith(block ? `$$${tex}$$` : `$${tex}$`);
  }
  // Laid out off screen, so paragraphs and list items keep their line breaks.
  const box = document.createElement("div");
  box.className = "msg";
  box.style.cssText = "position:fixed;left:-99999px;top:0;width:800px";
  box.appendChild(frag);
  document.body.appendChild(box);
  const text = box.innerText;
  document.body.removeChild(box);
  return text.replace(/\n{3,}/g, "\n\n").trim();
}
